use crate::models::RegKeyEntry;
use anyhow::{anyhow, Result};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RegValueData {
    Dword(u32),
    Qword(u64),
    String(String),
    ExpandString(String),
    Binary(Vec<u8>),
}

#[cfg(windows)]
mod win {
    use super::*;
    use winreg::enums::*;
    use winreg::{RegKey, RegValue, HKEY};

    fn parse_hive(hive: &str) -> Option<HKEY> {
        match hive.trim().to_ascii_uppercase().as_str() {
            "HKCU" | "HKEY_CURRENT_USER" => Some(HKEY_CURRENT_USER),
            "HKLM" | "HKEY_LOCAL_MACHINE" => Some(HKEY_LOCAL_MACHINE),
            "HKCR" | "HKEY_CLASSES_ROOT" => Some(HKEY_CLASSES_ROOT),
            "HKU" | "HKEY_USERS" => Some(HKEY_USERS),
            "HKCC" | "HKEY_CURRENT_CONFIG" => Some(HKEY_CURRENT_CONFIG),
            _ => None,
        }
    }

    pub fn split_hive_and_subkey(path: &str) -> Option<(HKEY, &str)> {
        let idx = path.find('\\')?;
        let hive = parse_hive(&path[..idx])?;
        Some((hive, &path[idx + 1..]))
    }

    pub fn key_or_value_exists(reg_path: &str) -> bool {
        let (path_part, value_name) = match reg_path.rfind('|') {
            Some(i) => (&reg_path[..i], Some(&reg_path[i + 1..])),
            None => (reg_path, None),
        };
        let Some((hive, sub_key)) = split_hive_and_subkey(path_part) else {
            return false;
        };
        let root = RegKey::predef(hive);
        let Ok(key) = root.open_subkey_with_flags(sub_key, KEY_READ) else {
            return false;
        };
        match value_name {
            None => true,
            Some(v) => key.get_raw_value(v).is_ok(),
        }
    }

    pub fn reg_entry_exists(entry: &RegKeyEntry) -> bool {
        let Some(hive) = parse_hive(&entry.hive) else {
            return false;
        };
        let root = RegKey::predef(hive);
        let Ok(key) = root.open_subkey_with_flags(&entry.sub_key, KEY_READ) else {
            return false;
        };
        match &entry.value_name {
            None => true,
            Some(v) => key.get_raw_value(v).is_ok(),
        }
    }

    fn is_unsafe_delete_subkey(sub_key: &str) -> bool {
        let trimmed = sub_key.trim().trim_matches('\\');
        if trimmed.is_empty() {
            return true;
        }
        // Refuse deleting top-level hive roots like `SOFTWARE`, `SYSTEM`, `SECURITY`, `SAM`, `HARDWARE`.
        if !trimmed.contains('\\') {
            return true;
        }
        false
    }

    pub fn delete_reg_entry(entry: &RegKeyEntry) -> Result<bool> {
        let hive =
            parse_hive(&entry.hive).ok_or_else(|| anyhow!("Unknown hive: {}", entry.hive))?;
        let root = RegKey::predef(hive);
        if let Some(val) = &entry.value_name {
            let key = root.open_subkey_with_flags(&entry.sub_key, KEY_SET_VALUE)?;
            match key.delete_value(val) {
                Ok(()) => Ok(true),
                Err(_) => Ok(false),
            }
        } else {
            if is_unsafe_delete_subkey(&entry.sub_key) {
                return Err(anyhow!("Refusing to delete top-level registry key: {}", entry.sub_key));
            }
            match root.delete_subkey_all(&entry.sub_key) {
                Ok(()) => Ok(true),
                Err(_) => Ok(false),
            }
        }
    }

    pub fn read_value(path: &str, value_name: &str) -> Option<RegValueData> {
        let (hive, sub_key) = split_hive_and_subkey(path)?;
        let root = RegKey::predef(hive);
        let key = root.open_subkey_with_flags(sub_key, KEY_READ).ok()?;
        let name = if value_name == "(Default)" {
            ""
        } else {
            value_name
        };
        let raw = key.get_raw_value(name).ok()?;
        match raw.vtype {
            REG_DWORD if raw.bytes.len() >= 4 => {
                let v = u32::from_le_bytes(raw.bytes[..4].try_into().ok()?);
                Some(RegValueData::Dword(v))
            }
            REG_QWORD if raw.bytes.len() >= 8 => {
                let v = u64::from_le_bytes(raw.bytes[..8].try_into().ok()?);
                Some(RegValueData::Qword(v))
            }
            REG_SZ => {
                let s: String = key.get_value(name).ok()?;
                Some(RegValueData::String(s))
            }
            REG_EXPAND_SZ => {
                let s: String = key.get_value(name).ok()?;
                Some(RegValueData::ExpandString(s))
            }
            _ => Some(RegValueData::Binary(raw.bytes)),
        }
    }

    pub fn write_value(path: &str, value_name: &str, data: &RegValueData) -> Result<()> {
        let (hive, sub_key) = split_hive_and_subkey(path)
            .ok_or_else(|| anyhow!("Invalid registry path: {}", path))?;
        let root = RegKey::predef(hive);
        let (key, _) = root.create_subkey(sub_key)?;
        let name = if value_name == "(Default)" {
            ""
        } else {
            value_name
        };
        match data {
            RegValueData::Dword(v) => key.set_value(name, v)?,
            RegValueData::Qword(v) => key.set_value(name, v)?,
            RegValueData::String(s) => key.set_value(name, s)?,
            RegValueData::ExpandString(s) => {
                let mut wide: Vec<u16> = s.encode_utf16().collect();
                wide.push(0);
                let bytes: Vec<u8> = wide.into_iter().flat_map(|w| w.to_le_bytes()).collect();
                key.set_raw_value(
                    name,
                    &RegValue {
                        bytes,
                        vtype: REG_EXPAND_SZ,
                    },
                )?;
            }
            RegValueData::Binary(b) => {
                key.set_raw_value(
                    name,
                    &RegValue {
                        bytes: b.clone(),
                        vtype: REG_BINARY,
                    },
                )?;
            }
        }
        Ok(())
    }

    pub fn delete_value(path: &str, value_name: &str) -> Result<()> {
        let (hive, sub_key) = split_hive_and_subkey(path)
            .ok_or_else(|| anyhow!("Invalid registry path: {}", path))?;
        let root = RegKey::predef(hive);
        match root.open_subkey_with_flags(sub_key, KEY_SET_VALUE) {
            Ok(key) => {
                let name = if value_name == "(Default)" {
                    ""
                } else {
                    value_name
                };
                match key.delete_value(name) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(e.into()),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_key_tree(path: &str) -> Result<()> {
        let (hive, sub_key) = split_hive_and_subkey(path)
            .ok_or_else(|| anyhow!("Invalid registry path: {}", path))?;
        if is_unsafe_delete_subkey(sub_key) {
            return Err(anyhow!("Refusing to delete top-level registry key: {}", path));
        }
        let root = RegKey::predef(hive);
        match root.delete_subkey_all(sub_key) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn key_exists(path: &str) -> bool {
        let Some((hive, sub_key)) = split_hive_and_subkey(path) else {
            return false;
        };
        RegKey::predef(hive)
            .open_subkey_with_flags(sub_key, KEY_READ)
            .is_ok()
    }
}

#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
pub fn key_or_value_exists(_: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn reg_entry_exists(_: &RegKeyEntry) -> bool {
    false
}
#[cfg(not(windows))]
pub fn delete_reg_entry(_: &RegKeyEntry) -> Result<bool> {
    Ok(false)
}
#[cfg(not(windows))]
pub fn read_value(_: &str, _: &str) -> Option<RegValueData> {
    None
}
#[cfg(not(windows))]
pub fn write_value(_: &str, _: &str, _: &RegValueData) -> Result<()> {
    Ok(())
}
#[cfg(not(windows))]
pub fn delete_value(_: &str, _: &str) -> Result<()> {
    Ok(())
}
#[cfg(not(windows))]
pub fn delete_key_tree(_: &str) -> Result<()> {
    Ok(())
}
#[cfg(not(windows))]
pub fn key_exists(_: &str) -> bool {
    false
}

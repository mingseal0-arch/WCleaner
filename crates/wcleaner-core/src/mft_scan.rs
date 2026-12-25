//! Read-only NTFS MFT scanner (limited, conservative implementation).
//!
//! Opens only `\\.\X:` with GENERIC_READ. It never creates or modifies the USN
//! journal. Unsupported geometry, fragmented $MFT, corrupt records, or access
//! failures return an error so the caller may explicitly choose the tree walk.
use crate::disk_analyzer::DiskNode;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VolumeScanCapability {
    pub volume_root: PathBuf,
    pub filesystem: Option<String>,
    pub supports_raw_mft: bool,
    pub reason: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MftScanError {
    Unsupported(String),
    Cancelled,
    Io(String),
}
impl std::fmt::Display for MftScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(s) => write!(f, "MFT 扫描不可用：{s}"),
            Self::Cancelled => write!(f, "MFT 扫描已取消"),
            Self::Io(s) => write!(f, "MFT 扫描失败：{s}"),
        }
    }
}
impl std::error::Error for MftScanError {}

pub fn probe_volume(path: &Path) -> VolumeScanCapability {
    let root = normalize_volume_root(path);
    #[cfg(windows)]
    let fs = root.as_deref().and_then(query_filesystem);
    #[cfg(not(windows))]
    let fs: Option<String> = None;
    let reason = match fs.as_deref() {
        Some(s) if s.eq_ignore_ascii_case("NTFS") => {
            "NTFS 卷可尝试受限只读 MFT 扫描（需管理员权限；碎片化 MFT 会显式回退）".into()
        }
        Some(s) => format!("文件系统为 {s}，仅支持目录遍历"),
        None => "无法确认 NTFS 卷；仅支持目录遍历".into(),
    };
    let supported = fs
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("NTFS"));
    VolumeScanCapability {
        volume_root: root.unwrap_or_else(|| path.to_path_buf()),
        filesystem: fs,
        supports_raw_mft: supported,
        reason,
    }
}

pub fn scan_volume(
    path: &Path,
    cancel: &AtomicBool,
    progress: Option<&(dyn Fn(u64, Option<u64>) + Send + Sync)>,
) -> Result<DiskNode, MftScanError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(MftScanError::Cancelled);
    }
    #[cfg(not(windows))]
    {
        let _ = (path, progress);
        return Err(MftScanError::Unsupported("仅 Windows NTFS 支持".into()));
    }
    #[cfg(windows)]
    {
        scan_windows(path, cancel, progress)
    }
}

#[derive(Debug, Clone)]
struct Rec {
    id: u64,
    seq: u16,
    dir: bool,
    names: Vec<(u64, u16, u8, String)>,
    size: u64,
    links: u16,
}
fn u16at(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(p..p + 2)?.try_into().ok()?))
}
fn u32at(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}
fn u64at(b: &[u8], p: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(p..p + 8)?.try_into().ok()?))
}
fn parse_record(b: &[u8], id: u64) -> Option<Rec> {
    if b.get(..4)? != b"FILE" {
        return None;
    }
    let seq = u16at(b, 16)?;
    let flags = u16at(b, 22)?;
    if flags & 1 == 0 {
        return None;
    }
    let used = (u32at(b, 24)? as usize).min(b.len());
    let mut p = u16at(b, 20)? as usize;
    if p < 42 || p >= used {
        return None;
    }
    let mut names = Vec::new();
    let mut size = 0u64;
    let mut links = 1u16;
    let mut guard = 0;
    while p + 16 <= used && guard < 2048 {
        guard += 1;
        let ty = u32at(b, p)?;
        if ty == u32::MAX {
            break;
        }
        let len = u32at(b, p + 4)? as usize;
        if len < 16 || p.checked_add(len)? > used {
            return None;
        }
        let a = &b[p..p + len];
        let nr = a[8] != 0;
        if ty == 0x30 && !nr && len >= 24 {
            let vl = u32at(a, 16)? as usize;
            let vo = u16at(a, 20)? as usize;
            if vl >= 66 && vo.checked_add(vl)? <= len {
                let v = &a[vo..vo + vl];
                let parent = u64at(v, 0)?;
                let n = v[64] as usize;
                let ns = v[65];
                if 66 + n * 2 <= v.len() {
                    let name = String::from_utf16_lossy(
                        &v[66..66 + n * 2]
                            .chunks_exact(2)
                            .map(|x| u16::from_le_bytes([x[0], x[1]]))
                            .collect::<Vec<_>>(),
                    );
                    if !name.is_empty() && name != "." && name != ".." {
                        names.push((
                            parent & 0x0000_ffff_ffff_ffff,
                            (parent >> 48) as u16,
                            ns,
                            name,
                        ));
                    }
                }
            }
        }
        if ty == 0x80 {
            if nr && len >= 64 {
                if let Some(s) = u64at(a, 48) {
                    size = size.max(s)
                }
            } else if !nr && len >= 24 {
                if let Some(s) = u32at(a, 16) {
                    size = size.max(s as u64)
                }
            }
        }
        // Record link count is at 18.
        if p == u16at(b, 20)? as usize {
            links = u16at(b, 18).unwrap_or(1)
        }
        p += len;
    }
    Some(Rec {
        id,
        seq,
        dir: flags & 2 != 0,
        names,
        size,
        links,
    })
}

fn build_tree(root: &Path, recs: HashMap<u64, Rec>) -> Result<DiskNode, MftScanError> {
    // MFT record id is the stable key; names are not unique across folders.
    type Entry = (u64, String, bool, u64);
    let mut entries: HashMap<u64, Entry> = HashMap::new();
    entries.insert(5, (5, String::new(), true, 0));
    let mut record_link_counts = HashMap::<u64, usize>::new();
    let mut hard_link_entries_map = HashMap::<u64, Vec<String>>::new();
    let mut grouped = HashMap::<u64, Vec<(u64, u64, String, u64)>>::new();
    for r in recs.values() {
        if r.id == 5 {
            continue;
        }
        // Keep every valid non-DOS filename, skipping DOS 8.3 aliases when a
        // Win32/POSIX name exists in the same parent directory.
        let mut parent_has_long_name = std::collections::HashSet::<u64>::new();
        for (parent, parent_seq, namespace, _) in &r.names {
            let Some(parent_rec) = recs.get(parent) else {
                continue;
            };
            if *parent_seq != 0 && parent_rec.seq != *parent_seq {
                continue;
            }
            if *namespace != 2 {
                parent_has_long_name.insert(*parent);
            }
        }
        for (parent, parent_seq, namespace, name) in &r.names {
            let Some(parent_rec) = recs.get(parent) else {
                continue;
            };
            if *parent_seq != 0 && parent_rec.seq != *parent_seq {
                continue;
            }
            if *namespace == 2 && parent_has_long_name.contains(parent) {
                continue;
            }
            let records = grouped.entry(r.id).or_default();
            if !records
                .iter()
                .any(|(p, _, n, _)| *p == *parent && n.eq_ignore_ascii_case(name))
            {
                records.push((*parent, *namespace as u64, name.clone(), r.size));
            }
        }
    }
    let mut children = HashMap::<u64, Vec<(u64, String, bool, u64)>>::new();
    fn resolve_dir_path(
        id: u64,
        grouped: &HashMap<u64, Vec<(u64, u64, String, u64)>>,
        root: &Path,
        depth: usize,
        visited: &mut std::collections::HashSet<u64>,
    ) -> PathBuf {
        if id == 5 || depth > 128 || !visited.insert(id) {
            return root.to_path_buf();
        }
        let Some((parent, _, name, _)) = grouped.get(&id).and_then(|v| v.first()).cloned() else {
            return root.to_path_buf();
        };
        let parent_path = resolve_dir_path(parent, grouped, root, depth + 1, visited);
        visited.remove(&id);
        parent_path.join(name)
    }
    let mut hardlink_ids = std::collections::HashSet::<u64>::new();
    for (id, names_ref) in &grouped {
        let mut names = names_ref.clone();
        names.sort_by_key(|(parent, ns, name, _)| (*parent, *ns == 2, name.to_lowercase()));
        let rec = &recs[id];
        let is_multi_link = !rec.dir && (names.len() > 1 || rec.links > 1);
        if is_multi_link {
            hardlink_ids.insert(*id);
            record_link_counts.insert(*id, (rec.links as usize).max(names.len()).max(2));
            let link_paths: Vec<String> = names
                .iter()
                .map(|(parent, _, name, _)| {
                    let mut visited = std::collections::HashSet::new();
                    let parent_path = resolve_dir_path(*parent, &grouped, root, 0, &mut visited);
                    parent_path.join(name).to_string_lossy().into_owned()
                })
                .collect();
            hard_link_entries_map.insert(*id, link_paths);
        }
        if let Some((parent, _, primary, size)) = names.first().cloned() {
            entries.insert(*id, (parent, primary.clone(), rec.dir, size));
            // Emit every actual hard-link name under its parent; byte accounting
            // later de-duplicates by record ID so no link is hidden in the tree.
            for (p, _, name, _) in names {
                children
                    .entry(p)
                    .or_default()
                    .push((*id, name, rec.dir, size));
            }
        }
    }

    fn build(
        id: u64,
        name: String,
        path: PathBuf,
        is_dir: bool,
        size: u64,
        children: &HashMap<u64, Vec<(u64, String, bool, u64)>>,
        active: &mut std::collections::HashSet<u64>,
        depth: usize,
        first_path: &mut HashMap<u64, PathBuf>,
        seen_files: &mut std::collections::HashSet<u64>,
        hardlink_ids: &std::collections::HashSet<u64>,
        record_link_counts: &HashMap<u64, usize>,
        hard_link_entries: &HashMap<u64, Vec<String>>,
    ) -> DiskNode {
        let _ = first_path;
        let duplicate_link = !is_dir && !seen_files.insert(id);
        let is_hardlink = !is_dir
            && (hardlink_ids.contains(&id)
                || record_link_counts.get(&id).copied().unwrap_or(1) > 1);
        let mut nodes = Vec::new();
        let mut bytes = if duplicate_link {
            0
        } else if is_dir {
            0
        } else {
            size
        };
        let mut files: u64 = if duplicate_link || is_dir { 0 } else { 1 };
        let mut dirs_count: u64 = 0;
        if is_dir && depth < 128 && active.insert(id) {
            for (child_id, child_name, child_dir, child_size) in
                children.get(&id).into_iter().flatten()
            {
                if active.contains(child_id) {
                    continue;
                }
                let child = build(
                    *child_id,
                    child_name.clone(),
                    path.join(child_name),
                    *child_dir,
                    *child_size,
                    children,
                    active,
                    depth + 1,
                    first_path,
                    seen_files,
                    hardlink_ids,
                    record_link_counts,
                    hard_link_entries,
                );
                bytes = bytes.saturating_add(child.size);
                files = files.saturating_add(child.file_count);
                if child.is_dir {
                    dirs_count = dirs_count.saturating_add(1 + child.dir_count);
                }
                nodes.push(child);
            }
            active.remove(&id);
        }
        nodes.sort_by(|a, b| b.size.cmp(&a.size));
        let hard_link_count = if is_hardlink {
            record_link_counts
                .get(&id)
                .copied()
                .unwrap_or(2)
                .max(2)
                .min(u16::MAX as usize) as u16
        } else {
            1
        };
        DiskNode {
            name,
            path,
            is_dir,
            size: bytes,
            file_count: files,
            dir_count: dirs_count,
            children: nodes,
            hard_link_count,
            is_hard_link_secondary: duplicate_link,
            hard_link_entries: if is_hardlink {
                hard_link_entries.get(&id).cloned().unwrap_or_default()
            } else {
                Vec::new()
            },
        }
    }
    let root_children = children.get(&5).cloned().unwrap_or_default();
    let mut root_nodes = Vec::new();
    let mut total_size = 0u64;
    let mut total_files = 0u64;
    let mut total_dirs = 0u64;
    let mut active = std::collections::HashSet::new();
    let mut first_path = HashMap::new();
    let mut seen_files = std::collections::HashSet::new();
    active.insert(5);
    for (id, name, is_dir, size) in root_children {
        let node = build(
            id,
            name.clone(),
            root.join(&name),
            is_dir,
            size,
            &children,
            &mut active,
            1,
            &mut first_path,
            &mut seen_files,
            &hardlink_ids,
            &record_link_counts,
            &hard_link_entries_map,
        );
        total_size = total_size.saturating_add(node.size);
        total_files = total_files.saturating_add(node.file_count);
        if node.is_dir {
            total_dirs = total_dirs.saturating_add(1 + node.dir_count);
        }
        root_nodes.push(node);
    }
    root_nodes.sort_by(|a, b| b.size.cmp(&a.size));
    Ok(DiskNode {
        name: root.to_string_lossy().into_owned(),
        path: root.to_path_buf(),
        is_dir: true,
        size: total_size,
        file_count: total_files,
        dir_count: total_dirs,
        children: root_nodes,
        hard_link_count: 1,
        is_hard_link_secondary: false,
        hard_link_entries: Vec::new(),
    })
}

#[cfg(windows)]
fn scan_windows(
    path: &Path,
    cancel: &AtomicBool,
    progress: Option<&(dyn Fn(u64, Option<u64>) + Send + Sync)>,
) -> Result<DiskNode, MftScanError> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    let root = normalize_volume_root(path)
        .ok_or_else(|| MftScanError::Unsupported("请指定盘符根路径".into()))?;
    if !query_filesystem(&root).is_some_and(|fs| fs.eq_ignore_ascii_case("NTFS")) {
        return Err(MftScanError::Unsupported("卷不是 NTFS".into()));
    }
    let device = format!("\\\\.\\{}", root.to_string_lossy().trim_end_matches('\\'));
    let w: Vec<u16> = std::ffi::OsStr::new(&device)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            0x80000000,
            7,
            ptr::null_mut(),
            3,
            0x08000000,
            ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(MftScanError::Io(format!("打开卷失败，Win32={}", unsafe {
            GetLastError()
        })));
    }
    let _guard = Handle(h);
    let mut vd = NtfsVolumeData::default();
    let mut returned = 0u32;
    if unsafe {
        DeviceIoControl(
            h,
            0x00090064,
            ptr::null_mut(),
            0,
            (&mut vd as *mut NtfsVolumeData).cast(),
            std::mem::size_of::<NtfsVolumeData>() as u32,
            &mut returned,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(MftScanError::Io("查询 NTFS 卷信息失败".into()));
    }
    let bps = vd.bytes_sector as usize;
    let bpc = vd.bytes_cluster as usize;
    let rs = vd.record_size as usize;
    if bps < 512 || bpc < bps || rs < 512 || !rs.is_multiple_of(bps) {
        return Err(MftScanError::Unsupported("NTFS 卷几何参数异常".into()));
    }
    // This initial reader supports only a contiguous $MFT run. It refuses fragmented MFT rather than guessing offsets.
    let mut first = vec![0u8; rs];
    read_at(
        h,
        vd.mft_lcn
            .checked_mul(bpc as i64)
            .ok_or_else(|| MftScanError::Io("MFT offset overflow".into()))?,
        &mut first,
    )?;
    if !usa(&mut first, bps) {
        return Err(MftScanError::Io("$MFT record 0 USA 校验失败".into()));
    }
    let end = u16at(&first, 20).ok_or_else(|| MftScanError::Io("record header".into()))? as usize;
    let mut p = end;
    let mut data_runs = None;
    while p + 16 <= first.len() {
        let ty = u32at(&first, p).unwrap_or(u32::MAX);
        if ty == u32::MAX {
            break;
        }
        let len = u32at(&first, p + 4).unwrap_or(0) as usize;
        if len < 16 || p + len > first.len() {
            return Err(MftScanError::Io("$MFT 属性长度异常".into()));
        }
        let a = &first[p..p + len];
        if ty == 0x80 && a[8] == 1 && a.len() >= 64 {
            let ro = u16at(a, 32).unwrap_or(0) as usize;
            if ro >= 64 && ro < a.len() {
                data_runs = Some(parse_runs(&a[ro..])?);
                break;
            }
        }
        p += len
    }
    let runs =
        data_runs.ok_or_else(|| MftScanError::Unsupported("无法解析 $MFT 数据区段".into()))?;
    if runs.len() != 1 || runs[0].1 < 0 {
        return Err(MftScanError::Unsupported(
            "当前安全实现要求 $MFT 为单一连续区段；该卷将使用目录遍历".into(),
        ));
    }
    let (lcn, count) = runs[0];
    let total = (count as u64)
        .saturating_mul(bpc as u64)
        .min(vd.mft_len.max(0) as u64);
    let records = total / rs as u64;
    if records > 8_000_000 {
        return Err(MftScanError::Unsupported(
            "MFT 记录数超过安全扫描上限；请使用目录遍历".into(),
        ));
    }
    let mut map = HashMap::new();
    let mut buf = vec![0u8; rs];
    for id in 0..records {
        if cancel.load(Ordering::Relaxed) {
            return Err(MftScanError::Cancelled);
        }
        read_at(
            h,
            (lcn as u64 * bpc as u64 + id * rs as u64) as i64,
            &mut buf,
        )?;
        if !usa(&mut buf, bps) {
            continue;
        }
        if let Some(r) = parse_record(&buf, id) {
            map.insert(id, r);
        }
        if id % 4096 == 0 {
            if let Some(cb) = progress {
                cb(id, Some(records))
            }
        }
    }
    build_tree(&root, map)
}
#[cfg(windows)]
fn parse_runs(b: &[u8]) -> Result<Vec<(i64, i64)>, MftScanError> {
    let mut p = 0;
    let mut lcn = 0i64;
    let mut out = Vec::new();
    while p < b.len() {
        let h = b[p];
        p += 1;
        if h == 0 {
            return Ok(out);
        }
        let lb = (h & 15) as usize;
        let ob = (h >> 4) as usize;
        if lb == 0 || lb > 8 || ob == 0 || ob > 8 || p + lb + ob > b.len() {
            return Err(MftScanError::Io("MFT runlist malformed".into()));
        }
        let n = (0..lb).fold(0i64, |v, i| v | ((b[p + i] as i64) << (i * 8)));
        p += lb;
        let mut d = 0i64;
        for i in 0..ob {
            d |= (b[p + i] as i64) << (i * 8)
        }
        if ob < 8 && (b[p + ob - 1] & 0x80 != 0) {
            d |= !0i64 << (ob * 8)
        }
        p += ob;
        lcn = lcn
            .checked_add(d)
            .ok_or_else(|| MftScanError::Io("LCN overflow".into()))?;
        if n <= 0 || lcn < 0 {
            return Err(MftScanError::Io("invalid MFT run".into()));
        }
        out.push((lcn, n))
    }
    Err(MftScanError::Io("unterminated runlist".into()))
}
#[cfg(windows)]
fn usa(b: &mut [u8], bps: usize) -> bool {
    if b.len() < 48 || bps < 512 || !b.len().is_multiple_of(bps) || b.get(..4) != Some(b"FILE") {
        return false;
    }
    let o = u16at(b, 4).unwrap_or(0) as usize;
    let n = u16at(b, 6).unwrap_or(0) as usize;
    if n != b.len() / bps + 1 || o + n * 2 > b.len() {
        return false;
    }
    let seq = u16at(b, o).unwrap_or(0);
    for i in 1..n {
        let t = i * bps - 2;
        if u16at(b, t) != Some(seq) {
            return false;
        }
        let x = u16at(b, o + i * 2).unwrap_or(0).to_le_bytes();
        b[t..t + 2].copy_from_slice(&x)
    }
    true
}
#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct NtfsVolumeData {
    serial: i64,
    sectors: i64,
    total_clusters: i64,
    free: i64,
    reserved: i64,
    bytes_sector: u32,
    bytes_cluster: u32,
    record_size: u32,
    clusters_record: u32,
    mft_len: i64,
    mft_lcn: i64,
    mft2: i64,
    zone_start: i64,
    zone_end: i64,
}
#[cfg(windows)]
const INVALID_HANDLE_VALUE: *mut std::ffi::c_void = -1isize as *mut _;
#[cfg(windows)]
struct Handle(*mut std::ffi::c_void);
#[cfg(windows)]
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[cfg(windows)]
fn read_at(h: *mut std::ffi::c_void, o: i64, b: &mut [u8]) -> Result<(), MftScanError> {
    let mut pos = 0i64;
    let mut got = 0u32;
    if unsafe { SetFilePointerEx(h, o, &mut pos, 0) } == 0
        || unsafe {
            ReadFile(
                h,
                b.as_mut_ptr(),
                b.len() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        } == 0
        || got as usize != b.len()
    {
        return Err(MftScanError::Io("读取 MFT 数据失败".into()));
    }
    Ok(())
}
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        n: *const u16,
        a: u32,
        s: u32,
        sa: *const std::ffi::c_void,
        c: u32,
        f: u32,
        t: *const std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    fn GetLastError() -> u32;
    fn SetFilePointerEx(h: *mut std::ffi::c_void, d: i64, n: *mut i64, m: u32) -> i32;
    fn ReadFile(
        h: *mut std::ffi::c_void,
        b: *mut u8,
        n: u32,
        g: *mut u32,
        o: *mut std::ffi::c_void,
    ) -> i32;
    fn DeviceIoControl(
        h: *mut std::ffi::c_void,
        c: u32,
        i: *mut std::ffi::c_void,
        ni: u32,
        o: *mut std::ffi::c_void,
        no: u32,
        r: *mut u32,
        ov: *mut std::ffi::c_void,
    ) -> i32;
    fn GetVolumeInformationW(
        r: *const u16,
        v: *mut u16,
        n: u32,
        s: *mut u32,
        m: *mut u32,
        f: *mut u32,
        fs: *mut u16,
        fnn: u32,
    ) -> i32;
}
#[cfg(windows)]
fn query_filesystem(root: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut b = [0u16; 64];
    if unsafe {
        GetVolumeInformationW(
            w.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            b.as_mut_ptr(),
            64,
        )
    } == 0
    {
        return None;
    }
    Some(String::from_utf16_lossy(
        &b[..b.iter().position(|&c| c == 0).unwrap_or(64)],
    ))
}
fn normalize_volume_root(p: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::path::Component;
        let mut c = p.components();
        match (c.next(), c.next()) {
            (Some(Component::Prefix(x)), Some(Component::RootDir)) => {
                let mut out = PathBuf::from(x.as_os_str());
                out.push(Component::RootDir);
                Some(out)
            }
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parser_rejects_bad_record() {
        assert!(parse_record(b"not mft", 0).is_none())
    }
    #[test]
    fn scan_cancellation_is_honored() {
        let c = AtomicBool::new(true);
        assert_eq!(
            scan_volume(Path::new("C:\\"), &c, None).unwrap_err(),
            MftScanError::Cancelled
        )
    }
    #[test]
    fn mft_tree_preserves_nested_same_name_dirs_and_counts_hardlinks_once() {
        let mut recs = HashMap::new();
        recs.insert(
            5,
            Rec {
                id: 5,
                seq: 1,
                dir: true,
                names: vec![],
                size: 0,
                links: 1,
            },
        );
        recs.insert(
            6,
            Rec {
                id: 6,
                seq: 2,
                dir: true,
                names: vec![(5, 1, 1, "left".into())],
                size: 0,
                links: 1,
            },
        );
        recs.insert(
            7,
            Rec {
                id: 7,
                seq: 3,
                dir: true,
                names: vec![(5, 1, 1, "right".into())],
                size: 0,
                links: 1,
            },
        );
        recs.insert(
            8,
            Rec {
                id: 8,
                seq: 4,
                dir: true,
                names: vec![(6, 2, 1, "same".into())],
                size: 0,
                links: 1,
            },
        );
        recs.insert(
            9,
            Rec {
                id: 9,
                seq: 5,
                dir: true,
                names: vec![(7, 3, 1, "same".into())],
                size: 0,
                links: 1,
            },
        );
        recs.insert(
            10,
            Rec {
                id: 10,
                seq: 6,
                dir: false,
                names: vec![(8, 4, 1, "one.bin".into()), (9, 5, 1, "two.bin".into())],
                size: 4096,
                links: 2,
            },
        );
        let tree = build_tree(Path::new("C:\\"), recs).unwrap();
        assert_eq!(tree.file_count, 1);
        assert_eq!(tree.size, 4096);
        let left = tree.children.iter().find(|n| n.name == "left").unwrap();
        let right = tree.children.iter().find(|n| n.name == "right").unwrap();
        assert_eq!(left.path, PathBuf::from("C:\\left"));
        assert_eq!(right.path, PathBuf::from("C:\\right"));
        assert_eq!(left.children[0].path, PathBuf::from("C:\\left\\same"));
        assert_eq!(right.children[0].path, PathBuf::from("C:\\right\\same"));
        assert_eq!(
            left.children[0].children[0].size + right.children[0].children[0].size,
            4096
        );
        assert_eq!(left.children[0].children[0].hard_link_count, 2);
        assert_eq!(right.children[0].children[0].hard_link_count, 2);
        assert_eq!(left.children[0].children[0].hard_link_entries.len(), 2);
        assert_eq!(
            left.children[0].children[0].hard_link_entries,
            vec!["C:\\left\\same\\one.bin", "C:\\right\\same\\two.bin"]
        );
        assert_ne!(
            left.children[0].children[0].is_hard_link_secondary,
            right.children[0].children[0].is_hard_link_secondary
        );
    }
    #[test]
    fn capability_is_truthful() {
        let c = probe_volume(Path::new("C:\\"));
        #[cfg(not(windows))]
        assert!(!c.supports_raw_mft);
        assert!(!c.reason.is_empty())
    }
}

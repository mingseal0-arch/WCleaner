use crate::i18n::Lang;
use crate::models::CleanerEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryInfo {
    pub key: String,
    pub order: i32,
}

pub fn resolve_category(entry: &CleanerEntry) -> CategoryInfo {
    if let Some(code) = entry.lang_sec_ref {
        let mapped = match code {
            3006 => Some(("Microsoft Edge", 5)),
            3021 => Some(("Applications", 10)),
            3022 => Some(("Internet", 20)),
            3023 => Some(("Multimedia", 30)),
            3024 => Some(("Utilities", 40)),
            3025 => Some(("Windows", 1)),
            3026 => Some(("Mozilla Firefox", 60)),
            3027 => Some(("Opera", 70)),
            3028 => Some(("Safari", 80)),
            3029 => Some(("Google Chrome", 90)),
            3030 => Some(("Thunderbird", 100)),
            3031 => Some(("Microsoft Store", 110)),
            3033 => Some(("Vivaldi", 130)),
            3034 => Some(("Brave", 140)),
            3035 => Some(("Opera GX", 150)),
            3036 => Some(("Spotify", 160)),
            3037 => Some(("Avast Secure Browser", 170)),
            3038 => Some(("AVG Secure Browser", 180)),
            3039 => Some(("Arc", 190)),
            3040 => Some(("iTunes", 200)),
            3042 => Some(("WhatsApp", 210)),
            3043 => Some(("Norton Secure Browser", 220)),
            3044 => Some(("Avira Secure Browser", 230)),
            _ => None,
        };
        if let Some((name, order)) = mapped {
            return CategoryInfo {
                key: name.to_string(),
                order,
            };
        }
    }

    if let Some(section) = &entry.section {
        if !section.trim().is_empty() {
            let order = if section == "国产常用软件" || section.eq_ignore_ascii_case("Chinese Apps")
            {
                2
            } else {
                1000
            };
            return CategoryInfo {
                key: section.trim().to_string(),
                order,
            };
        }
    }

    CategoryInfo {
        key: "Other Applications".to_string(),
        order: 2000,
    }
}

pub fn localize_category(key: &str, lang: Lang) -> String {
    match (lang, key) {
        (Lang::ZhCn, "Windows") => "Windows 系统".into(),
        (Lang::ZhCn, "Applications") => "应用程序".into(),
        (Lang::ZhCn, "Internet") => "网络与浏览器".into(),
        (Lang::ZhCn, "Multimedia") => "多媒体".into(),
        (Lang::ZhCn, "Utilities") => "实用工具".into(),
        (Lang::ZhCn, "Other Applications") => "其他应用".into(),
        (Lang::ZhCn, "Chinese Apps") => "国产常用软件".into(),
        (Lang::EnUs, "国产常用软件") => "Chinese Apps".into(),
        _ => key.to_string(),
    }
}

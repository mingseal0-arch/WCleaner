use anyhow::Result;
use clap::{Parser, Subcommand};
use std::sync::atomic::AtomicBool;
use wcleaner_core::category::{localize_category, resolve_category};
use wcleaner_core::detector::DetectionService;
use wcleaner_core::i18n::Lang;
use wcleaner_core::models::{format_bytes, CleanerEntry};
use wcleaner_core::parser::Winapp2Parser;
use wcleaner_core::scanner::CleaningService;
use wcleaner_core::settings::AppSettings;
use wcleaner_core::tweaks::{localize_tweak_category, TweakDatabase, TweakState};
use wcleaner_core::{
    custom_rules_dir, resolve_data_file, EMBEDDED_WINAPP2_INI, EMBEDDED_WINAPP_CN_INI,
};

#[derive(Parser)]
#[command(name = "wcleaner-cli", version, about = "WCleaner CLI — Windows 清理与系统优化工具")]
struct Cli {
    /// 界面语言 (zh-CN 或 en-US)
    #[arg(long, global = true)]
    lang: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 列出本机检测到的清理条目
    List {
        #[arg(short, long)]
        filter: Option<String>,
    },
    /// 扫描可清理的垃圾文件与注册表项（不删除）
    Scan {
        #[arg(short, long)]
        filter: Option<String>,
        /// 扫描全部条目（默认仅扫描勾选为 Default=True 的安全条目）
        #[arg(long)]
        all: bool,
        /// 以 JSON 格式输出结果
        #[arg(long)]
        json: bool,
    },
    /// 执行清理操作
    Clean {
        #[arg(short, long)]
        filter: Option<String>,
        /// 清理全部匹配条目（默认仅清理 Default=True 的安全条目）
        #[arg(long)]
        all: bool,
    },
    /// 查看或应用系统优化项 (Tweaks)
    Tweaks {
        #[arg(long)]
        apply: Option<String>,
        #[arg(long)]
        reset: Option<String>,
    },
}

fn load_detected_entries(settings: &AppSettings) -> Vec<CleanerEntry> {
    let mut raw = Vec::new();
    if settings.enable_winapp_cn {
        if let Some(p) = resolve_data_file("winapp_cn.ini") {
            if let Ok(list) = Winapp2Parser::parse_file(&p) {
                raw.extend(list);
            }
        } else {
            raw.extend(Winapp2Parser::parse(EMBEDDED_WINAPP_CN_INI, "winapp_cn.ini"));
        }
    }
    if settings.enable_winapp2 {
        if let Some(p) = resolve_data_file("Winapp2.ini") {
            if let Ok(list) = Winapp2Parser::parse_file(&p) {
                raw.extend(list);
            }
        } else {
            raw.extend(Winapp2Parser::parse(EMBEDDED_WINAPP2_INI, "Winapp2.ini"));
        }
    }
    if let Some(custom) = &settings.custom_database_path {
        let p = std::path::Path::new(custom);
        if p.exists() {
            if let Ok(list) = Winapp2Parser::parse_file(p) {
                raw.extend(list);
            }
        }
    }
    let custom_dir = custom_rules_dir();
    if custom_dir.is_dir() {
        if let Ok(rd) = std::fs::read_dir(custom_dir) {
            for item in rd.flatten() {
                let p = item.path();
                if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                }
            }
        }
    }

    let detector = DetectionService::new();
    raw.into_iter().filter(|e| detector.is_installed(e)).collect()
}

fn filter_entries(entries: Vec<CleanerEntry>, filter: Option<&str>, include_all: bool) -> Vec<CleanerEntry> {
    let f = filter.map(|s| s.to_lowercase());
    entries
        .into_iter()
        .filter(|e| {
            let match_filter = match &f {
                Some(q) => e.name.to_lowercase().contains(q),
                None => true,
            };
            // --filter only narrows by name; it must not bypass the Default safety gate.
            let match_default = include_all || e.default_selected;
            match_filter && match_default
        })
        .collect()
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut settings = AppSettings::load();
    let lang = cli
        .lang
        .as_deref()
        .map(Lang::from_code)
        .unwrap_or(settings.language);

    match cli.command {
        Commands::List { filter } => {
            let entries = filter_entries(load_detected_entries(&settings), filter.as_deref(), true);
            for e in &entries {
                let cat = localize_category(&resolve_category(e).key, lang);
                let mark = if e.default_selected { "*" } else { " " };
                println!("[{}] [{}] {}", mark, cat, e.name);
            }
            if lang == Lang::ZhCn {
                println!("共检测到 {} 个条目（* 表示默认安全项）。", entries.len());
            } else {
                println!("{} entries detected (* = default safe).", entries.len());
            }
        }
        Commands::Scan { filter, all, json } => {
            let entries = filter_entries(load_detected_entries(&settings), filter.as_deref(), all);
            let svc = CleaningService::new(settings.parsed_exclusions());
            let cancel = AtomicBool::new(false);
            let results = svc.scan_entries(&entries, &cancel);

            if json {
                println!("{}", serde_json::to_string_pretty(&results)?);
                return Ok(());
            }

            let mut total_bytes = 0u64;
            let mut total_files = 0usize;
            let mut total_reg = 0usize;
            for r in &results {
                total_bytes += r.total_bytes;
                total_files += r.files.len();
                total_reg += r.reg_keys.len();
                println!(
                    "  {} — {} ({} files, {} reg)",
                    r.entry_name,
                    format_bytes(r.total_bytes),
                    r.files.len(),
                    r.reg_keys.len()
                );
            }
            if lang == Lang::ZhCn {
                println!(
                    "扫描完成：共 {} 个条目，{} 个文件，{} 条注册表项，预计可释放 {}（尚未删除）。",
                    results.len(),
                    total_files,
                    total_reg,
                    format_bytes(total_bytes)
                );
            } else {
                println!(
                    "Scan complete: {} entries, {} files, {} registry items, {} reclaimable.",
                    results.len(),
                    total_files,
                    total_reg,
                    format_bytes(total_bytes)
                );
            }
        }
        Commands::Clean { filter, all } => {
            let entries = filter_entries(load_detected_entries(&settings), filter.as_deref(), all);
            let svc = CleaningService::new(settings.parsed_exclusions());
            let cancel = AtomicBool::new(false);
            let scans = svc.scan_entries(&entries, &cancel);
            let cleaned = svc.clean_scan_results(&scans, &entries, &cancel);

            let total_bytes: u64 = cleaned.iter().map(|c| c.freed_bytes).sum();
            let total_items: usize = cleaned
                .iter()
                .map(|c| c.deleted_files + c.deleted_reg_keys)
                .sum();
            let skipped: usize = cleaned.iter().map(|c| c.skipped_files).sum();
            settings.record_clean(total_bytes, total_items);

            if lang == Lang::ZhCn {
                println!(
                    "清理完成：删除 {} 个项目，释放 {}（跳过 {} 个占用文件）。",
                    total_items,
                    format_bytes(total_bytes),
                    skipped
                );
            } else {
                println!(
                    "Clean complete: {} items removed, {} freed ({} skipped).",
                    total_items,
                    format_bytes(total_bytes),
                    skipped
                );
            }
        }
        Commands::Tweaks { apply, reset } => {
            let db = TweakDatabase::load_default();

            if let Some(target) = apply {
                let q = target.to_lowercase();
                if let Some(rule) = db.rules.iter().find(|r| {
                    r.id.to_lowercase().contains(&q)
                        || db.display_name(r, lang).to_lowercase().contains(&q)
                }) {
                    TweakDatabase::apply(rule)?;
                    println!("Applied: {}", db.display_name(rule, lang));
                } else {
                    println!("No matching tweak found for '{}'", target);
                }
            } else if let Some(target) = reset {
                let q = target.to_lowercase();
                if let Some(rule) = db.rules.iter().find(|r| {
                    r.id.to_lowercase().contains(&q)
                        || db.display_name(r, lang).to_lowercase().contains(&q)
                }) {
                    TweakDatabase::reset(rule)?;
                    println!("Reset: {}", db.display_name(rule, lang));
                } else {
                    println!("No matching tweak found for '{}'", target);
                }
            } else {
                for rule in db.rules.iter().filter(|r| r.applies_to_current_os()) {
                    let state = match TweakDatabase::check_state(rule) {
                        TweakState::Applied => if lang == Lang::ZhCn { "已应用" } else { "Applied" },
                        TweakState::Open => if lang == Lang::ZhCn { "未应用" } else { "Open" },
                    };
                    let cat = localize_tweak_category(&rule.category, lang);
                    println!("[{}] [{}] {}", state, cat, db.display_name(rule, lang));
                }
            }
        }
    }

    Ok(())
}

[<a href="README_ZH.md">简体中文</a>] | [<a href="README.md">English</a>]

# WCleaner

Modern, transparent, single-file Windows cleaner and system tweaker written in **Rust**.

- **Zero ads, zero telemetry, zero nag banners**
- **Single standalone executable (`WCleaner-win-x64.exe`)** with all cleaning rules and system tweak translations embedded
- **Full Simplified Chinese & English UI** with Light / Dark themes

## Features

- **Overview Dashboard**: Live read-only Fluent 2 summary of cumulative space freed, per-drive capacity ring gauges, and module status.
- **Cache Cleaner (with Quarantine)**: Unified direct multi-category scanner for Windows system caches (`SoftwareDistribution\Download`, Delivery Optimization, logs, dumps, thumbnails), browsers (multi-profile), installed apps & GPU shaders, and AI/dev caches — with same-volume **Quarantine (reversible)** and Direct Delete modes.
- **Duplicate File Finder**: Detects identical-content/same-size (SHA-256), same filename, and numbered copies (`file (1).pdf`, `file - 副本.jpg`, `file_2.zip`), with smart selection, Recycle Bin, and Permanent Delete.
- **Large Files & Empty Folders**: Cross-drive large file finder with category/size filters and bottom-up safe empty folder cleaner.
- **Software Uninstaller & Leftover Cleaner**: Launches official uninstallers, watches for completion, detects locking processes, and scans post-uninstall residuals and system-wide orphan entries/folders (with automatic UTF-16LE `.reg` backups).
- **Disk Space Analyzer**: Interactive donut chart and drill-down directory tree with fast NTFS MFT acceleration and safe directory fallback.
- **Folder Migration**: Transactional cross-volume directory migration using NTFS junctions with precheck, copy verification, automatic rollback, and one-click restore.
- **Registry Cleaner**: Scans orphaned uninstall/startup/App Paths/MUI/firewall/file-association/context-menu/MRU entries with automatic UTF-16LE `.reg` backup before cleaning.
- **System Tweaks & Toolbox**: 98 reversible Windows registry tweaks (with full Chinese/English UI), Startup Manager, Context Menu Manager (`LegacyDisable`), SSD TRIM / Power Plan toggles, and Network Diagnostics & Repair.
- **CLI (`wcleaner-cli`)**: Built-in `Winapp2.ini` (4,100+ rules) + `winapp_cn.ini` (80+ Chinese & productivity app rules) for `list`, `scan`, `clean`, `tweaks`, `apps`, `uninstall`, `disk-capability`, and `migration-*` commands.

## Workspace Structure

```text
├── crates/
│   ├── wcleaner-core/   # Direct cleaner, quarantine, duplicates, large/empty scans, MFT disk analyzer, migration, registry, uninstaller, tweaks
│   ├── wcleaner-gui/    # Native Rust Fluent 2 GUI (eframe/egui) -> WCleaner-win-x64.exe
│   └── wcleaner-cli/    # CLI tool for scripting & automation
├── packaging/msix/      # Microsoft Store MSIX packaging templates & assets
├── rules/
│   ├── winapp_cn.ini    # 80+ Chinese & productivity app rules
│   ├── migration/       # Verified app migration catalog & directory explanations
│   └── tweaks/          # WinRules.ini & zh-CN.ini translations
└── Winapp2.ini          # Community cleaning database
```

## Build

```bash
cargo test --workspace
cargo build --release --bin wcleaner
```

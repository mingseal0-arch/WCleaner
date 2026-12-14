[<a href="README_ZH.md">简体中文</a>] | [<a href="README.md">English</a>]

# WCleaner

Modern, transparent, single-file Windows cleaner and system tweaker written in **Rust**.

- **Zero ads, zero telemetry, zero nag banners**
- **Single standalone executable (`WCleaner-win-x64.exe`)** with all cleaning rules and system tweak translations embedded
- **Full Simplified Chinese & English UI** with Light / Dark themes

## Features

- **System & App Cleaner**: Built-in `Winapp2.ini` (4,100+ community rules) + `winapp_cn.ini` (60+ Chinese & productivity apps) + custom `.ini` rules.
- **Duplicate File Finder**: Detects identical-content/same-size (SHA-256), same filename, and numbered copies (`file (1).pdf`, `file - 副本.jpg`, `file_2.zip`), with Recycle Bin and Permanent Delete options.
- **AI & Build Cache Cleaner**: Cleans Cursor, Windsurf, Trae, Kiro, VS Code, Antigravity, JetBrains, Claude Desktop, Ollama, HuggingFace, ModelScope, PyTorch, CUDA/AMD/Intel GPU caches, package managers (`pip/uv/conda/npm/pnpm/bun/cargo/go`), and project build artifacts (`target`, `.next`, `__pycache__`, `obj`, `*.tmp`).
- **Windows Update Caches**: `SoftwareDistribution\Download` and Delivery Optimization caches ship as built-in cleaner rules (Windows re-downloads what it needs), scanned and cleaned together with everything else.
- **Recycle Bin**: Shows how much the bin occupies and empties it behind a confirmation.
- **System Tweaks**: 98 reversible Windows registry tweaks with full Chinese descriptions.

## Workspace Structure

```text
├── crates/
│   ├── wcleaner-core/   # Winapp2 parser, parallel scanner, duplicates, AI/update cache, recycle bin, tweaks
│   ├── wcleaner-gui/    # Native Rust GUI (eframe/egui) -> WCleaner-win-x64.exe
│   └── wcleaner-cli/    # CLI tool for scripting & automation
├── rules/
│   ├── winapp_cn.ini    # 60+ Chinese & productivity app rules
│   └── tweaks/          # WinRules.ini & zh-CN.ini translations
└── Winapp2.ini          # Community cleaning database
```

## Build

```bash
cargo test --workspace
cargo build --release --bin wcleaner
```

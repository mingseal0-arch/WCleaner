[<a href="README.md">English</a>] | [<a href="README_ZH.md">简体中文</a>]

# WCleaner

基于 Rust 原生构建的轻量、透明的 Windows 系统清理与优化工具——零广告、零遥测、零付费升级弹窗、无外部依赖，单个独立可执行文件即可运行。

## 核心特性

- **单文件独立 EXE（`WCleaner-win-x64.exe`）**：全部清理规则库（`Winapp2.ini`、60+ 国产常用软件规则、98 条系统优化规则与完整简体中文翻译）均直接内嵌，下载双击即可使用，无需解压或安装运行时。
- **系统与软件垃圾清理**：
  - 兼容社区维护的 `Winapp2.ini`（4,100+ 规则）与内置国产常用软件规则库 `rules/winapp_cn.ini`（60+ 款，涵盖社交办公、网盘下载、输入法、影音娱乐、游戏加速器、国产浏览器、开发与远程工具等）。
  - 支持“默认清理 / 选择清理 / 国产软件 / 系统与浏览器 / 扫描结果”分组视图，扫描结果支持按文件精细勾选与一键打开所在目录。
- **重复文件查找与清理**：
  - 支持**同大小 / SHA-256 内容校验**、**同名文件**、**多序号副本**（如 `file (1).pdf`、`file - 副本.jpg`、`file_2.zip`）。
  - 智能勾选冗余副本，支持**移至回收站**或**永久删除**。
- **AI 与编译缓存清理**：
  - 自动检测并清理 Cursor、Windsurf、Trae、Kiro、VS Code、Antigravity、Zed、JetBrains、Claude Desktop、LM Studio、Ollama、HuggingFace、ModelScope、PyTorch/Triton、NVIDIA/AMD/Intel GPU 着色器缓存、pip/uv/Conda/Poetry/npm/pnpm/Bun/Cargo/Go 缓存。
  - 支持添加本地代码目录深度扫描 `target`、`.next`、`__pycache__`、`obj`、`*.tmp` 等编译与 AI 临时文件。
- **Windows 更新缓存清理**：
  - 扫描并清理 `%SystemRoot%\SoftwareDistribution\Download` 与传递优化缓存（清除后系统会按需重新下载，不影响已安装更新）。
  - 支持逐项勾选，可选择**移至回收站**或**永久删除**。
- **回收站清理**：清理页直接显示回收站占用体积与条目数，确认后一键永久清空。
- **系统优化（System Tweaks）**：内置 98 条可逆 Windows 注册表优化规则（带完整简体中文说明），支持一键启用与还原。
- **自定义规则与全局排除**：支持在线编辑自定义 INI 规则与全局路径/文件排除项，支持配置导入导出。
- **命令行版本（`wcleaner-cli`）**：支持 `list`、`scan --json`、`clean`、`tweaks` 等自动化静默任务。

## 构建方式

本项目为标准 Rust Workspace（`crates/wcleaner-core`、`crates/wcleaner-gui`、`crates/wcleaner-cli`），每次推送至 `main` 分支均由 GitHub Actions（`windows-latest` MSVC）自动运行单元测试并构建单文件 **`WCleaner-win-x64.exe`** 与 SHA-256 校验文件。

```powershell
cargo test --workspace
cargo build --release --bin wcleaner
```

## 系统要求

- Windows 10 / Windows 11（64 位）
- 无需额外运行时（.NET / WebView2 均不需要）

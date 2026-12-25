[<a href="README.md">English</a>] | [<a href="README_ZH.md">简体中文</a>]

# WCleaner

基于 Rust 原生构建的轻量、透明的 Windows 系统清理与优化工具——零广告、零遥测、零付费升级弹窗、无外部依赖，单个独立可执行文件即可运行。

## 核心特性

- **单文件独立 EXE（`WCleaner-win-x64.exe`）**：全部规则库（`Winapp2.ini`、80+ 国产常用软件规则、98 条系统优化规则与完整中英双语界面）均直接内嵌，下载双击即可运行，无需解压或安装运行时。
- **状态总览（Overview）**：Fluent 2 风格只读仪表盘，展示累计释放空间趋势、各磁盘实时容量环形表与模块状态。
- **缓存清理与安全隔离区**：
  - 统一多维度直检引擎，涵盖 Windows 系统缓存（临时文件、更新下载 `SoftwareDistribution\Download`、传递优化、日志、转储、缩略图）、多配置档案浏览器缓存、已安装应用与 GPU 着色器缓存、以及 AI 客户端与开发运行时缓存。
  - 支持**隔离区（同卷可恢复）**与**直接删除**两种清理模式，并提供独立隔离区管理（一键还原 / 二次确认彻底清空）。
- **重复文件查找**：支持同内容（SHA-256 校验）、同大小、同名文件及多序号副本（如 `file (1).pdf`、`file - 副本.jpg`、`file_2.zip`），支持智能勾选与回收站/永久删除。
- **大文件查找与空文件夹清理**：支持跨盘符按体积阈值和文件类型筛选大文件，以及自底向上的安全空目录扫描与非递归清理。
- **软件卸载与残留清理**：调用官方卸载程序并后台监听退出，自动检测占用进程、扫描卸载后目录/缓存/快捷方式/注册表残留及系统级孤立残留，清理注册表前自动生成 UTF-16LE `.reg` 备份。
- **磁盘空间分析**：交互式环形饼图与逐层下钻目录树，支持管理员下 NTFS MFT 高速扫描与常规遍历回退。
- **目录迁移**：基于 NTFS Junction 的事务型跨盘目录迁移，支持迁移预检、复制校验、异常自动回滚与一键还原。
- **注册表清理**：扫描失效卸载项、启动项、App Paths、MUI、防火墙规则、文件关联、右键菜单与历史记录，删除前强制生成可双击恢复的 `.reg` 备份。
- **系统调整与工具箱**：内置 98 条可逆 Windows 注册表优化规则、开机启动项管理、右键菜单管理（原生 `LegacyDisable` 无损开关）、SSD TRIM / 电源计划切换与网络诊断修复。
- **命令行版本（`wcleaner-cli`）**：支持 `list`、`scan`、`clean`、`tweaks`、`apps`、`uninstall`、`disk-capability`、`migration-*` 等自动化命令。

## 构建方式

本项目为标准 Rust Workspace（`crates/wcleaner-core`、`crates/wcleaner-gui`、`crates/wcleaner-cli`），每次推送至 `main` 分支均由 GitHub Actions（`windows-latest` MSVC）自动运行单元测试并构建单文件 **`WCleaner-win-x64.exe`** 与 SHA-256 校验文件。

```powershell
cargo test --workspace
cargo build --release --bin wcleaner
```

## 系统要求

- Windows 10 / Windows 11（64 位）
- 无需额外运行时（.NET / WebView2 均不需要）

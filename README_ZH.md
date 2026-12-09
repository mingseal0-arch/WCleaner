[<a href="README.md">English</a>] | [<a href="README_ZH.md">简体中文</a>] | [<a href="README_ID.md">Indonesia</a>] | [<a href="README_PL.md">Polski</a>]

# WCleaner / FluentCleaner

现代、透明的 Windows 清理与系统优化工具——无间谍软件、无恐吓式弹窗、无暗黑套路、无付费升级垃圾、无虚假注册表“魔法”。

<img width="1600" height="900" alt="FluentCleaner 现代版与经典版" src="FluentCleaner/Assets/Banner.png" />

<table>
<tr>
<td align="center" width="20%"><h3>4,126</h3>内置清理规则<br><sub>Windows 磁盘清理：32</sub></td>
<td align="center" width="20%"><h3>1:1</h3>与“设置 › 存储”精确到 KB<br><sub>直接调用存储感知原生处理程序</sub></td>
<td align="center" width="20%"><h3>0.3 s</h3>点击到全部规则加载完成<br><sub>0.13 秒呈现窗口</sub></td>
<td align="center" width="20%"><h3>1 MB</h3>面向老旧电脑的经典版<br><sub>仅需系统自带 .NET 4.8</sub></td>
<td align="center" width="20%"><h3>0</h3>零广告、零遥测、零 Pro 推销<br><sub>纯粹、克制的开源工具</sub></td>
</tr>
</table>

## 主要特性

- **Rust 原生重构（WCleaner Workspace）**：
  - **`wcleaner-core`**：独立核心引擎，完整兼容 `Winapp2.ini` 与 `WinRules.ini`，基于 `rayon` 并行扫描，内置浏览器扩展数据受保护路径机制与全局排除项。
  - **`wcleaner-gui` (`wcleaner.exe`)**：现代 Windows 11 Fluent 风格桌面端（左侧导航栏 + KPI 指标卡片 + 圆角卡片布局 + 深浅主题），自动加载微软雅黑中文字体，**零广告、零遥测、零捐赠横幅**。
  - **重复文件查找与清理**：支持**同大小/SHA-256 内容校验**、**同名文件**、**多序号副本**（如 `file (1).pdf`、`file - 副本.jpg`、`file_2.zip`），支持智能勾选冗余项，并可选择**删除到回收站**或**永久删除**。
  - **AI 与编译缓存清理**：一键扫描清理 Cursor、Windsurf、Trae、Kiro、Claude Desktop、LM Studio、Ollama、HuggingFace、PyTorch/Triton、NVIDIA CUDA/DXCache、pip/uv/npm/cargo 缓存，并支持添加代码目录深度清理 Rust `target`、`.next`、`__pycache__`、`obj` 及 `*.tmp/*.bak` 等编译与 AI 临时产物。
  - **`wcleaner-cli` (`wcleaner-cli.exe`)**：命令行与静默自动化工具（支持 `list`、`scan --json`、`clean`、`tweaks`）。
- **内置国产常用软件规则库（`rules/winapp_cn.ini`）**：
  - 覆盖微信、QQ / QQ NT、TIM、钉钉、飞书、WPS Office、百度网盘、网易云音乐、哔哩哔哩、腾讯会议、夸克网盘、剪映专业版，仅清理安全缓存与日志，绝不触碰聊天记录与个人文档。
- **完整简体中文支持**：
  - Rust 版默认简体中文并支持一键切换 English。
  - 同步补全原 WinUI 3 版 `Resources.resw`（388/388）与全部 98 条系统优化规则翻译（`zh-CN.ini`）。
- **单文件独立 EXE + GitHub Actions 自动编译**：
  - 全部规则库（`Winapp2.ini`、`winapp_cn.ini`、`WinRules.ini` 及简体中文翻译）直接内嵌于程序内部，双击单个 **`WCleaner-win-x64.exe`** 即可运行，无需解压或携带任何外部文件夹。

## 清理规则数据库

所有清理规则均为纯文本文件，执行前清晰可见、可审计：

| 文件 | 说明 | 默认状态 |
|---|---|---|
| **Winapp2.ini** | 4,100+ 条社区维护的应用与 Windows 清理规则 | 随软件内置，可在“设置”中一键更新 |
| **Winsys.ini** | Windows 原生磁盘清理处理程序（如 Windows.old、更新残留、旧驱动） | 随软件内置，以管理员身份运行时显示 |
| **Winsys2.ini** | 其余磁盘清理项（回收站、缩略图、临时文件、传递优化等，无需管理员） | 可选，放置于程序目录或 `%LocalAppData%\FluentCleaner` |
| **Winapp3.ini** | 来自上游 Winapp2 项目的激进规则（标注“风险自负”） | 默认关闭，可在“设置”中按需下载启用 |

## 切换中文界面

- **现代版**：打开 **设置（Settings） → 常规（General） → 语言（Language）**，选择 **中文（简体）** 或 **跟随系统（System default）**，重启应用即可生效。
- **经典版**：打开 **选项（Options） → 设置（Settings） → 语言（Language）**，选择 **简体中文（zh-CN）**。

## 系统要求

- **现代版**：Windows 10 2004（Build 19041）及以上或 Windows 11；便携版需安装 Windows App SDK 2.0.1 运行时。
- **经典版**：Windows 10 / 11（系统内置 .NET Framework 4.8）。

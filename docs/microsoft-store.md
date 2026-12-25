# Microsoft Store 上架指南（MSIX）

由于 SignPath 开源签名申请被驳回，通过 **Microsoft Store** 分发 MSIX 安装包是最可靠且**零证书费用**的正式签名方案：微软在审核通过后会自动为包签名，用户下载与安装不再触发 Chrome Safe Browsing 或 Windows SmartScreen 拦截。

仓库已准备好全部打包文件：
- [AppxManifest.xml.template](../packaging/msix/AppxManifest.xml.template)（`runFullTrust` 桌面桥接清单，`zh-CN` / `en-US`）
- [build-msix.ps1](../packaging/msix/build-msix.ps1)（调用 Windows SDK `makepri.exe` 与 `makeappx.exe` 生成 `.msix`）
- `packaging/msix/Assets/`（已从 `AppIcon.ico` 生成的标准 Store 磁贴、任务栏与启动屏 PNG 资源，另附 `StoreListingIcon-300x300.png` 供商店后台上传）
- [.github/workflows/build-rust.yml](../.github/workflows/build-rust.yml)（每次 `windows-latest` 构建会自动生成 `WCleaner-msix-x64` 产物）

---

## 一、注册免费个人开发者账号（仅需你本人完成）

微软现已取消 Microsoft Store 个人开发者账号的 $19 注册费，**完全免费、无需信用卡**：

1. 打开 <https://storedeveloper.microsoft.com/>，选择 **Individual developer (free)** 注册。
2. 准备有效身份证件并完成人脸/证件实名核验。
3. 进入 Partner Center → **Apps and games** → **New product** → **MSIX or PWA app**，保留名称 **`WCleaner`**（若被占用可选 `WCleaner - Windows Cleaner`）。

---

## 二、获取身份信息并填入 GitHub Actions 变量

在 Partner Center 应用页面左侧打开 **Product management → Product identity**，复制以下 3 个字段：

| Partner Center 字段 | GitHub Repository Variable 名称 | 示例 |
|---|---|---|
| `Package/Identity/Name` | `MSSTORE_IDENTITY_NAME` | `12345YourName.WCleaner` |
| `Package/Identity/Publisher` | `MSSTORE_PUBLISHER` | `CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX` |
| `Package/Properties/PublisherDisplayName` | `MSSTORE_PUBLISHER_DISPLAY_NAME` | `Your Display Name` |

填入位置：GitHub 仓库 → **Settings → Secrets and variables → Actions → Variables**。

> 未配置上述变量前，CI 仍会使用占位身份打包验证 MSIX 结构是否正常，但**占位身份的 `.msix` 不能直接上传商店**。配置后重新运行 CI 或推送 `v*` tag 即可得到正式可提交的 `WCleaner-win-x64.msix`。

---

## 三、本地认证测试（WACK，推荐）

提交前可在安装了 Windows 10/11 SDK 的电脑上，用 **Windows App Certification Kit (WACK)** 对 `WCleaner-win-x64.msix` 进行检查（需先用自签名证书签名或在商店测试模式安装）。

---

## 四、在 Partner Center 提交审核

1. 创建 **Submission**，在 **Packages** 上传 CI 生成的 `WCleaner-win-x64.msix`（商店后台会自动完成最终签名，无需自己购买 OV 代码签名证书）。
2. 在 **Store listings** 上传 `packaging/msix/Assets/StoreListingIcon-300x300.png` 及应用截图（建议中英文各一份）。
3. 由于清单声明了 `runFullTrust`，必须在 **Submission options → Notes for certification** 用英文说明用途，可直接粘贴以下草稿：

```text
WCleaner is a free, open-source (MIT-licensed) Windows maintenance utility written in Rust.
Full source code: https://github.com/mingseal0-arch/WCleaner

Why runFullTrust is required:
- WCleaner scans and cleans user-selected browser caches, application/AI tool caches,
  and system temporary directories, finds duplicate/large/empty files, analyzes disk usage,
  and guides users through uninstalling installed desktop software and reviewing leftovers.
- Standard AppContainer sandboxing cannot inspect installed desktop apps, arbitrary user
  directories, or system temp folders.

Safety & transparency:
- The executable runs asInvoker (does not force elevation on launch). Optional elevation is
  requested explicitly via UAC only when the user chooses to remove protected leftovers or
  repair HKLM entries.
- No files are deleted automatically without explicit user selection and confirmation.
- Registry backups are exported as standard UTF-16LE .reg files before removal, and system
  tweak snapshots support one-click rollback.
- Cleanup supports a recoverable Quarantine mode alongside direct delete.
- No telemetry, ads, or bundled software.
```

---

## 五、上架风险与注意事项（务必提前知晓）

1. **系统清理与注册表工具审核较严**
   微软官方不鼓励无差别修改注册表或破坏系统稳定性的工具。如果审核以安全性/策略原因退回：
   - 确认商店描述中强调“**开源、透明、用户手动确认、可回滚备份、无吓唬式弹窗**”；
   - 若被明确要求限制某项功能（例如“注册表清理”或“目录迁移中的 PowerShell Junction 调用”），可为 Store 构建版本通过 feature flag 默认隐藏对应入口，保留 GitHub 独立版全部功能。
2. **MSIX 文件与注册表虚拟化**
   打包后的 `runFullTrust` 应用对部分 `AppData` 路径与 `HKCU` 写入默认走容器虚拟化：
   - 务必在真实 MSIX 安装后重点回归：**缓存清理**、**孤立残留扫描**、**注册表备份恢复**、**提权重启后读取 `pending_elevated.json`** 以及 **目录迁移**。
   - 若确认 UAC 提权或路径访问受虚拟化影响，可再按 Microsoft 文档评估是否在清单中补充 `allowElevation` 或 `unvirtualizedResources`（注意这两项会进一步提高审核严格度）。
3. **版本同步**
   每次发版需先更新根 `Cargo.toml` 的 `version`（例如 `1.0.1`），CI 会自动将其转换为 MSIX 要求的四段格式 `1.0.1.0`；同一包在 Partner Center 每次提交必须高于上一版版本号。

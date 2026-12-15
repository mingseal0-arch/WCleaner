# Safe Browsing False-Positive Review — WCleaner v1.0.0

Chrome hard-blocks the v1.0.0 release download ("已屏蔽危害的下载内容" /
"Blocked harmful download"). This block is keyed to the **file hash**, so
future signed releases do not unblock it — the only way to clear the existing
asset is a review request to Google Safe Browsing.

> ⚠️ 注意：`safebrowsing.google.com` 在中国大陆网络下无法直接访问，提交申诉
> 需要可用网络。表单需要填写一个联系邮箱（任意真实邮箱即可）。

## Where to submit

<https://safebrowsing.google.com/safebrowsing/report_error/>

Choose the option for a **downloaded file being wrongly flagged** (the form
asks for the flagged URL / file details), then paste the text below.

## Flagged file details

| Field | Value |
|---|---|
| Download URL | `https://github.com/mingseal0-arch/WCleaner/releases/download/v1.0.0/WCleaner-win-x64.exe` |
| File name | `WCleaner-win-x64.exe` |
| Size | 7,009,792 bytes |
| SHA256 | `2fc5ae35b129afaa9507147a9fd49640f2700c033b5025fa3daf774806a91494` |
| Hosted on | GitHub Releases (release-assets.githubusercontent.com) |

## Submission text (English — paste into the review form)

> **Subject: False positive — legitimate open-source Windows utility blocked as harmful**
>
> Flagged file:
> - URL: https://github.com/mingseal0-arch/WCleaner/releases/download/v1.0.0/WCleaner-win-x64.exe
> - SHA256: 2fc5ae35b129afaa9507147a9fd49640f2700c033b5025fa3daf774806a91494
>
> WCleaner is a free, open-source (MIT-licensed) Windows system maintenance
> tool written in Rust. Its complete source code is publicly available at
> https://github.com/mingseal0-arch/WCleaner, and the flagged binary is
> built reproducibly by GitHub Actions directly from the tagged source —
> there is no obfuscation, packing, or third-party bundling.
>
> The tool performs legitimate maintenance tasks: clearing browser caches,
> AI tool caches, system temporary files, and residual data left behind by
> uninstalled software. Its file-deletion and registry-cleanup behavior
> likely triggers heuristic "riskware/PUA" classification, but this is a
> false positive: the software is fully transparent, the source is auditable,
> and every release publishes SHA256 checksums for verification.
>
> The project is also in the process of obtaining a trusted code-signing
> certificate through the SignPath Foundation open-source program, which
> will further establish publisher identity and reputation.
>
> We respectfully request a review and removal of this file from the
> harmful-download blocklist. Thank you.

## After submitting

- Google's review usually takes from a few days to a couple of weeks.
- If the verdict changes, Chrome will allow the download again without any
  action on the file's side (same hash).
- Track the related code-signing effort in `docs/code-signing.md`.
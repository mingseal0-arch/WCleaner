# Code Signing Plan (SignPath Foundation)

## Why

The v1.0.0 release binary `WCleaner-win-x64.exe` is unsigned. Chrome flagged
the download with a hard Safe Browsing block ("已屏蔽危害的下载内容" /
"Blocked harmful download"). Three factors combine:

1. **No digital signature** — SmartScreen/Safe Browsing distrust unsigned
   executables from unknown publishers.
2. **Zero reputation** — v1.0.0 is brand new with very few downloads.
3. **Sensitive tool category** — cleaners/tweakers that delete files and
   touch the registry are often heuristically classified as PUA/riskware.

The durable fix is a trusted code-signing certificate. Because WCleaner is
MIT-licensed open source, we apply to the **SignPath Foundation** program,
which issues free signing certificates (and CI signing infrastructure) to
qualifying projects.

> Note: signing a *new* release gives the new binary a clean hash and a trust
> signal, but it does **not** un-block the already-flagged v1.0.0 asset. To
> get the old file unblocked, submit a false-positive review at
> <https://safebrowsing.google.com/safebrowsing/report_error/> (Google's
> official Safe Browsing review form). Both paths are complementary.

## Eligibility check

The foundation does not publish formal criteria on its static site; the
following are the expectations generally associated with the program — the
application form is authoritative:

| Requirement | WCleaner |
|---|---|
| OSI-approved license | ✅ MIT (`LICENSE` / `Cargo.toml`) |
| Public source repository | ✅ <https://github.com/mingseal0-arch/WCleaner> |
| Publicly distributed binaries | ✅ GitHub Releases with SHA256 checksums |
| Reasonable user base | ⚠️ Newly released (v1.0.0); needs to grow — be honest in the form and emphasize transparency (public CI, reproducible builds, checksums) |

Application portal: <https://signpath.org/apply> ("Apply for a free
SignPath.io subscription"). The foundation site is <https://signpath.org/>;
verified reachable from this project's network on 2026-12-15. Approved
projects are listed at <https://signpath.org/projects> — worth a look before
applying. Per the site, the foundation is operated by SignPath GmbH (the
company behind SignPath.io): they verify that the binary was built from the
public repository, and the certificate's private key is generated and kept in
SignPath's HSM. No formal eligibility criteria are published on the static
site — the application form itself is authoritative. After approval you
receive a SignPath organization, project, signing policy and API token.

## Application draft (English — paste into the SignPath form)

**Project name:** WCleaner

**Repository:** https://github.com/mingseal0-arch/WCleaner

**License:** MIT (OSI-approved)

**Project description:**

> WCleaner is an open-source Windows system cleaner and tweak tool written in
> Rust. It scans and cleans browser caches, AI tool caches, system temp files
> and leftover uninstall residuals, finds duplicate files, analyzes disk
> usage, and provides a guided software-uninstall flow with residual cleanup.
> It ships as a single self-contained Windows executable (egui GUI) plus a
> CLI. All releases are built reproducibly by GitHub Actions from tagged
> source, and every release publishes SHA256 checksums.

**Why code signing is needed:**

> The distributed executable is unsigned, so browsers (Chrome Safe Browsing /
> Windows SmartScreen) and antivirus products flag the download as risky or
> block it outright, despite the source being fully public and the build
> pipeline reproducible. A trusted certificate would let users verify the
> publisher, eliminate these false-positive download blocks, and give the
> young project a baseline of trust while its reputation grows.

**User base:**

> The project was released recently (v1.0.0) and is in its growth phase. The
> repository is public with full CI/CD, issue tracking and checksummed
> releases; we are committed to keeping the build pipeline transparent and
> auditable. (Adjust with real numbers — stars, downloads, users — if
> available at application time.)

## CI integration (already prepared in this repo)

`.github/workflows/build-rust.yml` contains a **gated** signing path. It is
completely inert until the secrets below exist, so current builds are
unchanged (unsigned, byte-for-byte as before).

Required after SignPath approval — GitHub repo **secrets**:

| Secret | Meaning |
|---|---|
| `SIGNPATH_API_TOKEN` | SignPath API token with submitter permission |
| `SIGNPATH_ORGANIZATION_ID` | SignPath organization ID |

And repository **variables** (non-sensitive):

| Variable | Meaning |
|---|---|
| `SIGNPATH_PROJECT_SLUG` | SignPath project slug |
| `SIGNPATH_POLICY_SLUG` | SignPath signing-policy slug |

Behavior once configured:

- Signing runs **only for `v*` tag releases** (not for branch pushes/PRs).
- Flow: build → upload unsigned EXE as artifact → SignPath signs it →
  signed EXE replaces `dist/WCleaner-win-x64.exe` → SHA256 is computed from
  the **signed** file → artifact + release publish as usual.
- If the signing request fails, the job fails (fail-closed: we never
  silently publish an unsigned binary once signing is configured).

## Next steps

1. [ ] Maintainer: open <https://signpath.org/apply> and submit the
       Foundation application using the draft above.
2. [ ] Wait for approval; collect organization ID, project slug, policy
       slug, API token.
3. [ ] Add the two secrets and two variables to the GitHub repo
       (Settings → Secrets and variables → Actions).
4. [ ] Tag a new release (e.g. `v1.0.1`); verify the published EXE is signed
       (right-click → Properties → Digital Signatures) and that the SHA256
       matches.
5. [ ] Optionally submit the Safe Browsing false-positive review for the old
       v1.0.0 asset so existing downloads are unblocked.
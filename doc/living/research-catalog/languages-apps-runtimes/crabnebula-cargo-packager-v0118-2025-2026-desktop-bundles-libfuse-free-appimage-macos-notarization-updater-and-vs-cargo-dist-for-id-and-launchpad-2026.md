# `cargo-packager` `v0.11.7` → `v0.11.8` (CrabNebula, 2025–2026): Cross-Platform Desktop Bundles, `libfuse`-Free AppImage, macOS Keychain Notarization, Updater, & Contrast vs. `cargo-dist` for `id` & Launchpad

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`#20785`)
- **Primary Upstream**: [`crabnebula-dev/cargo-packager`](https://github.com/crabnebula-dev/cargo-packager) ([releases](https://github.com/crabnebula-dev/cargo-packager/releases), [docs](https://docs.crabnebula.dev/packager/), [configuration reference](https://docs.crabnebula.dev/packager/configuration/), [asset upload docs](https://docs.crabnebula.dev/cloud/cli/upload-assets/))
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

**`cargo-packager`** (Apache-2.0, CrabNebula) extracts the battle-tested desktop bundler and updater machinery from the Tauri ecosystem into a framework-agnostic **CLI and Rust library** (`cargo add cargo-packager --no-default-features`) usable with `tauri`, `wry`, `dioxus`, `egui`, `slint`, `deno`, `wails`, or plain Rust/Node.js executables.

Whereas **`cargo-dist`** focuses on CI-orchestrated GitHub Release pipelines for CLI binaries (shell/PowerShell/Homebrew/MSI installers), **`cargo-packager`** focuses on **native GUI application bundles** (`.dmg`, `.app`, `.deb`, `.AppImage`, Pacman `.tar.gz`/`PKGBUILD`, `.nsis`, `.msi` via WiX), deep-link protocols, file associations, external sidecar binaries (`externalBinaries`), and signed auto-updates (`cargo-packager-updater`). Recent releases (`v0.11.7` Aug 2025 → `v0.11.8` Nov 27, 2025) delivered key hardening directly relevant to **`id`** and **Launchpad** desktop packaging:

1. **`libfuse`-Free AppImage (`v0.11.7`, `#362`)**: Updated `linuxdeploy`'s AppImage plugin so users no longer need legacy `libfuse` installed on modern Linux distributions.
2. **macOS Notarization & Env-Var Signing Fixes (`v0.11.7` `#353`, `v0.11.8` `#376`)**: Added `APPLE_KEYCHAIN_PROFILE` support (`xcrun notarytool store-credentials`) and fixed reading macOS signing certificates from environment variables.
3. **Target Selection & Debian/NSIS Accuracy (`v0.11.8`)**: Fixed a bug where `binaries` in `Cargo.toml` was ignored (packaging all workspace targets, `#377`), allowed explicit Debian `Package` naming (`#321`), and fixed NSIS template file-association rendering (`association.extensions`, `#365`).

---

## 2. Supported Bundle Formats & Configuration Model

From [Get Started](https://docs.crabnebula.dev/packager/) and [Configuration Docs](https://docs.crabnebula.dev/packager/configuration/):

| OS          | Formats                                              | Notes                                                                                                                                                        |
| :---------- | :--------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **macOS**   | `.app`, `.dmg`                                       | Supports universal binaries (`externalBinaries` suffixed `-universal-apple-darwin`), Keychain notarization (`APPLE_KEYCHAIN_PROFILE`), env-var signing certs |
| **Linux**   | `.deb`, `.AppImage`, Pacman (`.tar.gz` + `PKGBUILD`) | Explicit `.deb` `Package` name (`v0.11.8` `#321`); `libfuse`-free AppImage (`v0.11.7` `#362`)                                                                |
| **Windows** | NSIS (`.exe`), WiX (`.msi`)                          | NSIS file-association template fix (`v0.11.8` `#365`)                                                                                                        |

### Configuration & Execution Precedence

- Config sources checked in order: `Packager.toml` → `packager.json` → `[package.metadata.packager]` in `Cargo.toml` (or explicit `-c/--config`).
- **Does NOT compile by default**: Builders supply `beforePackagingCommand` (runs once) or `beforeEachPackageCommand` (runs per format), and must pass matching `--release` or `--profile <name>` flags so `cargo-packager` reads the right target directory.
- **Sidecar Binaries (`externalBinaries`)**: Expects host-triple suffixes on disk (e.g., `sqlite3-x86_64-unknown-linux-gnu`, `sqlite3-x86_64-pc-windows-gnu.exe`) automatically resolved without hardcoding triples in config.
- **Library Embedding**: Disable default features (`--no-default-features`, turning off `cli`) to embed packaging directly inside custom Rust build/release tools or Launchpad orchestrators; optional `tracing` feature available.
- **Distribution**: Available on crates.io (`cargo-packager`) and npm (`@crabnebula/packager`).

---

## 3. Recent Release Highlights (`v0.11.7` → `v0.11.8`)

From [`crabnebula-dev/cargo-packager/releases`](https://github.com/crabnebula-dev/cargo-packager/releases):

- **`v0.11.7` (Aug 6, 2025)**:
  - `#353`: macOS notarization via `APPLE_KEYCHAIN_PROFILE` (`xcrun notarytool store-credentials`).
  - `#362`: Updated `linuxdeploy` AppImage plugin to remove runtime `libfuse` requirement.
- **`v0.11.8` (Nov 27, 2025)**:
  - `#321`: Explicit `Package` name override for `.deb` bundles.
  - `#377`: Fixed bug where `binaries` parameter in `Cargo.toml` was ignored and all targets were bundled.
  - `#376`: Fixed reading macOS signing certificates from environment variables.
  - `#365`: Fixed NSIS template variable (`association.ext` → `association.extensions`) to match `FileAssociation` struct and actually emit Windows file associations.

---

## 4. Updater & Platform Prefix Gotcha (`cargo-packager` vs. Tauri)

From [Upload Assets Docs](https://docs.crabnebula.dev/cloud/cli/upload-assets/) and [Packager CI Docs](https://docs.crabnebula.dev/cloud/ci/packager-workflow/):

- Paired with **`cargo-packager-updater`**, releases attach detached `.sig` signature files alongside bundles.
- **Subtle Prefix Divergence**: Linux and Windows updater platform names match Tauri (`windows-x86_64`, `windows-aarch64`, `windows-i686`, `linux-x86_64`, etc.), but **macOS differs**: Tauri uses `darwin-`, whereas **`cargo-packager` uses `macos-`**. Automation sharing update manifests between Tauri and non-Tauri Rust apps must normalize that prefix explicitly.

---

## 5. Trade-Offs & Failure Modes: `cargo-packager` vs. `cargo-dist` vs. Nix

| Dimension                             | `cargo-packager` (`v0.11.8`)                                                                                       | `cargo-dist` (`0.29`–`0.34`)                               | Nix + Cloudflare R2                          |
| :------------------------------------ | :----------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :------------------------------------------- |
| **Primary Target**                    | GUI desktop apps (`.app`/`.dmg`, `.deb`, `.AppImage`, `.exe`/`.msi`)                                               | CLI tools & install scripts (curl/PowerShell/Homebrew/MSI) | Reproducible Linux/macOS dev & server fleets |
| **Framework Agnostic?**               | Yes (CLI + Rust library; works with `egui`, `dioxus`, `slint`, `wry`, `gpui`, `tauri`, Node)                       | Yes (Cargo workspace CI generator)                         | Yes (any language/toolchain)                 |
| **Built-In Auto-Updater**             | Yes (`cargo-packager-updater` + `.sig` verification)                                                               | No (delegates to package managers / `axoupdater`)          | Declarative rebuild/activation               |
| **Sidecar / File-Assoc / Deep Links** | First-class (`externalBinaries`, `fileAssociations`, `deepLinkProtocols`)                                          | Not primary scope                                          | Handled via desktop files / wrappers         |
| **Watchpoints**                       | `darwin-` vs `macos-` updater prefix; profile mismatch if `--release` omitted; external host tooling needed per OS | CI-coupled; less tailored to desktop GUI metadata          | Higher Windows/GUI-installer friction        |

---

## 6. Sibling Research Links

- **`cargo-dist` & Release Automation**: [`cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md`](./cargo-dist-029-to-034-2025-2026-astral-fork-merge-dist-linkage-abi-auditing-ci-release-pipelines-and-vs-nix-r2-for-developing-today-code-2026.md) | [`release-plz-2025-2026-automated-rust-workspace-release-prs-cargo-semver-checks-git-cliff-211-git-only-private-monorepo-mode-and-detached-head-ci-fixes-vs-cargo-dist-034-for-developing-today-code-2026.md`](./release-plz-2025-2026-automated-rust-workspace-release-prs-cargo-semver-checks-git-cliff-211-git-only-private-monorepo-mode-and-detached-head-ci-fixes-vs-cargo-dist-034-for-developing-today-code-2026.md)
- **Rust GUI Frameworks Using Desktop Bundlers**: [`tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md`](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md) | [`dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md`](./dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md) | [`gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md`](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)

---

## 7. Actionable Lessons for `id`, Launchpad, & `developing-today/code`

1. **Split Packaging Responsibility Cleanly**: Use **Nix + R2** for reproducible developer/Fleet binaries, **`cargo-dist`** for CLI tools, and **`cargo-packager` (`>= v0.11.8`)** (pinned via `--locked`) for GUI desktop installers requiring `.app`/`.dmg`, `libfuse`-free `.AppImage`, `.deb`, NSIS/WiX, file associations, or deep links.
2. **Use Standalone `Packager.toml` + Explicit `--profile`**: Keep packaging config outside `Cargo.toml` for clarity in multi-crate workspaces, pass `--release` (or custom `--profile`) explicitly to avoid packaging debug artifacts, and normalize `macos-` vs. `darwin-` in any shared updater manifest generator.
3. **Evaluate Library Mode for Launchpad**: Because `cargo-packager --no-default-features` compiles as a Rust library, Launchpad release tooling can invoke bundle generation programmatically with structured `tracing` logs rather than shelling out to ad-hoc CI scripts.

---

## 8. Primary Sources

- `crabnebula-dev/cargo-packager` Repository & Releases (`v0.11.7`, `v0.11.8`): <https://github.com/crabnebula-dev/cargo-packager> | <https://github.com/crabnebula-dev/cargo-packager/releases>
- CrabNebula Packager Docs & Config Reference: <https://docs.crabnebula.dev/packager/> | <https://docs.crabnebula.dev/packager/configuration/>
- CrabNebula Packager CI Workflow & Asset Upload Docs: <https://docs.crabnebula.dev/cloud/ci/packager-workflow/> | <https://docs.crabnebula.dev/cloud/cli/upload-assets/>

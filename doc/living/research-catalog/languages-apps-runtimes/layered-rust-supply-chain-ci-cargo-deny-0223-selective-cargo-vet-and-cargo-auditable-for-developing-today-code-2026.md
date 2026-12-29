# Layered Rust Supply-Chain CI (`cargo-deny 0.22.3`, Selective `cargo-vet` & `cargo-auditable`) for `developing-today/code`

- **Revision**: `r2` (promoted deep research synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Last Researched**: 2026-12-25
- **Next Refresh**: 2027-03-25
- **Tracking**: `Refs #20785`
- **Primary Citations**:
  - [`cargo-deny` Advisories Configuration Reference (`embarkstudios.github.io`)](https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html)
  - [`cargo-deny` Bans & Build-Script Configuration Reference (`embarkstudios.github.io`)](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html)
  - [`EmbarkStudios/cargo-deny` `CHANGELOG.md` (`0.21.0`–`0.22.3`)](https://github.com/EmbarkStudios/cargo-deny/blob/main/CHANGELOG.md)
  - [Mozilla `cargo-vet` — Performing Audits & Commands](https://mozilla.github.io/cargo-vet/performing-audits.html)
  - [Mozilla `cargo-vet` — Audit Entries & Policy Semantics](https://mozilla.github.io/cargo-vet/audit-entries.html)
  - [`rust-secure-code/cargo-auditable` Repository & Format Docs](https://github.com/rust-secure-code/cargo-auditable)
  - [Ubuntu Contributor Docs — `cargo-auditable` (`26.04` / `rustc 1.93+`)](https://ubuntu.com/project/docs/contributors/language-specific/rust/cargo-auditable/)

## 1. Executive Summary & Core Architectural Question

`developing-today/code` ships a multi-crate Rust workspace (`Cargo.toml` currently has no `.config/deny.toml`, `deny.toml`, or `supply-chain/config.toml` checked in at `5d1407ad`) powering `id`, `fleet`, `super`, and `launchpad` tooling across Linux, macOS, Windows, Android, and WebAssembly targets. Relying on any single supply-chain tool leaves a structural blind spot:

1. **Reactive advisory & policy linting (`cargo-deny 0.22.3`)** blocks known RustSec vulnerabilities, yanked crates, license violations, duplicate versions, and unexpected build-time executables, but explicitly cannot detect actively malicious pure-Rust code.
2. **Proactive human code auditing (`cargo-vet`)** closes the malicious-code gap through cryptographic/human certification (`safe-to-deploy`, `safe-to-run`) and shared audit feeds, but full-workspace adoption incurs heavy review overhead (sibling catalog audit notes an average 8,700 LOC/week burden and a 29-day median upstream feed lag).
3. **Post-build binary provenance (`cargo-auditable`)** embeds the exact resolved dependency graph into compiled ELF/PE/Mach-O/Wasm artifacts (`.dep-v0` section) so deployed binaries remain scannable after CI completes without external SBOM bookkeeping.

This article specifies a **3-layer defense-in-depth CI architecture** that enforces `cargo-deny 0.22.3+` as a mandatory hard gate, scopes `cargo-vet` selectively to high-risk security boundaries (crypto, auth, networking, parsers) with controlled exemption hygiene, and compiles release binaries with `cargo-auditable` for downstream `cargo audit bin`, Trivy, Grype, and Syft verification.

## 2. Layer-by-Layer Architecture, Mechanics & Evolution

### 2.1 Layer 1: Mandatory Hard Gate (`cargo-deny 0.21.0`–`0.22.3`)

Late-2026 `cargo-deny` releases (`0.21.0` through `0.22.3`) directly address CI policy rot—the tendency for temporary CVE ignores to live forever while new workspace crates silently inherit the vulnerable dependency ([`CHANGELOG.md`](https://github.com/EmbarkStudios/cargo-deny/blob/main/CHANGELOG.md), [Advisories Config](https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html)):

- **Expiring Waivers (`ignore-expiry` & `ignore.expiry`)**: Setting a global `ignore-expiry = "P30D"` (RFC 3339 duration relative to advisory publish date, or ISO-8601 `YYYY-MM-DD`) and per-entry `expiry` causes `cargo-deny` to emit `advisory-ignore-expired` once the deadline passes. Note that `cargo-deny` documents approximate calendar math for `Y` (365 days) and `M` (30.43 days) and recommends day/week durations (`P30D`, `P4W`) instead.
- **Blast-Radius Capping (`ignore.allow`)**: Each ignored advisory can specify `allow = ["specific-crate@1.2.3"]` (`PackageSpec` list) restricting which crates may directly depend on the vulnerable crate. Adding a new edge to that vulnerable crate fails CI immediately.
- **Patched & Withdrawn Detection (`patched`, `advisory-withdrawn`)**: Setting `patched = "deny"` fails CI as soon as a semver-compatible fix exists for an ignored advisory, preventing stale waivers after upstream releases. `unmaintained = "workspace"` and `unsound = "workspace"` default to direct workspace dependencies, cutting transitive noise while keeping direct debt visible.
- **Compile-Time Execution Hygiene (`[bans.build]`)**: Per the [Bans Config](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html), `executables = "deny"` inspects ELF, PE, and Mach-O headers directly from disk (independent of Unix execute bits), while `interpreted = "deny"` and `enable-builtin-globs = true` flag shebang and common scripting extensions inside build-script/proc-macro crates. `allow-build-scripts` enforces an explicit allowlist of crates permitted to run `build.rs`, and `[[bans.build.bypass]]` can pin a 64-hex SHA-256 checksum on `build-script` (with optional `required-features` guards) or individual files.
- **Critical Threat-Model Boundary**: The `cargo-deny` documentation explicitly warns that `[bans.build]` **does not** protect against actively malicious Rust code—for instance, a `build.rs` that exfiltrates SSH keys in vanilla Rust, ships compressed/obfuscated binaries, uses `include!()` to swap payload code without changing `build.rs`'s SHA-256, or hides payloads in a build-time dependency.

### 2.2 Layer 2: Selective Proactive Auditing (`cargo-vet`)

`cargo-vet` requires every third-party crate in `Cargo.lock` to satisfy a policy criterion (`safe-to-deploy` or `safe-to-run`) via either a full `version` audit, a `delta` audit (`version_a -> version_b`), an imported audit feed (e.g., Mozilla, Google, Bytecode Alliance), a trusted publisher entry, or an explicit `exemptions` entry ([Performing Audits](https://mozilla.github.io/cargo-vet/performing-audits.html), [Audit Entries](https://mozilla.github.io/cargo-vet/audit-entries.html)):

- **Incremental Backlog Burn-Down**: Initializing `cargo-vet` places existing dependencies into `exemptions` so CI passes immediately. Differential (`delta`) audits still work on top of exempted base versions, protecting against newly introduced supply-chain regressions without requiring a 100% cold-start audit.
- **Violation Overrides**: A `violation` entry in local or imported `audits.toml` uses Cargo `VersionReq` syntax and **rejects the crate even if it is listed in `exemptions`** ([Audit Entries](https://mozilla.github.io/cargo-vet/audit-entries.html)).
- **Operational Workflow Commands**:
  - `cargo vet suggest`: Ranks exempted crates by minimum review LOC and surfaces upstream registry imports that shrink or eliminate diffs.
  - `cargo vet inspect <crate> <ver>` / `cargo vet diff <crate> <v1> <v2>`: Opens exact crates.io tarball contents (not potentially divergent GitHub tags) on Sourcegraph or locally via `--mode=local`.
  - `cargo vet certify`: Records `who`, `criteria`, and `notes` directly into `supply-chain/audits.toml`.
  - `cargo vet prune` & `cargo vet regenerate exemptions`: Garbage-collects stale imports and minimizes exemptions to the smallest required set.

### 2.3 Layer 3: Embedded Binary Provenance (`cargo-auditable`)

`cargo-auditable` wraps `cargo` (`cargo auditable build --release`) to serialize the resolved dependency tree into a **sorted, timestamp-free JSON payload** (preserving reproducible builds), compress it with Zlib, and embed it into a dedicated **`.dep-v0`** linker section ([`cargo-auditable`](https://github.com/rust-secure-code/cargo-auditable)):

- **Platform & Target Support**: Officially supports Linux (ELF), Windows (PE), macOS (Mach-O), and **WebAssembly** (starting in `v0.6.3`). On embedded targets, the section stays in the ELF image without being flashed onto constrained ROM.
- **Cargo Nightly SBOM Precursor**: `CARGO_BUILD_SBOM=true cargo +nightly auditable build -Z sbom --release` leverages Cargo's native SBOM precursor for higher-fidelity dependency recording.
- **Downstream Scanner Ecosystem**: `cargo audit bin` (`v0.17.3+`), Trivy (`v0.31.0+`), Grype (`v0.83.0+`), OSV-Scanner (`v2.0.1+`), Syft (`v1.15.0+`), and Docker BuildKit SBOM attestations (`--attest type=sbom`) all parse `.dep-v0` directly. Ubuntu `26.04` (`rustc 1.93+`) also ships opt-in `UBUNTU_ENABLE_CARGO_AUDITABLE=1` support in `dh-cargo` ([Ubuntu Contributor Docs](https://ubuntu.com/project/docs/contributors/language-specific/rust/cargo-auditable/)).

## 3. Comparative Matrix: Responsibilities, Failure Modes & Trade-Offs

| Dimension             | Layer 1: `cargo-deny 0.22.3`                                                                         | Layer 2: Selective `cargo-vet`                                                                     | Layer 3: `cargo-auditable`                                                                             |
| :-------------------- | :--------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------- |
| **Primary Guarantee** | Blocks known CVEs, yanked/unmaintained crates, license & duplicate drift, unexpected build binaries  | Human/org-certified code review (`version`/`delta`) + hard `violation` blocks                      | Post-build binary SBOM embedded in `.dep-v0` (reproducible, Zlib JSON)                                 |
| **Execution Phase**   | PR CI (`Cargo.lock` + `.config/deny.toml`)                                                           | PR CI (scoped policy) + periodic `prune`/`suggest`                                                 | Release/container build (`cargo auditable build`) + runtime/registry scan                              |
| **Key Failure Mode**  | Blind to malicious pure-Rust `build.rs` or `include!()` swaps; offline DB staleness (`P90D` default) | 29-day median upstream feed lag stalls urgent CVE patches unless temporary exemptions are governed | Stripping custom sections or forgetting `cargo clean` when toggling `-Z sbom` drops/corrupts `.dep-v0` |
| **Maintenance Cost**  | Low (automated expiry + `patched = "deny"` prevents silent waiver rot)                               | Medium–High if unscoped; manageable when restricted to crypto/auth/network/parser tiers            | Near-zero once wired into release/Docker/Nix build wrappers                                            |

## 4. Failure Modes & Mitigations

1. **Urgent CVE Patch Blocked by `cargo-vet` Feed Lag**: When `cargo-deny` flags a new RustSec CVE with `patched = "deny"`, the upstream `cargo-vet` feeds (Mozilla/Google) may lag by weeks. **Mitigation**: Allow a time-bounded `cargo vet add-exemption` or local `delta` audit (`cargo vet diff --mode=local`) on the security patch PR, paired with a monthly `cargo vet prune` job that drops the exemption once upstream certifies the version.
2. **Silent Proc-Macro Bypass of `build-script` Checksums**: `[[bans.build.bypass]]` checksums apply only to `build.rs`, not procedural macros ([Bans Config](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html)). **Mitigation**: Require `cargo-vet` `safe-to-run` coverage on all proc-macro crates and keep `allow-build-scripts` explicitly enumerated.
3. **Stripped `.dep-v0` Sections in Release Pipelines**: Aggressive `strip` or `objcopy` post-processing steps can accidentally strip `.dep-v0` from Linux/macOS binaries or custom sections from Wasm modules. **Mitigation**: Add a post-build CI smoke test (`cargo audit bin <artifact>` or `rust-audit-info <artifact>`) that fails if zero embedded dependencies are found.
4. **Workspace Dependency Drift**: Multiple workspace members specifying divergent versions or omitting `workspace = true` inflate both `cargo-deny` duplicate counts and `cargo-vet` audit surfaces. **Mitigation**: Enable `[bans.workspace-dependencies] duplicates = "deny"` and `unused = "deny"` in `.config/deny.toml`.

## 5. Cross-Platform, WebAssembly & Android Implications

- **WebAssembly (`id` / Roc browser & edge targets)**: `cargo-auditable` (`v0.6.3+`) embeds `.dep-v0` as a Wasm custom section. When running `wasm-opt` (Binaryen) in release pipelines for `id` or Launchpad web bundles, verify that custom-section stripping does not erase `.dep-v0`—or run `cargo audit bin` on the pre-stripped artifact and archive its Syft/CycloneDX JSON alongside the deployed `.wasm`.
- **Android (`id` / Fleet mobile FFI via `cargo-ndk` / `uniffi`)**: Shared libraries (`.so`) built for `aarch64-linux-android` carry ELF `.dep-v0` sections when compiled via `cargo auditable`, enabling automated APK/AAB dependency scanning via Grype/Trivy prior to Play Store upload. `cargo-deny`'s `[bans.build]` `executables = "deny"` also helps catch prebuilt host/target binaries accidentally vendored inside Android NDK wrapper crates.
- **Static Linux (`*-musl`) & macOS `universal2`**: Pair `cargo-auditable` with `cargo-zigbuild` and `readelf -S` / `cargo audit bin` verification so single-binary `fleet` and `id` releases remain both statically linked and post-build auditable (see [Rust `musl` Static Linking & `cargo-auditable`](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)).

## 6. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs & Repo Inspection)**:
  - At `base_sha` `5d1407ad2c825e4bc01b1dbf55d9d3981f839c0b`, `developing-today/code` contains root `Cargo.toml` but no `.config/deny.toml`, `deny.toml`, or `supply-chain/config.toml`.
  - `cargo-deny` documents `advisories.ignore-expiry`, `advisories.ignore.expiry`, `advisories.ignore.allow`, `advisories.patched`, `advisories.unmaintained = "workspace"`, `advisories.unsound = "workspace"`, `[bans.workspace-dependencies]`, and `[bans.build]` ELF/PE/Mach-O header scanning ([Advisories Config](https://embarkstudios.github.io/cargo-deny/checks/advisories/cfg.html), [Bans Config](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html)).
  - `cargo-vet` documents `version`, `delta`, `violation` (overriding `exemptions`), `suggest`, `inspect`/`diff --mode=local`, `certify`, `prune`, and `regenerate exemptions` ([Performing Audits](https://mozilla.github.io/cargo-vet/performing-audits.html), [Audit Entries](https://mozilla.github.io/cargo-vet/audit-entries.html)).
  - `cargo-auditable` embeds deterministic sorted, timestamp-free, Zlib-compressed JSON in `.dep-v0`, supports Linux/Windows/macOS/Wasm (`v0.6.3+`), and is parsed by `cargo audit bin`, Trivy, Grype, OSV-Scanner, and Syft ([`cargo-auditable`](https://github.com/rust-secure-code/cargo-auditable)).
- **Vendor / Maintainer Claims**:
  - `cargo-auditable` maintainers state that `.dep-v0` does not disrupt reproducible builds and can be parsed in ~5 lines of Python; Ubuntu `26.04` documents `dh-cargo` `cargo-auditable` support as experimental opt-in ([Ubuntu Contributor Docs](https://ubuntu.com/project/docs/contributors/language-specific/rust/cargo-auditable/)).
  - Empirical `cargo-vet` ecosystem metrics cited in the sibling deep dive (8,700 LOC/week burden, 29-day median lag, 408 repos) originate from external 2026 community analysis and should be re-measured against `developing-today/code`'s actual `Cargo.lock` once initialized.
- **Speculation / Open Engineering Hypotheses**:
  - Scoping `cargo-vet` strictly to `id` crypto/auth/sync crates and `fleet` control-plane crates is projected to cut manual audit LOC by an order of magnitude compared to whole-workspace enforcement, but exact diff volume for `developing-today/code` will only be known after running `cargo vet init` + `cargo vet suggest`.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Identity, Sync & Auth Crates)**: Highest priority for **Layer 2 (`cargo-vet`)**—enforce `safe-to-deploy` on cryptographic, WebAuthn/passkey, federation, and serialization crates, and embed `.dep-v0` in both server binaries and Wasm/Android FFI libraries.
- **Roc (Compiler, Platform Hosts & ROC Arcade Tooling)**: Any Rust-based Roc host shims, native runners, or build utilities should pass **Layer 1 (`cargo-deny`)** license + `allow-build-scripts` checks so third-party game/host dependencies cannot silently introduce incompatible copyleft licenses or opaque build scripts.
- **Launchpad (App Distribution & Release Pipelines)**: Integrate **Layer 3 (`cargo-auditable`)** + `cargo audit bin` / Syft attestation generation into Launchpad build recipes so every distributed binary and container image carries verifiable dependency provenance.
- **Super (Core Services & Infrastructure Daemons)**: Enforce `[bans.workspace-dependencies]` deduplication and `advisories.patched = "deny"` in `.config/deny.toml` to keep long-lived service deployments free of stale CVE waivers.
- **Fleet (Orchestration, Cluster Agents & CI Runners)**: Run `cargo deny check` as a fast PR merge gate on Fleet CI runners, schedule weekly `cargo vet prune` + `cargo audit bin` scans against deployed Fleet node binaries, and store `.config/deny.toml` at the repo root so all workspace crates inherit uniform rules.

## 8. Related Research

- Primary deep dive: [`cargo-deny` (`0.21.0`–`0.22.3`) & `cargo-vet` (2025–2026)](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
- Binary provenance & static linking companion: [Rust `musl` Static Linking & `cargo-auditable`](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
- SemVer & API hygiene companion: [`cargo-semver-checks` (`v0.52`)](./cargo-semver-checks-v052-2025-2026-trustfall-rustdoc-json-type-lints-and-cargo-merge-2026.md)

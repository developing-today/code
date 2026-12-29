# Wild Linker (0.7–0.10) & rustc_codegen_cranelift vs. lld/mold for Fast Rust Dev Cycles (2026 Refresh)

- **Slug**: `wild-linker-and-rustc-codegen-cranelift-vs-lld-mold-rust-dev-cycles-2026`
- **Category**: Rust Toolchains, Linkers & Performance Engineering
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Wild 0.10 & cg_clif Local Dev Profile for developing-today/code Starter](./wild-010-and-cg-clif-local-dev-profile-for-developing-today-code-starter.md)
  - [Rust 1.90–1.92 Default rust-lld Linker on x86_64 Linux](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)
  - [cargo-pgo & LLVM BOLT for Rust (2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
  - [Dioxus 0.7–0.8-alpha Subsecond Rust Hot-Patching](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Rust local edit-compile-test latency splits into two bottlenecks: **LLVM codegen** and **final ELF linking**. By **late 2026**, the fast-dev stack has matured cleanly across three layers: Rust `1.90+` made parallel `rust-lld` the default on `x86_64-unknown-linux-gnu` (cutting incremental link times ~7× and end-to-end incremental rebuilds ~40% on ripgrep-class binaries) ([Reddit Rust 1.90 LLD](https://www.reddit.com/r/rust/comments/1n5yty9/faster_linking_times_with_1900_stable_on_linux/)), the pure-Rust Linux linker **Wild** (`wild-linker/wild`, formerly `davidlattimore/wild`) progressed through **`0.7.0`** (Nov 2025), **`0.8.0`** (Jan 16, 2026), **`0.9.0`** (May 24, 2026), and **`0.10.0`** (Aug 4, 2026) ([Wild 0.8.0 Announcement](https://www.reddit.com/r/rust/comments/1qe85w1/wild_linker_version_080/), [reld #91 Wild release history](https://github.com/forge-ci/reld/issues/91)), and **`rustc_codegen_cranelift` (`cg_clif`)** entered a **2026 Rust Project Goal** targeting a **2× internal speedup** for local dev builds alongside migrating to Josh subtree sync ([Rust 2026 Goal: cg_clif](https://goals.rust-lang.org/2026/improve-cg_clif-performance.html), [Kobzol STF Report Sep 2026](https://kobzol.github.io/rust/2026/09/30/stf-august-september-2026.html)).

## 2. Linker & Codegen Architecture Comparison

| Tool                          | Language / Scope        | Primary Bottleneck Addressed                         | 2026 Maturity & Production Notes                                                                                                                    |
| ----------------------------- | ----------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rust-lld`**                | C++ (LLVM)              | Default parallel Linux x86_64 linking (Rust `1.90+`) | Production default; handles LTO, compressed debug, and cross-targets reliably                                                                       |
| **`mold`**                    | C++ (Linux/ELF)         | Maximum batch link throughput                        | Production-mature; emits PLT/GOT symbols by default (slightly larger unstripped output)                                                             |
| **`wild` (`0.10.0`)**         | Pure Rust (Linux/ELF)   | Low-latency iterative linking + low memory           | Self-links its own releases; fixed Dioxus subsecond hot-patching (`0.7.0`); incremental linking still roadmap; **avoid BTRFS** for `target/`        |
| **`rustc_codegen_cranelift`** | Pure Rust (MIR -> CLIF) | Bypasses LLVM for fast debug/test codegen            | Nightly rustup component (`rustc-codegen-cranelift-preview`); 2026 goal targets 2× faster `cg_clif` compile speed; not for optimized release builds |

## 3. Operational Gotchas & Failure Modes

- **BTRFS Scaling Cliff in Wild**: Maintainer David Lattimore explicitly flagged that Wild's multi-threaded write phase performs **terribly on BTRFS**—actually slowing down as more threads are added—recommending against placing linker outputs (`target/`) on BTRFS ([Wild 0.8.0 Thread](https://www.reddit.com/r/rust/comments/1qe85w1/wild_linker_version_080/)).
- **Linker-Plugin LTO Negates Fast Linkers**: Even as Wild adds linker-plugin LTO compatibility, invoking an LLVM linker plugin is inherently slow; fast linkers (`wild`/`mold`) shine on dev/test profiles without thin/fat LTO, while release CI should keep `lld` + LTO + PGO/BOLT (note: Ruff enabled PGO for Linux x86-64 releases in August 2026 after upstream Rust LTO+PGO fixes landed in March 2025) ([Ruff #7055](https://github.com/astral-sh/ruff/issues/7055)).
- **Binary Size & Runtime Parity**: Stripped binary sizes across linkers are nearly identical (`478` GNU ld, `479` wild, `495` mold, `497` LLD in Lattimore's comparison), with no measurable runtime penalty when self-linking Wild ([Wild 0.8.0 Thread](https://www.reddit.com/r/rust/comments/1qe85w1/wild_linker_version_080/)).
- **No Built-In glibc Version Pinning**: Unlike `cargo-zigbuild` (which bundles universal C headers for older glibc targets), linkers alone cannot pin C header ABIs; keep `cargo-zigbuild` or Nix hermetic sysroots for portable Linux releases ([Wild 0.7.0 Thread](https://www.reddit.com/r/rust/comments/1onwyzb/release_070_davidlattimorewild/)).

## 4. Cross-Platform, Wasm & Android Implications

- **Linux-First Dev Speed**: `wild` targets Linux ELF (matching Nix/Linux devboxes and CI runners), while macOS/Windows/Android NDK and Wasm32 continue relying on `lld` / `wasm-ld`.
- **Cranelift Scope**: `cg_clif` accelerates local Linux/macOS/Windows debug/test loops on `x86_64` and `aarch64` without touching release LLVM/Wasm/Android ABI pipelines.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super` & Nix)

- **Two-Tier Cargo Profile Strategy**:
  1. **Local Dev / `cargo nextest` Profile**: Pair `wild` (`0.10.0+` on ext4/tmpfs/XFS—never BTRFS) + optional nightly `cg_clif` for rapid edit-test cycles in large workspaces (`id`, `fleet`, `super`).
  2. **Release / Nix Profile**: Keep `rust-lld` + ThinLTO + selective PGO/BOLT (and `cargo-zigbuild`/Nix sysroots for glibc portability) so release artifacts stay maximally optimized and reproducible.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Wild repository move (`wild-linker/wild`), release dates (`0.7.0` Nov 2025, `0.8.0` Jan 16 2026, `0.9.0` May 24 2026, `0.10.0` Aug 4 2026), BTRFS multi-thread write caveat, stripped binary size comparison, Dioxus subsecond fix, `cg_clif` 2026 2× speedup project goal + Josh migration, and Ruff Aug 2026 Linux x86-64 PGO rollout are verified directly from primary maintainer posts, GitHub issues, and `goals.rust-lang.org`.

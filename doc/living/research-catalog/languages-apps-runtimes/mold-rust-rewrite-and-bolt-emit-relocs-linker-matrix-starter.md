# `mold` Rust Rewrite & BOLT `--emit-relocs` Linker Matrix for `Fleet`

- **Slug**: `mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter`
- **Category**: Linker Selection & Release Pipelines
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [mold 2.42.1 C++→Rust Rewrite & --emit-relocs Fix vs. wild & rust-lld (2026)](./mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026.md)
  - [wild Linker & libwild (2025–2026) vs. mold & lld](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [wild Linker CI & Dev-Linking Evaluation vs. rust-lld & mold Starter](./starter-wild-linker-ci-and-dev-linking-eval-vs-rust-lld-and-mold-for-developing-today-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Extending [mold 2.42.1 C++→Rust Rewrite & `--emit-relocs` Fix vs. `wild` & `rust-lld` (2026)](./mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026.md), this guide formalizes a **two-tier Linux ELF linker policy** for `developing-today/code`, `Launchpad` CI, and `Fleet` release builds:

1. **Release, ThinLTO & LLVM BOLT Tier**: Pin **`rust-lld`** for deterministic `-Wl,--emit-relocs`, ThinLTO/FatLTO, and post-link BOLT optimization pipelines—insulating reproducible Nix/CI binaries from transition churn during `mold`'s C++→Rust rewrite (`2.42.1` → Rust) and `wild`'s ongoing feature/linker-script maturation ([mold Releases](https://github.com/rui314/mold/releases), [mold Docs](https://github.com/rui314/mold/blob/main/docs/mold.md)).
2. **Local Developer Iteration Tier**: Adopt **`wild` (`0.10.0+`)** or pinned **`mold >= 2.42.1`** as opt-in local edit-compile-link accelerators for fast Cargo debug/test rebuilds ([Wild 0.10.0 Release Discussion](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/), [Phoronix — Wild Linker](https://www.phoronix.com/news/Wild-Linker)).

## 2. Architecture, Evolution & `--emit-relocs` Mechanics

### 2.1 Why `--emit-relocs` Matters for LLVM BOLT

Post-link binary optimizers such as **LLVM BOLT** rewrite basic-block layout inside an already-linked ELF binary using hardware branch profiles. To relocate jump targets and symbol references safely, BOLT requires the linker to preserve relocation sections in the final executable via **`--emit-relocs`** ([mold(1) Manual](https://man.archlinux.org/man/mold.1.en)). Any linker bug that emits relocations pointing to incorrect symbols—such as the August 2026 `mold --emit-relocs` bug fixed before `2.42.1`—causes silent corruption or crashes during BOLT rewriting ([LoongArch Upstream News Aug 2026](https://loongfans.cn/en/news/upstream/2026.08.07-2026.08.21)).

### 2.2 Divergent Architectural Bets (`mold` vs. `wild` vs. `rust-lld`)

| Linker                       | Implementation & 2026 State                                                                                                                  | Incremental Linking Strategy                                                                                                                                                                                                                                                                   | Determinism & Release/BOLT Posture                                                                                                                                                         |
| :--------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rust-lld`**               | C++ (LLVM; bundled with Rust on x86-64 Linux)                                                                                                | Full link only (fast parallel passes, no incremental output patching)                                                                                                                                                                                                                          | **Gold standard** for reproducible Nix builds, ThinLTO, and `-Wl,--emit-relocs` + LLVM BOLT                                                                                                |
| **`mold` (`2.42.1` → Rust)** | C++ (`2.42.1` likely final C++ tag) transitioning to a **Rust rewrite** ([mold Docs](https://github.com/rui314/mold/blob/main/docs/mold.md)) | Author explicitly does **not** intend to add incremental linking; maximizes cold parallel throughput ([Phoronix](https://www.phoronix.com/news/Wild-Linker))                                                                                                                                   | Fast cold links; fixed `--emit-relocs` wrong-symbol bug in Aug 2026, but Rust rewrite introduces early-transition risk for pinned release CI                                               |
| **`wild` (`0.10.0+`)**       | Pure Rust (`davidlattimore/wild`)                                                                                                            | Prioritized full-link speed first; planned incremental mode likely an **in-memory daemon** rewriting output segments, which requires occasional full-link fallback to guarantee deterministic output ([Wild 0.10.0](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/)) | Best local Rust dev turnaround (community reports up to 2× faster than `mold` on some workloads and faster than `wasm-ld` in Wasm tests); still maturing for exotic release linker scripts |

## 3. Two-Tier Linker Policy Matrix for `developing-today/code`

| Build Profile / Target                      | Recommended Linker                   | Key Flags / Notes                                                                       | Rationale                                                                       |
| :------------------------------------------ | :----------------------------------- | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------ |
| **Linux x86-64 / ARM64 Release + Nix**      | `rust-lld`                           | Default bundled `rust-lld` + `lto = "thin"`                                             | Zero external linker drift; reproducible hashes for Cloudflare Nix binary cache |
| **PGO + LLVM BOLT Release (`id`, `fleet`)** | `rust-lld`                           | `-Clink-arg=-Wl,--emit-relocs`                                                          | Avoids third-party relocation-section bugs during BOLT rewriting                |
| **Local Dev & `cargo test` Iteration**      | `wild 0.10+` _(or `mold >= 2.42.1`)_ | `.cargo/config.toml` dev-only override (never committed as mandatory CI release linker) | Minimizes edit-compile-link stall on large workspace test binaries              |
| **Wasm32 (`ROC Arcade`, `Super` web)**      | `rust-lld` (`wasm-ld`)               | Track `wild` Wasm linker maturity separately                                            | Keep production Wasm bundles deterministic while benchmarking `wild` locally    |
| **Android (`aarch64-linux-android`)**       | NDK `lld`                            | Mandatory 16 KB page-size alignment (`-z max-page-size=16384`)                          | Android NDK toolchain compatibility and Play Store 16 KB compliance             |

## 4. Trade-Offs, Failure Modes & Benchmark Protocol

- **Incremental Determinism vs. Speed**: As `wild` author David Lattimore highlighted in the `0.10.0` release thread, incremental linking trades off bit-for-bit determinism unless the linker periodically falls back to a full link ([Wild 0.10.0](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/)). Never enable future incremental linking modes in CI release pipelines that feed content-addressed caches (`id` / Nix).
- **Rolling Tag Breakage During `mold`'s Rust Rewrite**: Pinning `mold` by major/minor version (or Nix derivation hash) prevents silent regressions when upstream switches from the C++ `2.42.x` codebase to the new Rust implementation.
- **Workspace Benchmark Protocol**: Measure cold and 1-line-edit debug/test link times across `pkgs/id` and `ROC Arcade` host binaries comparing `rust-lld`, `mold 2.42.1`, and `wild 0.10.0+` (`cargo test --no-run --timings`), verifying identical test pass rates and binary symbol resolution before recommending a workspace default for local dev.

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - `mold` is transitioning from C++ (`2.42.1` likely last C++ release) to a Rust rewrite (`mold : A Modern Linker in Rust`) and supports `--emit-relocs` to retain relocation sections ([mold Releases](https://github.com/rui314/mold/releases), [mold Docs](https://github.com/rui314/mold/blob/main/docs/mold.md), [mold(1)](https://man.archlinux.org/man/mold.1.en)).
  - An August 2026 `mold --emit-relocs` wrong-symbol bug was fixed upstream ([LoongArch Upstream News](https://loongfans.cn/en/news/upstream/2026.08.07-2026.08.21)).
  - `wild 0.10.0` (Aug 2026) prioritizes non-incremental linking first, with author `dlattimore` noting future incremental linking would likely use an in-memory model with periodic full-link fallbacks to preserve deterministic outputs ([Wild 0.10.0 Thread](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/), [Phoronix](https://www.phoronix.com/news/Wild-Linker)).
- **Vendor / Community Claims**:
  - Community commenters report `wild` linking up to 2× faster than `mold` on select workloads and several times faster than `wasm-ld` in early reference benchmarks ([Wild 0.10.0 Thread](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/)).
- **Speculation / Open Benchmarks**:
  - Actual wall-clock savings of `wild 0.10.0+` vs. `mold 2.42.1` vs. `rust-lld` on `developing-today/code`'s specific Cargo workspace (`pkgs/id`, `fleet`, `ROC Arcade`) have not yet been measured in-repo.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` & Nix Binary Cache**: Keeping **`rust-lld`** as the sole release/BOLT linker preserves bit-for-bit reproducible ELF derivations and safe BOLT profile optimization for hot `id` and `fleet` daemons.
- **`Launchpad` CI & Developer Ergonomics**: Allowing `wild` / `mold 2.42.1` on developer workstations cuts inner-loop Rust test link latency without risking CI cache invalidation.
- **Roc & `Super`**: Roc's Rust compiler and `Super` native binaries share the same two-tier split (`rust-lld` for releases/Wasm/Android; `wild`/`mold` for fast local Linux rebuilds).

## 7. Primary Citations & Links

- [GitHub — `rui314/mold` Releases](https://github.com/rui314/mold/releases)
- [GitHub — `rui314/mold` `docs/mold.md` ("A Modern Linker in Rust")](https://github.com/rui314/mold/blob/main/docs/mold.md)
- [Arch Linux Manual — `mold(1)` (`--emit-relocs`)](https://man.archlinux.org/man/mold.1.en)
- [LoongArch Upstream News (Aug 2026) — `mold --emit-relocs` Fix](https://loongfans.cn/en/news/upstream/2026.08.07-2026.08.21)
- [Reddit `r/rust` — Wild Linker `0.10.0` Release & Incremental Determinism Notes (Aug 4, 2026)](https://www.reddit.com/r/rust/comments/1vez06e/wild_linker_version_0100/)
- [Phoronix — Wild: A Very Fast Linker Written in Rust](https://www.phoronix.com/news/Wild-Linker)

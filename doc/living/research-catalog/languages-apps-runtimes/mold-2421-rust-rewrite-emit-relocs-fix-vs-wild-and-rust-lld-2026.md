# mold 2.42.1 C++→Rust Rewrite & --emit-relocs Fix vs. wild & rust-lld (2026)

- **Slug**: `mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026`
- **Category**: Linkers, ELF Tooling & Build Performance
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [mold Rust Rewrite & BOLT --emit-relocs Linker Matrix for Fleet Starter](./mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter.md)
  - [wild Linker & libwild (2025–2026) vs. mold & lld](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [wild Linker CI & Dev-Linking Evaluation vs. rust-lld & mold Starter](./starter-wild-linker-ci-and-dev-linking-eval-vs-rust-lld-and-mold-for-developing-today-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

A major inflection point hit the Linux ELF linker landscape in **2026**: Rui Ueyama announced that **`mold`** is being **rewritten from C++ to Rust**, noting that **`mold 2.42.1`** is likely the **final C++ release** ([mold Releases](https://github.com/rui314/mold/releases)). Alongside that architectural pivot—which puts both `mold` and **`wild`** on Rust codebases alongside LLVM's **`rust-lld`**—upstream contributors also fixed a critical **August 2026 `mold --emit-relocs` bug** where emitted binaries could point to wrong symbols, a failure mode that directly impacts post-link binary optimizers like **LLVM BOLT** ([LoongArch Upstream News Aug 2026](https://loongfans.cn/en/news/upstream/2026.08.07-2026.08.21)).

## 2. 2026 Linux ELF Linker Comparison

| Linker                                         | Implementation & Status                                                                                                      | Strengths                                                                       | Release / BOLT Caveats                                                                                                                                                                                          |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`mold` (`2.42.1` → Rust rewrite)**           | Transitioning from C++ (`2.42.1` likely last C++ release) to Rust ([mold Releases](https://github.com/rui314/mold/releases)) | Fastest cold full-link throughput across huge C++/Rust binaries                 | Older builds had an `--emit-relocs` wrong-symbol bug fixed in Aug 2026 ([LoongArch News](https://loongfans.cn/en/news/upstream/2026.08.07-2026.08.21)); expect early transition churn as the Rust rewrite lands |
| **`wild` (`0.7`–`0.10`)**                      | Pure Rust, built for incremental edit-compile-link loops                                                                     | Fastest iterative Rust dev links; Cargo/Nix friendly                            | Still maturing for exotic linker scripts / release LTO edge cases                                                                                                                                               |
| **`rust-lld` (LLVM `lld`)**                    | C++ (bundled with Rust toolchain on x86-64 Linux)                                                                            | Zero extra install; gold-standard `--emit-relocs`, ThinLTO & BOLT compatibility | Slower cold links than `mold`, slower incremental links than `wild`                                                                                                                                             |
| **Zig Self-Hosted ELF Linker (`0.16`–`0.17`)** | Pure Zig; decoupled per-job codegen + linker thread ([Zig 2026 Devlog](https://ziglang.org/devlog/2026/))                    | Sub-50 ms incremental Zig debug links with zero external linker                 | Zig-specific workflow; not a general drop-in `ld` for Rust/C++                                                                                                                                                  |

## 3. Trade-Offs & Failure Modes

- **Dev vs. Release Linker Split**: Using `wild` or `mold` for local debug iteration while pinning **`rust-lld`** for release + PGO + LLVM BOLT (`-Wl,--emit-relocs`) pipelines avoids linker-specific relocation bugs without sacrificing developer velocity.
- **Monitoring the `mold` Rust Rewrite**: Moving `mold` to Rust improves memory safety and contributor ergonomics, but CI pipelines pinned to `mold` should track the `2.42.1` → Rust-rewrite boundary deliberately rather than floating on rolling tags.

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Nix)

- **Two-Tier Linker Policy**: Keep **`rust-lld`** as the deterministic release/BOLT linker across Nix and CI builds, and treat `wild` (or pinned `mold >= 2.42.1` with the Aug 2026 `--emit-relocs` fix) strictly as opt-in local dev accelerators.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `mold` C++-to-Rust rewrite announcement with `2.42.1` noted as likely the last C++ release is verified from `github.com/rui314/mold/releases`. The August 2026 `mold --emit-relocs` wrong-symbol fix by Rong "Mantle" Bao (`CSharperMantle`) is verified from `loongfans.cn` upstream release notes. Zig `0.16`–`0.17` linker-thread decoupling is verified from `ziglang.org/devlog/2026/`.

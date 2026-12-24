---
slug: mold-3-rust-rewrite-vs-wild-vs-rust-lld-190-linking-2026
title: "Linux Linking in Late 2026: Rust 1.90 rust-lld Default, mold 3.0 Rust Rewrite (arXiv:2608.23228) & Wild 0.10"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - nix-rust-linker-audit-rust-lld-mold-wild.md
  - rust-performance-engineering-linker-pgo-readelf-btrfs-2026.md
---

# Linux Linking in Late 2026: `Rust 1.90` `rust-lld` Default, `mold 3.0` Rust Rewrite (`arXiv:2608.23228`) & `Wild 0.10`

## Summary

Rust linking on Linux crossed an inflection point in 2025–2026: **`Rust 1.90.0`** made **`rust-lld`** the default linker on `x86_64-unknown-linux-gnu` (cutting `cargo` release link time from **1,362 ms** with GNU `ld` down to **121 ms**), Rui Ueyama published the **`mold` massively parallel linker paper (`arXiv:2608.23228`, Aug 2026)** and announced rewriting **`mold 3.0` in Rust** (Sep 2026), and **`Wild 0.10.0`** emerged as a fierce Rust-written rival for iterative builds.

## Architecture & Evolution

- **`Rust 1.90.0` `rust-lld` Default**:
  - Eliminated the biggest historical Linux Rust link bottleneck automatically: on typical 2.2–2.6 s release rebuilds (`ripgrep`, `cargo`), `rust-lld` drops link share to **2–5%**, while `mold` and `Wild` push it near **~1%**.
- **`mold` (`arXiv:2608.23228`, Aug 24, 2026) & `mold 3.0` Rust Rewrite (Sep 2026)**:
  - Unlike `lld` (which runs single-threaded through large portions of its runtime), `mold` parallelizes every pass—achieving **4.9x faster median links than `lld`** and **1.9x faster than `wild`** across nine large programs on a 64-core AMD Threadripper 7980X and Apple M1 Ultra (**2.4–16.1x** vs. `lld`, up to **112x** vs. GNU `ld`).
  - Supports x86-64, ARM 32/64, RISC-V 32/64, PowerPC, s390x, LoongArch, SPARC64, m68k, and SH-4; `mold 3.0` is being rewritten in Rust.
- **`Wild 0.10.0` vs. `mold 2.42.1` on Medium Rust Crates**:
  - In controlled September 2026 benchmarks linking `ripgrep` (30 MB) and `cargo` (39 MB), `Wild 0.10.0` beat `mold 2.42.1` across all 20 repetitions by **1.9 ms** and **~8 ms** (<0.3% of rebuild time), though an October 27, 2026 follow-up showed filesystem choice (**`btrfs`**) reversed the winner.

## Design Trade-Offs & Failure Modes

- **Silent `-C linker=clang` -> `GNU ld` Regression Trap (`efraingaray.com`, Sep 18, 2026)**:
  - `rustc` only injects `-fuse-ld=lld` when using the default `cc` driver. Setting `-C linker=clang` **without** `--ld-path` silently falls back to `/usr/bin/ld` (GNU `ld`)! Always verify the linked binary's `.comment` section with `readelf`.
- **GCC `-fuse-ld` Path Quirk**: GNU `gcc` rejects absolute paths in `-fuse-ld`, whereas `clang` accepts `--ld-path` / `-fuse-ld=<abs-path>`.

## Cross-Platform, Wasm & Android Implications

- Applies to Linux/FreeBSD ELF targets (including NixOS build fleets and CI runners); `mold` and `Wild` leave identification strings in the output binary for deterministic CI verification.

## Concrete Relevance to `developing-today/code`

- **Cargo & Nix Build Speed (`id`, `fleet`, `super`)**: Audit workspace `.cargo/config.toml` and Nix stdenv wrappers via **[our Nix/Cargo linker audit](nix-rust-linker-audit-rust-lld-mold-wild.md)** so no `-C linker=clang` flag silently falls back to GNU `ld`, and evaluate `mold`/`Wild` on high-core Threadripper homelab builders.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Rust 1.90.0` `rust-lld` default on `x86_64-unknown-linux-gnu` (`1,362 ms` GNU `ld` -> `121 ms` `rust-lld` on `cargo`), `-C linker=clang` silent GNU `ld` fallback without `--ld-path`, `Wild 0.10.0` vs. `mold 2.42.1` (`1.9 ms`/`8 ms` delta + Oct 27 `btrfs` reversal), `arXiv:2608.23228` (`2.4–16.1x` vs. `lld`, up to `112x` vs. GNU `ld`, `4.9x` median vs. `lld` & `1.9x` vs. `wild` on Threadripper 7980X / M1 Ultra), and Rui Ueyama's `mold 3.0` Rust rewrite announcement (Sep 2026) are verified from `arxiv.org/html/2608.23228v1`, `github.com/rui314/mold`, `phoronix.com`, and `efraingaray.com`.

## Primary Citations

- [arXiv `2608.23228` — `mold`: A Massively Parallel Linker (Aug 24, 2026)](https://arxiv.org/html/2608.23228v1)
- [GitHub — `rui314/mold` (Rust Rewrite & Threadripper 7980X / M1 Ultra Benchmarks)](https://github.com/rui314/mold)
- [Phoronix — `Mold 3.0` High-Speed Linker Being Rewritten in Rust (Sep 11, 2026)](https://www.phoronix.com/news/Mold-Linker-In-Rust-Coming)
- [Efrain Garay — `Wild 0.10` vs. `mold 2.42` vs. `rust-lld` & the `-C linker=clang` Fallback Trap (Sep 18, 2026)](https://efraingaray.com/en/blog/wild-vs-mold-rust/)

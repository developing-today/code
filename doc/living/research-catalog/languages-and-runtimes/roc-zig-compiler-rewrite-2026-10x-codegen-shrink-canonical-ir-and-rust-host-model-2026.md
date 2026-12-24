---
slug: roc-zig-compiler-rewrite-2026-10x-codegen-shrink-canonical-ir-and-rust-host-model-2026
title: "Roc Zig Compiler Rewrite (Feb 2025 – Jul 2026): 18k Rust → 1.7k Zig Codegen Shrink, Canonical IR, |a, b| Lambdas & Rust Host Split"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - roc-zig-compiler-and-rust-host-abi-matrix-for-roc-arcade.md
  - zig-015-to-016-2026-self-hosted-x86-64-backend-std-io-evented-type-resolution-and-zig-pkg-2026.md
---

# `Roc` Zig Compiler Rewrite (Feb 2025 – Jul 2026): `18k` Rust -> `1.7k` Zig Codegen Shrink, Canonical IR, `|a, b|` Lambdas & Rust Host Split

## Summary

After Richard Feldman announced the full **Rust-to-Zig rewrite of the `Roc` compiler** in **February 2025** (citing Rust's multi-second edit-test compile loops), mid-2026 progress reports show the LLVM codegen shrunk roughly **10x** (from `~18,000` lines of Rust to `~1,700` lines of Zig leveraging `comptime`) while shifting from Mono IR to pre-monomorphization **Canonical IR** and adopting Rust-style `|arg1, arg2| body` lambda syntax. Crucially, **Roc hosts remain Rust-friendly** (`basic-cli v0.20.0`, `basic-webserver v0.13.1` on `hyper` + `tokio`), preserving the clean **"Zig compiler + Rust host + pure Roc application"** architecture.

## Architecture & Evolution

- **Why Zig for the Compiler**:
  - Feldman cited fast compile-test turnaround and Zig `comptime` for codegen and builtin layout generation.
  - Moving to **Canonical IR** (pre-monomorphization) simplified the pipeline, though as of July 2026 the Zig rewrite remained pre-`0.1` with builtins (`#9596`), `match` expressions, lambdas, complex unions, refcounting, and debug info still being completed.
- **Syntax & Platform/Host Model**:
  - Lambda syntax moved from Elm/Haskell `\arg1, arg2 -> body` to `|arg1, arg2| body`.
  - Official reference platforms (`basic-cli v0.20.0`, `basic-webserver v0.13.1`) demonstrate that platform hosts can stay in **Rust** (or Zig/C) communicating across Roc's platform ABI without coupling host language choice to the compiler's implementation language.

## Design Trade-Offs & Failure Modes

- **Pre-`0.1` Rewrite Churn**: Until the Zig compiler reaches feature parity with the legacy Rust compiler (especially refcounting, complex unions, and debug info), pin exact Roc alpha/nightly toolchains in Nix flakes for `ROC Arcade` (`#28437`) and `developing-today/code`.
- **ABI Surface Discipline**: Keep the Roc <-> Rust host boundary narrow and value-oriented (byte slices, flat structs, command enums) so compiler-side refcounting/layout adjustments don't ripple across host code.

## Cross-Platform, Wasm & Android Implications

- Separating pure Roc logic from Rust/Wasm/Android hosts makes `ROC Arcade` cartridges portable across desktop, browser `wasm32`, and Android without rewriting game rules.

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` (`#28437`) & `Roc` Platforms**: Maintain **[a `Roc` Zig-compiler & Rust-host ABI compatibility matrix for `ROC Arcade`](roc-zig-compiler-and-rust-host-abi-matrix-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Feb 2025 Rust-to-Zig rewrite announcement and `|arg1, arg2| body` lambda syntax change (`rtfeldman` on HN Feb 4–5, 2025; InfoQ Jun 15, 2026), plus mid-2026 status (`~18,000` lines Rust -> `~1,700` lines Zig LLVM codegen, Canonical IR, remaining items incl. builtins `#9596`, `basic-cli v0.20.0`, `basic-webserver v0.13.1`) are verified from `news.ycombinator.com`, `infoq.com`, and `asopi.tech` (Jul 3, 2026).

## Primary Citations

- [Hacker News — `Roc` Rewrites the Compiler in Zig (incl. `rtfeldman` Lambda Syntax Comment, Feb 4–5, 2025)](https://news.ycombinator.com/item?id=42935516)
- [Asopi Tech — Getting Started with `Roc` in Mid-2026 (Zig Compiler Rewrite Table & Host Versions, Jul 3, 2026)](https://asopi.tech/en/blog/20260703_2/)
- [InfoQ — Zig Ecosystem & `Roc` Compiler Rewrite Quote (Jun 15, 2026)](https://www.infoq.com/news/2026/06/zero-native-zig-xplatform-vercel/)

# Roc Compiler Zig Rewrite: Architecture, Dev Build Speed & Platform ABI Evolution

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

In February 2025, Richard Feldman announced a ground-up rewrite of the **[Roc](../software-tools/roc.md)** compiler from Rust into **Zig** ([Ziggit: Roc lang to be rewritten in Zig](https://ziggit.dev/t/roc-lang-to-be-rewritten-in-zig/8363), [Hacker News discussion](https://news.ycombinator.com/item?id=42935516)). Rather than being an ideological language swap, the rewrite targets compiler iteration speed, data-oriented memory layout, and first-class static/cross-linking tooling—reshaping both Roc's compiler internals and how downstream projects (`basic-cli`, ROC Arcade `#28437`) consume nightly Roc builds.

## Verified Motivations & Architectural Changes

### 1. Why Zig Replaced Rust for the Roc Compiler

- **Scratch Compile Speed**: Slow incremental and clean rebuild times in the multi-crate Rust compiler created sustained developer friction. Zig's custom `x86_64` debug backend compiles a ~300K-line compiler codebase from scratch in a couple of seconds without invoking LLVM for dev iterations ([Ziggit: Roc lang to be rewritten in Zig](https://ziggit.dev/t/roc-lang-to-be-rewritten-in-zig/8363)).
- **Domain-Specific Tooling Over Ecosystem Breadth**: While `crates.io` is vastly larger, the specific dependencies a compiler actually needs—integrated LLVM bitcode tooling, hermetic `musl` static linking, and cross-compilation without external sysroots—are built directly into the Zig toolchain ([Rust-to-Zig lessons from Roc compiler rewrite](https://www.reddit.com/r/rust/comments/1ow5580/moving_from_rust_to_zig_richard_feldman_on/)).
- **Platform/Host Migration**: Upstream platforms such as `roc-lang/basic-cli` track the rewrite on dedicated migration branches (e.g., `migrate-zig-compiler`), and developer bootstrap helpers like [`rickhull/roc-init`](https://github.com/rickhull/roc-init) warn that older `roc-lang.org` docs still reflect the legacy Rust compiler while syntax and builtins (`Builtin.roc`, `all_syntax_test.roc`) evolve on `roc-nightly`.

### 2. Implications for `developing-today/code` & ROC Arcade (`#28437`)

- **Pin & Cross-Check Nightly Syntax**: Any Roc modules or platform hosts in `developing-today/code` must pin exact `roc-nightly` revisions and verify against the compiler's own `Builtin.roc` rather than legacy online docs ([rickhull/roc-init](https://github.com/rickhull/roc-init)).
- **Cleaner Native & Wasm Host Tooling**: Moving the compiler and linker pipeline onto Zig aligns naturally with hermetic `zig cc` cross-compilation and minimal host ABIs ([Rust & Zig `cdylib` FFI & UniFFI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)).

## Related Catalog Entries

- [Roc Language](../software-tools/roc.md)
- [Rust & Zig `cdylib` FFI, `C-unwind` & UniFFI ABI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)
- [WASI Preview 2 & Component Model](../protocols-standards/wasi-preview2-component-model.md)

## Sources

- [Ziggit — Roc lang to be rewritten in Zig (Feb 4, 2025)](https://ziggit.dev/t/roc-lang-to-be-rewritten-in-zig/8363)
- [Reddit r/rust — Moving from Rust to Zig: Richard Feldman on Roc compiler rewrite (Nov 13, 2025)](https://www.reddit.com/r/rust/comments/1ow5580/moving_from_rust_to_zig_richard_feldman_on/)
- [rickhull/roc-init — New Roc Compiler QuickStart (GitHub)](https://github.com/rickhull/roc-init)
- [Hacker News — Roc rewrites the compiler in Zig (Feb 4, 2025)](https://news.ycombinator.com/item?id=42935516)

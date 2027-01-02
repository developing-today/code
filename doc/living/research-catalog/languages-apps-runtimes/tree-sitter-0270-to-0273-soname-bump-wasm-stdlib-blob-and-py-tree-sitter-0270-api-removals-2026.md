# Tree-sitter `0.27.0–0.27.3` (Dec 2026): `libtree-sitter.so.0.27` SONAME Bump, WASM Stdlib Blob, and Binding API Removals

- **Series:** `research-library-lane3-b229-v1` (Lane 3 — Languages, Apps & Runtimes)
- **Tracking:** `Refs #20785`
- **Date:** 2027-01-01
- **Scope:** Core `tree-sitter` `0.27.0–0.27.3` ([GitHub releases](https://github.com/tree-sitter/tree-sitter/releases)), Rust crate (`docs.rs`), Debian `0.27.3-1` packaging & WASM stdlib audit, `py-tree-sitter 0.27.0` breaking removals, and ecosystem version-skew implications for `developing-today/code`, `id`, `launchpad`, and `roc`.

## Executive Summary

Between August 30 and December 13, 2026, Tree-sitter shipped the **`0.27.x` series** (`0.27.0` → `0.27.3`), introducing a **`libtree-sitter.so.0.27` SONAME bump** (`libtree-sitter0.26` → `libtree-sitter0.27`), a `cargo xtask build-wasm-stdlib` prebuilt WASM external-scanner stdlib blob backed by a vendored `musl`/`wasi-libc` subset, and breaking cleanup across language bindings (notably **`py-tree-sitter 0.27.0`**, which removes `Language.version`, `Language.query`, and `timeout_micros` in favor of `abi_version`, `Query()`, and `progress_callback`).

Across distributions and ecosystems, **binding version skew** is the main operational hazard: core CLI/C/Rust packages are on `0.27.3` ([mise-versions](https://mise-versions.jdx.dev/tools/tree-sitter), [prefix.dev](https://prefix.dev/channels/github-releases/packages/tree-sitter)), `py-tree-sitter` is on `0.27.0` (2026-11-23), grammar wheels such as `tree-sitter-scala` remain on `0.26.15` (2026-12-13), and Node.js bindings on npm/yarn trail at `0.25.1` (2026-07-28).

## Release Progression (`0.26.13` → `0.27.3`)

| Version   | Date       | Highlights                                                                                                                                                                                                                                                                                                                     |
| --------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `0.26.13` | 2026-08-23 | Final `0.26.x` patch release (`libtree-sitter0.26`).                                                                                                                                                                                                                                                                           |
| `0.27.0`  | 2026-08-30 | Major minor bump with **`libtree-sitter0.27` SONAME bump** and binding API removals.                                                                                                                                                                                                                                           |
| `0.27.1`  | 2026-10-08 | Maintenance update in the `0.27.x` series.                                                                                                                                                                                                                                                                                     |
| `0.27.2`  | 2026-11-07 | Maintenance update; reflected on [Docs.rs](https://docs.rs/crate/tree-sitter/latest) with `wasm` feature support.                                                                                                                                                                                                              |
| `0.27.3`  | 2026-12-13 | Latest upstream release; prebuilt binaries published for `linux-64`, `linux-aarch64`, `osx-64`, `osx-arm64`, `win-64`, and `win-arm64` ([prefix.dev](https://prefix.dev/channels/github-releases/packages/tree-sitter), [Homebrew container](https://github.com/orgs/Homebrew/packages/container/package/core%2Ftree-sitter)). |

## Packaging, C ABI, and WASM Stdlib Architecture

The Debian `tree-sitter 0.27.3-1` experimental review (2026-12-22, [`dfsg-new-queue`](https://dfsg-new-queue.debian.org/reviews/tree-sitter/0.27.3-1)) surfaces three details directly relevant to Nix packaging and cross-language ABI stability:

1. **SONAME bump:** `libtree-sitter0.26` → `libtree-sitter0.27` (`libtree-sitter.so.0.27`). Downstream C/Rust/Zig hosts dynamically linking `libtree-sitter` must rebuild or pin per minor series.
2. **Embedded WASM stdlib blob:** `lib/src/wasm-stdlib/external_scanner_stdlib.h` is a generated WASM blob built via `cargo xtask build-wasm-stdlib` from in-tree `external_scanner_allocator.c`, `stdio.c`, and a vendored `musl`/`wasi-libc` subset (requiring accurate third-party license attribution).
3. **Distro WASM stripping:** Debian removes the `wasm` feature (`Remove-wasm-feature.patch`, leaving `TREE_SITTER_FEATURE_WASM` undefined) because it prefers not to ship the prebuilt blob without rebuilding it inside the archive. Hermetic Nix derivations that need runtime WASM grammars should verify whether they rebuild `external_scanner_stdlib.h` from source or disable the `wasm` feature explicitly.

## `py-tree-sitter 0.27.0` Breaking API Removals & Fixes

Released 2026-11-23 ([PyPI](https://pypi.org/project/tree-sitter/), [GitHub releases](https://github.com/tree-sitter/py-tree-sitter/releases)):

- **Removals / replacements:**
  - `Language.version` → `Language.abi_version`
  - `Language.query(source)` → `Query(language, source)`
  - `Parser.timeout_micros` & `QueryCursor.timeout_micros` → **`progress_callback`** in `parse()`, `matches()`, and `captures()`
  - `Node.child_containing_descendant(d)` → `Node.child_with_descendant(d)`
  - `LookaheadIterator.iter_names()` → `names()`; `reset_state` → `reset(state, language)`
  - Query execution settings (`match_limit`, `did_exceed_match_limit`, `set_max_start_depth`, `set_byte_range`, `set_point_range`, `captures`, `matches`) consolidated onto `QueryCursor`.
- **Additions & fixes:**
  - `Parser.parse()` accepts **`utf16le` and `utf16be`** encodings.
  - Fixed `PyLong_AsSize_t` for pointer-sized language IDs (`#470`), ref leak in `captures_for_match` (`#471`), `point` refcounting (`#466`), and bytes-like callback text handling (`#465`).
- **Wheels & supply-chain note:** Prebuilt wheels cover CPython `3.11–3.15` on `win_amd64`, `win_arm64`, `musllinux_1_2_x86_64`, `manylinux_2_31/2_39_riscv64`, `macosx_11_0_arm64`, and `macosx_10_9–10_15_x86_64` — **published without PyPI provenance attestation** (as is [`tree-sitter-scala 0.26.15`](https://pypi.org/project/tree-sitter-scala/)).

## Design Trade-Offs & Relevance to `developing-today/code`

1. **Dynamic vs. static `libtree-sitter`:** Because Tree-sitter bumps SONAME on `0.x` minor releases (`0.26` → `0.27`), static linking inside Rust tools avoids runtime breakage, while shared-library consumers in Nix/Debian must lock the exact `0.27.x` series.
2. **Unified cancellation via `progress_callback`:** Replacing fixed microsecond timeouts with explicit `progress_callback` hooks matches cooperative cancellation patterns used in LSPs and browser/WASM workers.
3. **Provenance & WASM-blob hygiene:** Tools ingesting untrusted grammar `.wasm` modules inherit Tree-sitter's vendored `musl`/`wasi-libc` scanner stdlib surface; verify whether Nix builds regenerate `external_scanner_stdlib.h` from source or disable `wasm` when unused.
4. **Watch binding lag across languages:** Do not assume Node.js ([`0.25.1`](https://classic.yarnpkg.com/en/package/tree-sitter)) or every grammar package matches `0.27.3` CLI/Rust features—pin grammar ABI versions explicitly.

## Related Research Notes

- [rust-analyzer (2025–2026): next-gen trait solver, Salsa 0.28.7, and proc-macro server ABI](./rust-analyzer-2025-2026-next-gen-trait-solver-salsa-0287-ghsa-xc3w-55vh-cw3w-thinmap-and-proc-macro-server-abi-for-developing-today-code-2026.md)
- [Rolldown 1.0, Oxc, Oxlint, tsrs, and Vite 8: Rust bundler, NAPI, and WASM build trade-offs](./rolldown-10-oxc-oxlint-tsrs-and-vite-8-2025-2026-rust-bundler-napi-hook-filters-type-aware-linting-wasm-build-and-biome-tradeoffs-for-id-and-launchpad-2026.md)
- [abi-cafe and libabigail abidiff: cross-compiler C ABI verification for Rust, Zig, and Roc DLL boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [ZLS 0.15 to 0.17.1: workspace symbols, build-on-save, and Build System Protocol](./zls-zig-language-server-015-to-0171-workspace-symbols-build-on-save-per-module-imports-and-build-system-protocol-2026.md)
- [Layered Rust supply-chain CI: cargo-deny 0.22.3, selective cargo-vet, and cargo-auditable](./layered-rust-supply-chain-ci-cargo-deny-0223-selective-cargo-vet-and-cargo-auditable-for-developing-today-code-2026.md)

## Follow-Up Queue (Lane 3)

- **`cargo-auditable 0.7.8`** (2026-11-25, [releases](https://github.com/rust-secure-code/cargo-auditable/releases)): verify SBOM section format and Rust `1.100+` compatibility against `layered-rust-supply-chain-ci`.
- **Tree-sitter WASM stdlib reproducibility in Nix:** confirm whether nixpkgs `tree-sitter 0.27.3` rebuilds `external_scanner_stdlib.h` from source or patches out `TREE_SITTER_FEATURE_WASM` like Debian `0.27.3-1`.

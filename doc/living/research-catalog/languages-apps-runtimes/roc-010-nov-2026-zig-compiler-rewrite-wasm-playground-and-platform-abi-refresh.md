---
title: "Roc 0.1.0 (Nov 2026) & Zig 0.17.1 Compiler Rewrite Refresh: Wasm Playground, Echo Platform & Stable Installers"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "roc"
  - "zig"
  - "wasm"
  - "compiler"
  - "platform-abi"
  - "super"
---

# Roc 0.1.0 (Nov 2026) & Zig 0.17.1 Compiler Rewrite Refresh: Wasm Playground, Echo Platform & Stable Installers

## Executive Summary

On **November 23, 2026**, the Roc team published **Roc `0.1.0`** (`ee83568`, following RC1 `15177e9` on Nov 21 and RC2 `ee83568` on Nov 23)—marking the transition out of the `0.0.0-alpha` / `alpha3-rolling` era onto the new **Zig-based Roc compiler** ([roc-lang/roc Releases](https://github.com/roc-lang/roc/releases), [www.roc-lang.org](https://github.com/roc-lang/www.roc-lang.org)). This `r2` refresh updates our earlier rewrite tracking notes ([Roc Zig Rewrite 89–92% Codebase](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md), [Roc New Zig Compiler & Erased Callable Host ABI](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)) with the concrete `0.1.0` release mechanics, **Zig `0.17.1`** toolchain pin, browser Wasm (`playground.wasm` / `echo.wasm.zst`) build contract, and automated multi-OS installer promotion.

## Key Milestones in Roc `0.1.0` & Ecosystem Tooling (Late 2026)

| Area                         | Verified Late-2026 State                                                                                                                                                                                                                                                                                                    | Engineering Impact                                                                                                                                                                                  |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Release & Versioning**     | **Roc `0.1.0`** tagged Nov 23, 2026 (`ee83568`); permanent versioned releases promoted via `website/stable-releases.txt` with SHA-256 digests across **5 supported OS/arch archives** ([roc-lang/roc Releases](https://github.com/roc-lang/roc/releases), [www.roc-lang.org](https://github.com/roc-lang/www.roc-lang.org)) | Replaces fragile nightly-only pinning with checksum-verified stable releases across Linux, macOS, and Windows                                                                                       |
| **Toolchain Pin**            | `roc-lang/roc-playground` requires **Zig `0.17.1`** and **Node.js 24 LTS** ([roc-playground](https://github.com/roc-lang/roc-playground))                                                                                                                                                                                   | Aligns directly with our [Zig 0.16–0.17 Oct 2026](./zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026.md) tracking                                                 |
| **Browser / Wasm Artifacts** | Builds `playground.wasm` and `echo.wasm` (`echo.wasm.zst` with checksum verification in `website/compiler-wasm.json`) from the exact SHA in `roc-revision`                                                                                                                                                                  | Enables zero-install browser execution of headerless `main!` programs via the `echo` platform (**64 KiB** program limit) with full compiler diagnostics, hover, REPL evaluation, and error recovery |
| **Syntax & Error Handling**  | Effectful functions (`!` suffix) fully replace `Task`; `?` early-return & error-mapping operator, `??` lazy default unwrap, `Result.map_ok`, and automated `roc format --migrate` ([roc-lang/roc Releases](https://github.com/roc-lang/roc/releases))                                                                       | Stabilizes core app ergonomics for `Super`, `Launchpad`, and ROC Arcade programs                                                                                                                    |
| **Dogfooding & CI**          | `www.roc-lang.org` itself builds using the Zig-based Roc compiler (`website/build_website.roc` + `basic-ssg` platform), and each example pins its validated Roc release (`roc: "0.1..."`) in its app header                                                                                                                 | Provides a real-world template for reproducible Roc app version pinning in monorepos                                                                                                                |

## Caveats & Current Boundaries

- **Playground / Compiler Maturity Warning**: Even with `0.1.0` tagged, `roc-lang/roc-playground` explicitly notes that the new Zig-based Roc compiler is still a work in progress with known bugs and is intended for developers and contributors ([roc-playground](https://github.com/roc-lang/roc-playground)).
- **Echo Wasm Ceiling**: The browser `echo` platform enforces a **64 KiB** program size cap—fine for snippets, tutorials, and micro-cartridges, but larger `Super` or ROC Arcade web apps still need dedicated host/Wasm platforms.
- **macOS Floor**: macOS builds target macOS 13+ (dropping macOS 12 and legacy `old_linux` tarballs).

## Concrete Relevance to `Super`, `Launchpad`, `id`, and ROC Arcade

- **Pin `0.1.0` + Zig `0.17.1` in Nix Flakes**: Lock `developing-today/code` Roc builds to the `0.1.0` (`ee83568`) archive SHA-256 digests and Zig `0.17.1` instead of drifting nightlies (see [Roc `0.1.0`, Zig `0.17.1` & `echo.wasm` Migration Starter](./roc-010-zig-017-1-and-echo-wasm-migration-for-super-and-launchpad-starter.md)).
- **Browser Preview Harness**: Reuse `roc-playground`'s `playground.wasm` + `echo.wasm.zst` checksum-verified pipeline to power interactive Roc snippets inside `Launchpad` docs and ROC Arcade tutorials.

## References

- [roc-lang/roc Releases on GitHub](https://github.com/roc-lang/roc/releases)
- [roc-lang/roc-playground on GitHub](https://github.com/roc-lang/roc-playground)
- [roc-lang/www.roc-lang.org on GitHub](https://github.com/roc-lang/www.roc-lang.org)

# `libwild` — In-Memory Rust Linking Library for Compilers & Toolchains

- **Slug**: `libwild-in-memory-linker-api`
- **Category**: `software-tools`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Wild Rust Linker (`libwild`), `mold` & `rust-lld`](./wild-rust-linker-libwild-mold-2026.md)
  - [Roc Programming Language](./roc.md)

## Overview

Starting with the August 2026 release of **`wild`** (`wild-linker/wild`), the project exposed **`libwild`** as an embeddable Rust library capable of linking **input object files and output binaries entirely in memory**—eliminating subprocess spawn overhead and temporary disk I/O for compilers, JITs, and developer tooling.

## Open Questions for Deep Research (`r2`)

1. Measure end-to-end link latency of in-memory `libwild` vs. subprocess `wild` / `rust-lld` for small-to-medium ELF and Wasm modules.
2. Evaluate embedding `libwild` inside custom Rust/Roc build runners or hot-reload dev servers.

## Primary Links

- [Wild Linker Releases (`wild-linker/wild`, Aug–Oct 2026)](https://github.com/wild-linker/wild/releases/)

# ZLS `0.17` Build-on-Save & WASI Bundle for Roc Zig Compiler & `libghostty-vt` DX

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

How should `developing-today/code` pin and configure **ZLS `0.17.1`** across Nix devShells and browser-hosted tooling to support Zig `0.16`/`0.17` workflows (`libghostty-vt`, Roc's Zig compiler rewrite, and `zig build` cross-compilation)?

## Actionable Hypotheses

1. **Lockstep Nix Pinning**: Pair exact `zig` and `zls` minor versions (`0.17.0` / `0.17.1`) in flake devShells so AST/std analysis never drifts across contributors.
2. **Build-on-Save Diagnostics**: Enable `enable_build_on_save` with `@compileLog` surfacing (`#2493`) while documenting the `0.17.0` `#3277` caveat for standalone `b.addModule` exports without a compile step (attach a lightweight `check` step in `build.zig`).
3. **Browser Playground Potential**: Evaluate `zls-wasm32-wasi-0.17.0.tar.xz` (2.36 MiB) for zero-install browser completions in ROC Arcade / Zig platform playgrounds.

## Related Research

- Primary deep dive: [ZLS (Zig Language Server, `0.15.0`–`0.17.1`, 2025–2026)](./zls-zig-language-server-015-to-0171-workspace-symbols-build-on-save-per-module-imports-and-build-system-protocol-2026.md)
- Zig targets: [Roc Compiler Zig Rewrite (2025–2026)](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md) and [`libghostty-vt` `1.0`](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)

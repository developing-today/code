# Starter Draft: `libghostty-vt 1.0` Wasm & C-ABI Embedding for `Launchpad` and `Super`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)
  - [zig-016-std-io-and-def-dll-import-libs-for-roc-platforms.md](./zig-016-std-io-and-def-dll-import-libs-for-roc-platforms.md)

## Goal

Evaluate embedding `libghostty-vt 1.0.0` (built with Nix-pinned Zig `0.17.1`) as a sub-500 KB stripped `simd128` Wasm terminal viewer (`-Dvt-features=-all,+render-state`) for `Launchpad` / `Super` web log/PTY panes and via C-ABI in native Rust TUI tests.

## Open Questions for `r2`

1. What is the exact brotli-compressed size of `ghostty-vt.wasm` with `-Dvt-features=-all,+render-state,+input-encode,+selection,+color` vs. `xterm.js`?
2. Which Rust binding crate cleanly wraps `libghostty-vt 1.0` opaque handles without `unsafe` lifetime pitfalls?
3. How cleanly does `zig 0.17.1` build `libghostty-vt` inside our Nix flake?

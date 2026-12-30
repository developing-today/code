# `libghostty-vt 1.0` (`vt-1.0.0`, Nov 2026): Zig `0.17` Stable C-ABI Terminal Engine, Opaque Handles, and Sub-1 MB `simd128` WebAssembly

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [libghostty-vt-10-wasm-and-c-abi-for-launchpad-and-super.md](./libghostty-vt-10-wasm-and-c-abi-for-launchpad-and-super.md)
  - [zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
  - [../runtimes/zig-016-to-017-std-io-build-server-protocol-fincremental-and-cimport-removal-2026.md](../runtimes/zig-016-to-017-std-io-build-server-protocol-fincremental-and-cimport-removal-2026.md)

## 1. Architecture & C-ABI Design Discipline

**`libghostty-vt 1.0.0`** (`vt-1.0.0`, November 2026) extracts Ghostty's Zig VT/escape-sequence parser and terminal state machine into a standalone, independently versioned C-ABI library ([PACKAGING-LIBGHOSTTY.md](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md); [Your JetBrains Terminal Runs on Ghostty Now, Nov 2026](https://blog.authon.dev/what-is-libghostty-jetbrains-terminal)).

- **Strict Scope Boundary**: `libghostty-vt` accepts raw terminal byte streams and maintains screen grid, styles, colors, and scrollback reflow state—intentionally omitting GPU rendering, font shaping, and PTY management so any host UI (IDE, web canvas, TUI test harness, or Rust/Go daemon) can embed it with zero dependency bloat (requires only `libc` natively).
- **Forward-Compatible C-ABI Pattern**: `1.0` enforces SemVer with `SONAME` bumps strictly on breaking major versions (`pkg-config` supports both shared `libghostty-vt` and `libghostty-vt-static`). Every object is exposed exclusively as an **opaque handle**, and properties are read/written through **enum-keyed getters and setters** so adding new terminal properties never adds exported symbols or breaks struct layouts ([Your JetBrains Terminal Runs on Ghostty Now](https://blog.authon.dev/what-is-libghostty-jetbrains-terminal); [PACKAGING-LIBGHOSTTY.md](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md)).
- **Ecosystem Adoption**: Already ships inside **JetBrains Terminal**, tracks over `100` community projects (`awesome-libghostty`) with bindings for Rust, Go, JS, Swift, and Python, has an approved Neovim PR ready to replace `libvterm` (closing a 10-year scrollback reflow issue), and is packaged as a prebuilt Wasm module for Go/`wazero` in `bradfitz/tsterm` (`vt-1.0.0`, `Zig 0.17.1`) ([Your JetBrains Terminal Runs on Ghostty Now](https://blog.authon.dev/what-is-libghostty-jetbrains-terminal); [bradfitz/tsterm-prebuilt/ghosttyvt](https://pkg.go.dev/github.com/bradfitz/tsterm-prebuilt/ghosttyvt)).

## 2. WebAssembly & Build-Time Feature Stripping

- **Sub-1 MB `simd128` Wasm Build**: Building via `zig build -Demit-lib-vt -Dtarget=wasm32-freestanding -Doptimize=ReleaseSmall` produces `zig-out/bin/ghostty-vt.wasm` under **`1 MB`** with **`simd128` enabled by default** (supported by Chrome 91+, Firefox 89+, Safari 16.4+; opt out with `-Dcpu=generic`) ([PACKAGING-LIBGHOSTTY.md](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md)).
- **Granular `-Dvt-features` Stripping**: Packaging flags strip unused VT subsystems at compile time while keeping C API symbols exported (returning `GHOSTTY_UNSUPPORTED`, queryable via `ghostty_build_info`):
  - Read-only terminal viewer: `-Dvt-features=-all,+render-state` (roughly **halves compressed Wasm size**).
  - Interactive terminal: `-Dvt-features=-all,+render-state,+input-encode,+selection,+color`.

## 3. Design Trade-Offs & Failure Modes

- **Strict Zig Major.Minor Pinning**: Until Zig hits `1.0`, each `libghostty-vt` release enforces an exact `major.minor` Zig version check in `build.zig` (`libghostty-vt 1.0.0` requires **Zig `0.17.x`**)—easy to pin hermetically in Nix `flake.nix`, but painful in unpinned system builds ([PACKAGING-LIBGHOSTTY.md](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md)).
- **No Renderer / PTY Included**: Embedders must still supply their own PTY layer (`portable-pty` / ConPTY / WebSocket stream) and cell renderer (DOM/Canvas/WGPU).
- **Split Debug Info by Default**: `-Dstrip` defaults to `false` (except under `ReleaseSmall`), requiring explicit stripping or split-debug packaging for lean Android/container artifacts.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `vt-1.0.0` independent versioning and `SONAME` policy, Zig `0.17` (`0.17.1`) build requirement, opaque-handle + enum-keyed C ABI, `wasm32-freestanding` default `simd128` and `-Dvt-features` halving compressed Wasm size, `ghostty_build_info` / `GHOSTTY_UNSUPPORTED`, JetBrains Terminal adoption, and `bradfitz/tsterm` `wazero` prebuilt package.
- **Reported Figures**: "Under 1 MB of WASM" and "roughly halves compressed module size" come from Ghostty's packaging doc and Nov 2026 review; exact gzip/brotli sizes depend on feature flags and `ReleaseSmall` vs. `ReleaseFast`.
- **Speculation / Open Questions**: Whether `libghostty-vt`'s opaque-handle + enum-keyed C-ABI pattern should serve as our template for future Zig/Roc native shared-library boundaries.

## 5. Relevance to `Launchpad`, `Super`, `Fleet`, and `id`

- **Browser & Native Terminal Panes**: Replaces heavy JS `xterm.js` parsing in `Launchpad` / `Super` web dashboards with a sub-500 KB (stripped) `simd128` Wasm VT engine—and reuses the exact same `libghostty-vt` C-ABI natively in Rust desktop/CLI hosts and TUI integration tests.
- **Next Step**: Prototype `libghostty-vt 1.0` (`-Dvt-features=-all,+render-state`) in Wasm + Rust FFI for `Launchpad` log/PTY streaming in [libghostty-vt-10-wasm-and-c-abi-for-launchpad-and-super.md](./libghostty-vt-10-wasm-and-c-abi-for-launchpad-and-super.md).

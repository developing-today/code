# FAKE-08 (`v0.0.2.20`), ZEPTO-8 & `z8lua` Clean-Room PICO-8 Runtimes: 16.16 Fixed-Point Semantics, Libretro/Android Scoped-Storage Trade-Offs, Minimal 14-Call ABI Surface & Lessons for ROC Arcade (`#28437`)

- **Status**: Living research catalog entry (Lane 1 — Games & Engines, Batch `b247`)
- **Last verified**: 2027-01-02
- **Tracking issue**: `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Primary references**: [`jtothebell/fake-08`](https://github.com/jtothebell/fake-08) & [Releases (`v0.0.2.20`)](https://github.com/jtothebell/fake-08/releases), [FAKE-08 Android Libretro & Daijishō Wiki](https://github.com/jtothebell/fake-08/wiki/Android-Libretro-Instructions), [`samhocevar/zepto8`](https://github.com/samhocevar/zepto8), [`samhocevar/z8lua`](https://github.com/samhocevar/z8lua), [`monteslu/gametank_lua_sdk/docs/PICO8.md` (Jul 2, 2026)](https://github.com/monteslu/gametank_lua_sdk/blob/main/docs/PICO8.md)
- **Related catalog entries**:
  - [PICO-8 `0.2.6`–`0.2.7` (2024–2026): Preprocessor Removal, Untrusted Cart Security & Splore Prefetch](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md)
  - [MiSTer PICO-8 Hybrid FPGA Core (2026): ZEPTO-8 ARM HPS, 256x224 CRT & `.inp` Replay](./mister-pico-8-hybrid-fpga-core-2026-zepto8-arm-hps-native-256x224-crt-ddr3-dcfifo-audio-inp-replay-and-ci-manifest-guardrails-for-roc-arcade-2026.md)
  - [TIC-80 `1.2`–`1.4.1`: Multi-Backend Metal, Libretro Save-State Gap & MIT/Pro Model](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md)
  - [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [libretro & RetroArch Core ABI (2025–2026): `retro_serialize`, Run-Ahead & Frontend Patterns](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
  - [muOS `2612` Supernova: Pickles Libretro Host, Offline Cheevo Cache & Performance Tiers](./muos-2612-supernova-pickles-libretro-host-offline-cheevo-cache-and-performance-tiers-2026.md)

## Executive Summary

Because Lexaloffle's official **PICO-8** runtime is closed-source commercial software targeting Windows, macOS, Linux, Raspberry Pi, and Web export, an entire clean-room ecosystem emerged to run `.p8` and `.p8.png` cartridges on homebrew consoles, budget ARM/MIPS handhelds, FPGA HPS cores, and Android RetroArch frontends. Two foundational C++ projects anchor this ecosystem—**`ZEPTO-8`** ([`samhocevar/zepto8`](https://github.com/samhocevar/zepto8)) and **`FAKE-08`** ([`jtothebell/fake-08`](https://github.com/jtothebell/fake-08))—both built on Sam Hocevar's **`z8lua`** ([`samhocevar/z8lua`](https://github.com/samhocevar/z8lua)) fork of Lua implementing PICO-8's dialect and 16.16 fixed-point number model.

Studying how clean-room PICO-8 reimplementations succeed—and where they drift or stall—yields direct architectural guardrails for **ROC Arcade (`#28437`)**:

1. **Dialect & numeric drift are the #1 clean-room compatibility killer**: `z8lua` carries 158+ commits over upstream `lua/lua` to reproduce PICO-8 syntax sugar, 64-KiB memory peek shorthands (`@`, `%`, `$`), and 16.16 fixed-point arithmetic—yet still diverges on the `^` (power) operator (implemented in floating-point rather than bit-exact 16.16 fixed-point).
2. **Closed-source upstream velocity outruns volunteer reimplementations**: `FAKE-08`'s last upstream release (`v0.0.2.20`, Mar 11, 2023) tracks PICO-8 `0.2.4`-era features (extended RAM, custom fonts, note crossfading, `stat(46..56)`), leaving newer PICO-8 `0.2.5+`–`0.2.7` carts broken on homebrew handhelds and Android libretro cores.
3. **AOT compilation over a tiny ABI beats reimplementing a scripting VM**: As highlighted by July 2026 GameTank PICO-8 analysis ([`monteslu/gametank_lua_sdk/docs/PICO8.md`](https://github.com/monteslu/gametank_lua_sdk/blob/main/docs/PICO8.md)), Celeste Classic (`ccleste`) required only **14 API calls** (`music`, `spr`, `btn`, `sfx`, `pal`, `pal_reset`, `circfill`, `print`, `rectfill`, `line`, `mget`, `camera`, `fget`, `map` + `init`/`update`/`draw`), while Lua interpreters (`FAKE-08`, `ZEPTO-8`, `pemsa`, `yocto-8`) pay heavy CPU overhead on weak silicon. ROC Arcade avoids both traps by keeping the cartridge contract open-source, versioned, and ahead-of-time compiled (Roc/Wasm/native) against a small, deterministic host ABI.

## Ecosystem Architecture: `z8lua`, `ZEPTO-8` & `FAKE-08`

### 1. `z8lua` — The Shared PICO-8 Lua Dialect VM

[`samhocevar/z8lua`](https://github.com/samhocevar/z8lua) (105 stars, forked from `lua/lua`, 158 commits ahead on the composite `zepto8` branch) is the shared execution layer underneath both ZEPTO-8 and FAKE-08:

- **Syntax & language extensions**: Single-line `if` syntax, `?"hello"` print shorthand, compound assignment operators (`+=`, `/=`, etc.), C-style `!=`, C++-style `//` comments, binary literals (`0b1001001.10010`), and PICO-8 math intrinsics (`shr`, `atan2`, `flr`, `inext`).
- **64-KiB memory bridge**: Exposes `LUA_API void lua_setpico8memory(lua_State *L, unsigned char const *p)` so `@`, `%`, and `$` (`peek`, `peek2`, `peek4` shorthands) read directly from the virtual console's 64-KiB address space (otherwise returning `0`).
- **16.16 fixed-point semantics** (documented in detail in the July 2026 [`gametank_lua_sdk/docs/PICO8.md`](https://github.com/monteslu/gametank_lua_sdk/blob/main/docs/PICO8.md) spec):
  - Range `[-32768.0, 32767.99999]` (`0x7fff.ffff`) with two's-complement wrap on overflow.
  - Division by zero and `abs(-32768)` saturate to `±0x7fff.ffff`.
  - `sgn(0) == 1`, `flr` toward `-∞`, turns-based screen-space trig (`sin(0.25) == -1`, `cos(0) == 1`), and `t()` / `time()` defined as `frames / 60`.
- **Known divergence**: `z8lua` implements `^` (exponentiation) via floating-point arithmetic, causing both performance overhead on FPU-less targets and non-bit-identical results versus official PICO-8.

### 2. `ZEPTO-8` — Clean-Room Emulator, `z8tool` & MiSTer HPS Lineage

[`samhocevar/zepto8`](https://github.com/samhocevar/zepto8) (316 stars, free software by Sam Hocevar) bundles the experimental `zepto8` PICO-8 emulator, the `z8tool` cartridge inspection/conversion toolkit, and an unfinished `z8dev` IDE. Its C++ core also serves as the ARM HPS execution engine inside the 2026 MiSTer hybrid FPGA PICO-8 core (see sibling MiSTer PICO-8 entry).

### 3. `FAKE-08` — Homebrew Consoles, Retro Handhelds & Libretro/Android

[`jtothebell/fake-08`](https://github.com/jtothebell/fake-08) targets **only platforms that cannot run official PICO-8**—Nintendo 3DS (`.3dsx`/`.cia`), Nintendo Switch, PS Vita (with custom bubble launchers), Wii U, Bittboy/Miyoo CFW, Miyoo Mini / Onion OS, OpenDingux, and experimental **libretro cores** (`libfake08-arm64.so` on Android and Miyoo Mini)—explicitly declining Windows, macOS, Linux, Raspberry Pi, and Web builds.

Key milestones up to its latest release **`v0.0.2.20` (Mar 11, 2023)**:

- **PICO-8 `0.2.4` parity wave (`v0.0.2.15`–`v0.0.2.20`)**: Extended user RAM, remapped sprite/screen/map memory locations, custom fonts, most P8SCII control codes (audio control codes parsed but unplayed), custom audio instruments, note crossfading to eliminate clipping, `stat(46..56)`, multi-cart breadcrumbs (requiring all sub-carts locally, no Splore auto-download), and cross-architecture `cartdata` serialization.
- **Libretro & Android scoped-storage fixes (`v0.0.2.19`–`v0.0.2.20`)**: Added in-memory cart loading (solving Android scoped-storage file-path restrictions), analog-stick mouse emulation, and save states (**available only in libretro cores**, requiring `fake08_libretro.info` in the RetroArch cores directory).
- **Android frontend friction**: On Android RetroArch + **Daijishō**, users must disable RetroArch's built-in image viewer (otherwise `.p8.png` cartridges open as static PNGs!) and manually rewrite Daijishō's `am start` `LIBRETRO` path to `libfake08-arm64.so` ([Android Libretro Wiki](https://github.com/jtothebell/fake-08/wiki/Android-Libretro-Instructions)).

## Comparison Against Fantasy Console & Clean-Room Approaches

| Dimension                     | `FAKE-08` (`v0.0.2.20`)                                            | `ZEPTO-8` + `z8lua`           | Official PICO-8 (`0.2.6–0.2.7`)             | TIC-80 (`1.4.1`) / WASM-4                       | ROC Arcade (`#28437` Target)                 |
| ----------------------------- | ------------------------------------------------------------------ | ----------------------------- | ------------------------------------------- | ----------------------------------------------- | -------------------------------------------- |
| **License / Openness**        | Open-source C++ (clean-room)                                       | Free software C++ (`z8lua`)   | Closed-source commercial                    | MIT (TIC-80) / ISC (WASM-4)                     | Open-source Roc + Rust/Zig host              |
| **Execution model**           | `z8lua` interpreter                                                | `z8lua` interpreter           | Proprietary Lua 5.2 VM                      | Multi-lang VM / Wasm32                          | AOT-compiled pure Roc / Wasm                 |
| **Target platforms**          | 3DS, Switch, Vita, Wii U, Miyoo, Android libretro (no desktop/web) | Desktop + MiSTer ARM HPS      | Win/macOS/Linux/RPi/Web (no Android/Switch) | Desktop, Web, Android, libretro                 | Desktop, Web/Wasm, Android (`id`), handhelds |
| **Save states & determinism** | Libretro core only (`fake08_libretro.info` required)               | Experimental                  | No native savestates                        | WASM-4 linear RAM snapshot; TIC-80 libretro gap | First-class deterministic state snapshot     |
| **Compatibility risk**        | Frozen at ~`0.2.4` (Mar 2023); `^` float drift                     | Experimental; `^` float drift | Reference implementation                    | Single open upstream spec                       | Single open spec + versioned ABI             |

## Failure Modes & Operational Lessons

1. **`.p8.png` steganography vs. OS/frontend MIME handlers**: Packing cartridge code inside PNG LSBs is charming on desktop, but breaks Android RetroArch's built-in image viewer and scoped-storage pickers unless explicitly worked around. ROC Arcade should use an explicit, self-identifying cartridge extension/magic header (e.g., `.rocart` or OCI/CBOR/Wasm bundle) rather than overloading `.png`.
2. **Undocumented quirk accumulation**: PICO-8's evolving memory-mapped flags, P8SCII control codes, and `stat()` indices forced `FAKE-08` into an endless chase of undocumented edge cases. Keeping ROC Arcade's host ABI small (~15–25 pure, explicitly typed calls inspired by the 14-call `ccleste` core) and shipping a conformance test suite from day one prevents permanent compatibility drift.
3. **Android scoped storage requires in-memory loading**: Passing filesystem paths into native cores fails under Android's scoped storage (`content://` URIs); `FAKE-08`'s `v0.0.2.20` fix—accepting cart bytes directly in memory—should be mandatory in ROC Arcade's Android/Rust/JNI host API from the start.
4. **Interpreter overhead on constrained devices**: Running Lua interpreters on low-power ARM/MIPS chips leaves little headroom for 60 FPS frame budgets and CRT/audio processing; AOT-compiled Roc/Wasm cartridges eliminate interpreter dispatch tax while preserving deterministic fixed-point or IEEE-754 numeric contracts.

## Actionable Recommendations for `developing-today/code` (`#28437`)

- **Design ROC Arcade's v1 host ABI around a minimal ~15–20 call core**: Mirror the proven `ccleste` 14-call sufficiency boundary (sprite/tile draw, primitives, palette, camera, input, SFX/music, fixed-tick `init`/`update`/`draw`) with zero hidden MMIO side effects.
- **Mandate byte-slice (`&[u8]`) cartridge loading across all hosts**: Follow `FAKE-08` `v0.0.2.20`'s Android lesson—never require a POSIX filesystem path inside the core runtime so Android `VpnService`/scoped storage, Web/Wasm, and libretro memory-load paths share one codepath.
- **Publish an explicit numeric & RNG conformance suite**: Pin overflow, division, trig, and PRNG behavior in a runnable test cartridge so alternative hosts (desktop, Wasm, Android, future FPGA/handheld ports) can verify bit-exact determinism without reverse-engineering quirks like `z8lua`'s `^` operator.

## Primary Sources

- [`jtothebell/fake-08` GitHub Repository](https://github.com/jtothebell/fake-08)
- [`jtothebell/fake-08` Releases (`v0.0.2.11`–`v0.0.2.20`, Mar 11, 2023)](https://github.com/jtothebell/fake-08/releases)
- [`jtothebell/fake-08` Wiki — Android Libretro & Daijishō Setup](https://github.com/jtothebell/fake-08/wiki/Android-Libretro-Instructions)
- [`samhocevar/zepto8` GitHub Repository](https://github.com/samhocevar/zepto8)
- [`samhocevar/z8lua` GitHub Repository (PICO-8 Lua Dialect & `lua_setpico8memory`)](https://github.com/samhocevar/z8lua)
- [`monteslu/gametank_lua_sdk/docs/PICO8.md` (Jul 2, 2026) — 16.16 Fixed-Point Spec & 14-Call `ccleste` Surface](https://github.com/monteslu/gametank_lua_sdk/blob/main/docs/PICO8.md)

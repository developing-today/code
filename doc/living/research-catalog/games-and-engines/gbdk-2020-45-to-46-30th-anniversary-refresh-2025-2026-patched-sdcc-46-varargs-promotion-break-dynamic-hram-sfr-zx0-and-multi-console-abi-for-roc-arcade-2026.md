# GBDK-2020 4.5.0 to 4.6.0 (30th Anniversary Refresh, 2025–2026): Patched SDCC 4.6.0 r16705, Varargs Integer-Promotion Breakage, Dynamic HRAM `SFR` `ldh`, `zx0_decompress`, Multi-Console SM83/Z80/6502 ABI & ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines (`#20785`, `#28437`)
- **Primary Upstream**: [`gbdk-2020/gbdk-2020`](https://github.com/gbdk-2020/gbdk-2020) (`4.5.0`, Dec 2025 → `4.6.0`, Nov 2026 — GBDK 30th Anniversary) & [`gbdk-2020/gbdk-2020-sdcc`](https://github.com/gbdk-2020/gbdk-2020-sdcc/releases) (`sdcc-patched-gbdk-4.5.0` r15267 → `sdcc-patched-gbdk-4.6.0` r16705)
- **Prior Baseline**: Extends [`gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md`](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md) (`4.4` era) with the late-2025 (`4.5.0`) and late-2026 (`4.6.0`) compiler, ABI, HRAM, compression, and multi-console changes.
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

Between December 2025 (`4.5.0`) and November 2026 (`4.6.0`, marking GBDK's 30th anniversary), **GBDK-2020** shipped two consequential toolchain and runtime refreshes across its three CPU backends: **SM83** (Game Boy / Game Boy Color `-msm83:gb`, Analogue Pocket `-msm83:ap`, Mega Duck / Cougar Boy `-msm83:duck`), **Z80** (Sega Master System `-mz80:sms`, Sega Game Gear `-mz80:gg`, partial MSX-DOS `-mz80:msxdos`), and **MOS 6502** (NES `-mmos6502:nes`).

The two releases crystallize four engineering themes directly relevant to the **ROC Arcade Catalog (`#28437`)**, Nix-pinned retro build sandboxes, and cross-target ABI governance:

1. **Patched Compiler Pinning Is Mandatory, Not Optional**: Both `4.5.0` (`sdcc-patched-gbdk-4.5.0`, SDCC ~`4.5.0` r15267, Dec 21, 2025) and `4.6.0` (`sdcc-patched-gbdk-4.6.0`, SDCC ~`4.6.0` r16705 + backported commit `16777` signed `bool` indexing fix, Nov 11, 2026) rely on GBDK-specific SDCC patches. Unpatched distro `sdcc` packages break `lcc -debug` (missing `crt0.lst` errors) and NES/SMS banking workflows.
2. **ABI & Calling-Convention Breakage Across Fixed Emulator Interfaces**: SDCC `4.6.0` stopped allowing explicit casts to override standard C integer promotion in variadic (`va_args`) calls on `sm83`/`z80`. Because `EMU_printf()` binds to a fixed emulator ABI expecting unpromoted 8-bit values, **8-bit format types are no longer supported in `EMU_printf()`**—developers must promote to 16-bit format specifiers, while `gotoxy()`, `posx()`, `posy()`, `setchar()`, and `putchar()` migrated from `__sdcccall(0)` to `__sdcccall(1)`.
3. **Hardware-Specific Memory Placement & Compression**: `4.5.0` unlocked dynamic High RAM (`_HRAM`) allocation via `SFR my_hram_variable;` (backed by a new `dataseg` pragma for `z80`/`sm83` and `sm83` `sfr` export into `_HRAM` instead of `RSEG`) so hot 8-bit volatiles compile to fast `ldh` instructions, alongside built-in `zx0_decompress()` on `sm83` and `z80`.
4. **Reproducible Asset Tooling & Privacy Hygiene**: `png2asset` gained `-use_metafile` (`<inputfile>.meta`), binary palette export for `-bin`, and path-stripping in emitted `.c`/`.h` conversion-argument comments to stop leaking local usernames into committed assets; `romusage` added NES/hex/RAM inspection flags (`-p:NES1`, `-b:HEXVAL`, `-nMEM:RAM`).

---

## 2. Target Matrix & Toolchain Architecture

GBDK-2020 pairs its `lcc` compiler driver with a patched SDCC toolchain, `bankpack` auto-banking (`-autobank`, bank `255`, XL3/XL4), `png2asset`, `romusage`, `ihxcheck`, and `makebin` ([GBDK-2020 API Docs](https://gbdk.org/docs/api/), [Toolchain Guide](http://gbdk.org/docs/api/docs_toolchain.html), [Supported Consoles](http://gbdk.org/docs/api/docs_supported_consoles.html)).

| Target Port Flag         | CPU Backend | Consoles / Systems            | Notable 4.5.0–4.6.0 Highlights                                                                                                                                                                  |
| :----------------------- | :---------- | :---------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-msm83:gb`              | Sharp SM83  | Game Boy, Game Boy Color      | Dynamic `_HRAM` `SFR` (`ldh`), `zx0_decompress()`, faster `get_bkg_xy_addr()` / `get_win_xy_addr()` & banked calls, MBC3 RTC & MBC7 accelerometer examples, `EMU_printf()` 16-bit varargs shift |
| `-msm83:ap`              | Sharp SM83  | Analogue Pocket               | Shares SM83 HRAM `SFR`, `zx0_decompress()`, banked-call speedups, and `4.6.0` varargs/calling-convention changes                                                                                |
| `-msm83:duck`            | Sharp SM83  | Mega Duck / Cougar Boy        | Shares SM83 runtime improvements + new MegaDuck Laptop examples (keyboard, RTC, speech)                                                                                                         |
| `-mz80:sms` / `-mz80:gg` | Zilog Z80   | Sega Master System, Game Gear | `dataseg` pragma, `zx0_decompress()`, fixed `set_tile_submap()` / `set_tile_submap_compat()` parameter order, `4.6.0` varargs integer-promotion shift                                           |
| `-mz80:msxdos`           | Zilog Z80   | MSX-DOS (partial support)     | Shares Z80 patched SDCC backend & `dataseg` pragma                                                                                                                                              |
| `-mmos6502:nes`          | MOS 6502    | Nintendo Entertainment System | Fixed `fill_bkg_rect()` screen-edge wrap, `romusage -p:NES1` support, patched SDCC banking alignment                                                                                            |

---

## 3. GBDK-2020 4.5.0 (December 2025): HRAM `SFR`, `zx0_decompress`, & Asset Hygiene

Anchored on patched SDCC ~`4.5.0` r15267 (`sdcc-patched-gbdk-4.5.0`, Dec 21, 2025; [SDCC Releases](https://github.com/gbdk-2020/gbdk-2020-sdcc/releases), [GBDK Releases](https://gbdk.org/docs/api/docs_releases.html), [Migrating Versions](https://gbdk.org/docs/api/docs_migrating_versions.html)):

### 3.1 Dynamic HRAM Allocation via `SFR` and `ldh`

- Upstream added a `dataseg` pragma for `z80`/`sm83` and switched `sm83` `sfr` export into `_HRAM` (instead of `RSEG`).
- Declaring `SFR my_hram_variable;` now dynamically allocates volatile 8-bit state in High RAM (`$FF80–$FFFE`), letting SDCC emit shorter, faster `ldh` instructions without manually hardcoding fixed HRAM addresses that collide with library or OAM DMA routines.
- **Architectural takeaway**: Exposing zero-page / high-RAM placement as a linker-managed segment (`_HRAM`) rather than hardcoded absolute addresses eliminates fragile memory-map collisions across reusable libraries.

### 3.2 Built-In `zx0_decompress()` & Runtime Cleanup

- Added `zx0_decompress()` for `sm83` and `z80` targets, giving C and assembly games a standard, small-footprint LZ77-family asset decompressor for tilemaps and compressed banks without hand-wiring external decoders.
- Improved `get_bkg_xy_addr()`, `get_win_xy_addr()`, and banked-call performance on GB, Analogue Pocket, and Mega Duck.
- Aligned `NULL` in `types.h` with `stddef.h`, fixed `%` escaping in `printf()`/`sprintf()`, and removed the broken `FAST_DIV8` macro and legacy `___sdcc_bcall` trampoline.
- Cross-console correctness fixes: repaired `set_tile_submap()` / `set_tile_submap_compat()` parameter ordering on SMS/Game Gear and fixed `fill_bkg_rect()` screen-edge wraparound on NES.

### 3.3 `png2asset`, `romusage`, & Hardware Examples

- **`png2asset`**: Added `-use_metafile` (reads per-asset `<inputfile>.meta` conversion flags), binary palette export when using `-bin`, and privacy-stripped conversion-argument logging in generated `.c`/`.h` headers (stripping local filesystem paths so committed source files do not leak developer usernames).
- **`romusage`**: Added `-p:NES1` (NES bank/ROM layout inspection), `-b:HEXVAL`, and `-nMEM:RAM` reporting options.
- **Hardware examples**: Added reference examples for **MBC3 RTC**, **MBC7 accelerometer**, and **MegaDuck Laptop** peripherals (keyboard, RTC, and speech hardware).

---

## 4. GBDK-2020 4.6.0 (November 2026 — 30th Anniversary): SDCC 4.6.0 ABI Shift

Released in November 2026 to mark GBDK's 30th anniversary (patched SDCC `sdcc-patched-gbdk-4.6.0` r16705 tagged Nov 11, 2026; manual built Nov 22, 2026; [SDCC Releases](https://github.com/gbdk-2020/gbdk-2020-sdcc/releases), [Migrating Versions](https://gbdk.org/docs/api/docs_migrating_versions.html), [GBDK Releases](https://gbdk.org/docs/api/docs_releases.html)):

### 4.1 Patched SDCC 4.6.0 (r16705 + Commit `16777`) & Signed Toolchains

- Upgrades the bundled compiler to patched SDCC ~`4.6.0` r16705 and backports SDCC commit `16777` (fixing signed `bool` indexing miscompilation).
- Ships GPG-signed prebuilt compiler tarballs for **Linux x64/arm64**, **macOS x64/arm64**, and **Win32/Win64**—critical for reproducible CI and Nix derivations.

### 4.2 Breaking Varargs Integer Promotion on `sm83` & `z80`

- SDCC `4.6.0` no longer permits explicit casts to suppress standard C default argument promotions in variadic (`va_args`) calls on `sm83` and `z80` (GB, AP, Duck, SMS, GG).
- While GBDK's own `printf()` was updated to match standard 16-bit promotion rules, **`EMU_printf()` communicates with a fixed emulator debug ABI** that expects unpromoted 8-bit values on the stack/interface. Consequently, **8-bit format types are no longer supported in `EMU_printf()`**—existing projects must migrate `EMU_printf()` calls to 16-bit format specifiers (`%d`/`%u`/`%x` with 16-bit values rather than 8-bit `%hd`/`%hhu` assumptions).

### 4.3 `__sdcccall(1)` Migration & Legacy Symbol Removals

- Migrated console text functions `gotoxy()`, `posx()`, `posy()`, `setchar()`, and `putchar()` from legacy `__sdcccall(0)` to register-based `__sdcccall(1)`. Hand-written assembly wrappers calling these symbols directly must update their register/stack marshaling.
- Renamed hardware sprite flip flags `HARDWARE_SPRITE_CAN_FLIP_X` / `HARDWARE_SPRITE_CAN_FLIP_Y` → `OAMF_XFLIP` / `OAMF_YFLIP`.
- Removed `.memset_simple` and `.memcpy_simple` from `crt0` and removed obsolete `EMU_profiler_message()`.

---

## 5. Distro Packaging & Reproducibility Friction

Downstream packaging reports (for example, Arch AUR [`gbdk-2020`](https://aur.archlinux.org/packages/gbdk-2020) comments from Jan 2026) highlight a recurring hazard when builders swap the bundled `gbdk-2020-sdcc` compiler for a system-installed mainline `sdcc`:

- `lcc -debug` fails on unpatched mainline SDCC because the missing `crt0.lst` diagnostic is not patched out.
- NES and SMS banking behavior diverges unless compiled with the exact `gbdk-2020-sdcc` patchset (`sdcc-patched-gbdk-4.5.0` or `sdcc-patched-gbdk-4.6.0`).

For Nix flakes and hermetic CI pipelines, GBDK-2020 must be packaged as a **coupled toolchain pair** (pinned `gbdk-2020` tag + its matching GPG-verified `gbdk-2020-sdcc` tarball or patched source derivation), never dynamically linked against `pkgs.sdcc`.

---

## 6. Comparative Context & Sibling Toolchains

- **GBDK-2020 `4.4` Baseline & GB Studio**: See [`gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md`](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md) and [`gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md`](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md) for how visual Game Boy engines wrap GBDK/SDCC and `png2asset`-style pipelines.
- **Game Boy Emulator ABI & BESS**: See [`sameboy-10-to-105-2025-2026-bess-portable-savestates-lib-c-abi-band-limited-audio-and-expat-license-boundary-vs-mgba-and-mesence-for-roc-arcade-2026.md`](./sameboy-10-to-105-2025-2026-bess-portable-savestates-lib-c-abi-band-limited-audio-and-expat-license-boundary-vs-mgba-and-mesence-for-roc-arcade-2026.md) — illustrates why fixed emulator debug/savestate ABIs (like `EMU_printf()` vs. BESS) must version explicitly when host or target compilers change calling conventions.
- **Z80 & 6502 Alternatives**: Compare GBDK-2020's multi-console C abstraction against console-native Z80 (`devkitSMS` in [`sega-master-system-mark-iii-and-game-gear-1985-1991-architecture-z80a-vdp-315-5124-315-5378-sn76489-ym2413-fm-devkitsms-sdcc-mister-fpga-and-roc-arcade-lessons-2026.md`](./sega-master-system-mark-iii-and-game-gear-1985-1991-architecture-z80a-vdp-315-5124-315-5378-sn76489-ym2413-fm-devkitsms-sdcc-mister-fpga-and-roc-arcade-lessons-2026.md)) and modern LLVM-backed 6502 (`llvm-mos` in [`llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md`](./llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md)).
- **16-Bit & 32-Bit Homebrew Patterns**: Contrast GBDK's `_HRAM` `SFR` + `zx0_decompress()` + `bankpack` constraints with 16-bit (`PVSnesLib` / `SGDK` in [`snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md`](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)), GBA (`Butano` in [`butano-modern-cpp20-gba-homebrew-engine-zero-heap-pools-fixed-point-hdma-and-mgba-workflow-for-roc-arcade-2026.md`](./butano-modern-cpp20-gba-homebrew-engine-zero-heap-pools-fixed-point-hdma-and-mgba-workflow-for-roc-arcade-2026.md)), and modern microcontroller handhelds (`32blit` in [`32blit-sdk-stm32h750-picosystem-rp2040-and-rp2350-catapult-2025-2026-dual-rate-100hz-50fps-hal-qspi-xip-emscripten-wasm-and-roc-arcade-lessons-2026.md`](./32blit-sdk-stm32h750-picosystem-rp2040-and-rp2350-catapult-2025-2026-dual-rate-100hz-50fps-hal-qspi-xip-emscripten-wasm-and-roc-arcade-lessons-2026.md)).

---

## 7. Actionable Lessons for ROC Arcade (`#28437`) & `developing-today/code`

1. **Avoid Variadic (`va_args`) Host/Emulator Debug ABIs**: The `4.6.0` `EMU_printf()` breakage proves that C variadic promotion rules are a fragile boundary between guest code and a fixed host/emulator trap. ROC Arcade host-to-guest debug logging and profiling traps should use **explicitly typed, fixed-width struct/register records** (e.g., `(u32 tag, u32 a, u32 b)` or length-prefixed UTF-8 slices), never C varargs.
2. **Pin Coupled Patched Compiler + SDK Derivations in Nix**: Any retro homebrew target in `developing-today/code` (GBDK-2020, `devkitSMS`, `PVSnesLib`) should verify GPG-signed upstream `gbdk-2020-sdcc` tarballs and reject unpatched system `sdcc` substitution so `-debug` and banking checks stay deterministic.
3. **Adopt Privacy-Safe, Sidecar-Driven Asset Pipelines**: `png2asset`'s `-use_metafile` (`<inputfile>.meta`) and path-stripping in emitted headers are clean patterns for ROC Arcade's asset compilers—store per-asset build metadata in checked-in sidecar files and strip absolute/user paths before emitting generated code so builds are bit-for-bit reproducible and leak-free.
4. **Expose Fast-RAM Segments Declaratively**: Mirroring GBDK `4.5.0`'s `_HRAM` `SFR` model, constrained-memory arcade targets should allocate hot per-frame state via declarative linker segments rather than manual address tables, paired with automated ROM/RAM budget gates modeled on `romusage -p:NES1 -nMEM:RAM`.

---

## 8. Primary Sources

- GBDK-2020 Repository: <https://github.com/gbdk-2020/gbdk-2020>
- GBDK-2020 Patched SDCC Releases (`sdcc-patched-gbdk-4.5.0`, `sdcc-patched-gbdk-4.6.0`): <https://github.com/gbdk-2020/gbdk-2020-sdcc/releases>
- GBDK-2020 API Documentation: <https://gbdk.org/docs/api/>
- GBDK-2020 Release Notes: <https://gbdk.org/docs/api/docs_releases.html>
- GBDK-2020 Migrating Versions Guide: <https://gbdk.org/docs/api/docs_migrating_versions.html>
- GBDK-2020 Supported Consoles: <http://gbdk.org/docs/api/docs_supported_consoles.html>
- GBDK-2020 Toolchain Documentation: <http://gbdk.org/docs/api/docs_toolchain.html>
- Arch AUR `gbdk-2020` Packaging Notes (mainline `sdcc` incompatibility): <https://aur.archlinux.org/packages/gbdk-2020>

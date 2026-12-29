# BlocksDS `2.0`–`2.1.0` and Rust `agb` `0.22`–`0.25.0` (2025–2026): Preemptive NDS Multithreading, `GraphicsFrame` Atomic Saves, and Headless Emulator CI for ROC Arcade

- **Catalog lane**: Games & Engines (`research-library-lane1`)
- **Batch**: `research-library-lane1-b160-v1`
- **Researched**: 2026-12-28
- **Tracking references**: `Refs #20785`, `Refs #28437`
- **Status**: Living research catalog entry (2025–2026 verified baseline)

## Executive Summary

Across 2025 and 2026, modern open-source Nintendo handheld homebrew SDKs matured far beyond legacy register-poking templates into disciplined, CI-verified systems programming platforms. Two flagship ecosystems lead this shift:

1. **BlocksDS `2.0.0`–`2.1.0` (Dec 4–23, 2026)** for Nintendo DS / DSi — built on Wonderful Toolchain (**GCC 16.2.0**, **binutils 2.47**, **picolibc 1.8.12**) and migrated to Codeberg in January 2026 (`v1.17.0`) — replaced cooperative cothreads with **preemptive multithreading across both ARM9 and ARM7**, unified IRQ user stacks with debug stack canaries, relocated ITCM to `0x1FF0000` to eliminate `long_call` penalties, added a single-timer system-counter task scheduler plus completed C11 `<threads.h>` and partial POSIX `pthreads`, shipped **Headless Maxmod** with an SDL3/Emscripten WebAssembly demo and WAV regression diffing (`v1.25.0`), and automated **183 / 230 (~80%)** of its examples and tests via `blocksds_testing` (`libretro.py` + headless `melonDS DS`, `v1.24.0`).
2. **Rust `agb` `0.22.0`–`0.25.0` (May 2025 – Jul 2026)** (`thumbv4t-none-eabi`, **MPL-2.0**) for Game Boy Advance — rebuilt its entire display layer around a single-owner, commit-based **`GraphicsFrame`** API with safe **`HBlankDma`**, compile-time proc-macro asset conversion (`include_background_gfx!`, `include_aseprite!`, `include_wav!`, `yal.cc` fonts), **Serde-backed atomic multi-slot crash-safe saves** (`v0.23.0`), `embassy-agb` async support (`v0.22.6`), `xoshiro128++` RNG (`v0.25.0`), and integrated `mgba-test-runner` + `miri` unsafe-code verification. Alongside `agb`, **`GValiente/butano`** continues to anchor the modern C++20 GBA niche.

For **ROC Arcade (`#28437`)**, `id`, `Roc`, `Launchpad`, `Super`, `Fleet`, and Cloudflare/Nix builds, these two SDKs provide concrete blueprints for:

- **Frame-commit ABI design**: `agb::display::GraphicsFrame::commit()` enforces at compile time that game state updates finish before VBlank commit, preventing half-written display state and unsound DMA lifetimes.
- **Power-loss-safe cartridge persistence**: `agb-save` (`0.23.0+`) proves that checksummed, multi-slot atomic copy-on-write saves fit comfortably in tiny SRAM/Flash budgets—directly applicable to ROC Arcade cartridge save contracts.
- **Headless libretro/emulator CI & WAV audio regression**: BlocksDS's `blocksds_testing` (`libretro.py` + `melonDS DS` screenshot/log assertions) and Headless Maxmod WAV range diffing give ROC Arcade a ready-made pattern for deterministic cartridge verification in Nix/CI without GUI emulators.

## 1. BlocksDS `1.15`–`2.1.0` (2025–2026): Architecture & Evolution

BlocksDS is an actively maintained open-source Nintendo DS / DSi SDK (dual-CPU ARM946E-S + ARM7TDMI, dual 2D engines, fixed-function 3D engine, NitroFS/FatFs/NAND storage, DSWiFi, Maxmod/LibXM7 audio, and Teak DSP / DSi Xtensa Wi-Fi tooling) that supersedes legacy devkitARM/`libnds` workflows while maintaining a dedicated migration path ([BlocksDS Changelog](https://blocksds.skylyrac.net/docs/changelog/), [BlocksDS Updating Guide](https://blocksds.skylyrac.net/docs/guides/updating_guide/)).

| Release | Date | Key Verified Milestones |
| :--- | :--- | :--- |
| **`v1.15.0`–`1.15.3`** | Oct 7–17, 2025 | DSi-mode Wi-Fi driver with Open/WEP/WPA2 (`Mbed TLS 3.4.6`), IPv6/DHCPv6 in `DSWiFi` (migrated from `sgIP` to `lwIP` in `v1.14.0`), `blocksds-libcurl` package, single-piece circular IPC packet buffers |
| **`v1.17.0`** | Jan 12, 2026 | Repositories migrated to Codeberg (GitHub kept as mirror); DTCM moved to `0x2FF4000` (+~16 KiB RAM); `dlmalloc` pulled into `libnds` on ARM9 with debug heap footers while ARM7 uses smaller `nano-malloc` |
| **`v1.19.0`** | Mar 16, 2026 | Pluggable custom filesystem interface (`device_io_t` + `deviceIoAdd()`, demonstrated with `littlefs`); `dsltool` dynamic library (`dlopen()`) ARM-to-Thumb veneer generation |
| **`v1.21.0`** | Jun 16, 2026 | Initial macOS support; prototype `libath6k` and Xtensa toolchain support for custom code on DSi Wi-Fi board |
| **`v1.22.3`** | Aug 8, 2026 | Wonderful Toolchain ARM updated to **GCC 16.2.0**, **binutils 2.47**, **picolibc 1.8.12**; always-on IRQ-mode TLS guard (`__aeabi_read_tp()`) |
| **`v1.24.0`** | Sep 21, 2026 | **`blocksds_testing`** automated test suite (`libretro.py` + headless `melonDS DS`) automating **183 / 230 (~80%)** examples and tests via screenshot comparison and debug console log checks |
| **`v1.25.0`** | Nov 5, 2026 | **Headless Maxmod** (`maxmod_headless.h`) + WAV renderer + **SDL3 / Emscripten WebAssembly** demo + WAV time-range regression diff tool; MAS/MSL soundbank dictionary (`-D`) and 64-bit host portability |
| **`v2.0.0`–`2.0.2`** | Dec 4–7, 2026 | **Preemptive multithreading** across ARM9 & ARM7 replacing cooperative cothreads; full CPU context switch; thread priorities (`-128` to `127`); DTCM/ITCM/Slot-2 RAM `dlmalloc` allocators; ITCM moved from `0x1000000` to `0x1FF0000` (no `long_call` overhead); unified IRQ user stack (`2048` B default in `2.0.1`) with debug canaries; FIFO, `DSWiFi`, `Maxmod`, and `LibXM7` moved out of IRQ handlers into preemptive threads |
| **`v2.1.0`** | Dec 23, 2026 | **System counter task scheduler** multiplexing arbitrary timed callbacks onto one hardware timer (`timer 2`, with 64-bit counter on `timer 3`); completed C11 `<threads.h>` and partial POSIX `pthreads`; `comutex_acquire_timeout()`, `cosema_wait_timeout()`, `cothread_setup_time_slicing_system_counter()`; thread-safe `lwIP` IPv6/DHCP6 locking in `DSWiFi` |

### Key Architectural Trade-Offs & Failure Modes in BlocksDS `2.x`

- **Preemption vs. legacy cooperative assumptions**: Turning cooperative cothreads into preemptive threads (`v2.0.0`) cannot be disabled because `libnds` subsystems (FIFO, `DSWiFi`, `Maxmod`, `LibXM7`) now run in preemptive threads. Single-threaded apps stay compatible, but multi-threaded legacy code sharing unprotected globals or calling non-thread-safe subsystems (such as `videoGL`) from multiple threads will race unless guarded by mutexes or critical sections.
- **IRQ-context TLS hazards**: Accessing `printf()` or other thread-local storage (TLS) functions from IRQ handlers previously triggered infinite crash loops in debug exception handlers. BlocksDS resolved this by moving FIFO/Wi-Fi user callbacks into preemptive threads (`v2.0.0`), removing `printf()` from ARM7 assertion printers (`v1.24.0`), and keeping `__aeabi_read_tp()` IRQ-mode guards active even in release builds (`v1.22.3`).
- **Hardware timer ownership**: In `v2.1.0`, `timer 3` backs the 64-bit system counter and `timer 2` backs system-counter tasks (`sleep()`, `usleep()`, `DSWiFi` timeouts, `initClockIRQSystemTask()`, and optional time-slicing). Reclaiming `timer 2` or `timer 3` in user code breaks delay functions and networking.
- **Memory-map & cache discipline**: Moving ITCM to `0x1FF0000` (with an MPU guard gap before main RAM) eliminates `long_call` penalties for hot code, while `__dtcm_data_size` (default 4096 B) keeps static DTCM data below the downward-growing main stack. DMA copies require explicit data-cache management, which is why BlocksDS `v1.17.1` switched tutorial/example VRAM loads from `dmaCopy()` to `memcpy()` by default.
- **Licensing composition ([BlocksDS Licenses](https://blocksds.skylyrac.net/docs/guides/licenses/))**: `libnds` and the default ARM7 core are **Zlib**; `Maxmod` is **ISC**; `DSWiFi` and `LibXM7` are **MIT** (`lwIP` is 3-clause BSD; `Mbed TLS` is dual **Apache-2.0 OR GPL-2.0-or-later**); and **`crts` is MPL-2.0** (requiring source-form notice for covered CRT files in binary distributions). Note that `DSWiFi` entropy relies on event-collected `xorshift32` rather than a hardware CSPRNG, so BlocksDS explicitly warns against security-critical TLS deployments.

## 2. Rust `agb` `0.22`–`0.25.0` (2025–2026): Safe `no_std` GBA Architecture

[`agbrs/agb`](https://github.com/agbrs/agb) ([Releases](https://github.com/agbrs/agb/releases), [`agb::display` Docs.rs](https://docs.rs/agb/latest/agb/display/index.html)) is a 100%-documented, **MPL-2.0**-licensed Rust crate ecosystem (`agb`, `agb-fixnum`, `agb-hashmap`, `agb-image-converter`, `agb-sound-converter`, `agb-save`, `agb-tracker`, `agb-gbafix`) targeting `thumbv4t-none-eabi` with `core` + `alloc` and custom IWRAM/EWRAM allocators.

| Release | Date | Key Verified Milestones |
| :--- | :--- | :--- |
| **`v0.22.0`** | May 31, 2025 | Major `agb::display` rewrite around **`GraphicsFrame`** (`gfx.frame()` → `.show(&mut frame)` → `frame.commit()`); safe **`HBlankDma`**; `Rgb15`/`Rgb` color types; Rust 2024 `#[agb::entry]`; unified `Layout` + `ObjectFontRenderer`/`BackgroundFontRenderer`; removed unsound bitmap modes and raw unsafe palette setters; LUT + linear-interp `sin`/`cos` for `Num<I, N>`; interactive browser-runnable examples |
| **`v0.22.1`–`0.22.6`** | Jun–Oct 2025 | ~10% mixer speedup for mono tracker audio (`<= 1.5x` speed); `InfiniteScrolledMap::partial_update_status()`; `const` `HashMap::new()`/`HashSet::new()`; **`embassy` feature** (`v0.22.6`, Oct 29, 2025) enabling `embassy-agb` async Rust on GBA |
| **`v0.23.0`–`0.23.1`** | Feb 7, 2026 | **Serde-based atomic multi-slot save API (`agb-save`)** with automatic checksumming, slot-isolated corruption containment, and power-loss-safe atomic commits; Joybus Multiboot entrypoint; `ButtonController::update_with_state()` for unit tests; `DynamicTile256` & `blit_16_colour`; per-file sprite slicing in `include_aseprite!`; `const` `num!` macro; Everdrive GBA Quick Boot fix |
| **`v0.24.0`** | Jun 10, 2026 | Direct `yal.cc` JSON+PNG/Aseprite font import; `GraphicsFrame`-synchronized palette swaps; `Object::set_palette` / `SpriteVram::with_palette` without duplicating VRAM tiles; `.gif`/`.png`/`.bmp` support in `include_aseprite!`; Mesen debug symbol fix |
| **`v0.25.0`** | Jul 22, 2026 | `swap_tiles` on `RegularBackground` and `AffineBackground`; corrected **`xoshiro128++`** RNG implementation (allowing zero seeds); reduced palette duplication in `include_background_gfx!`; kerning and trig edge-case fixes |

### Key Architectural Trade-Offs & Failure Modes in `agb`

- **Compile-time frame & asset safety**: `GraphicsFrame::commit(self)` consumes the frame token, waits for VBlank, and commits OAM, tiled backgrounds, blending, windows, and `HBlankDma` atomically. Meanwhile, [`include_background_gfx!`](https://docs.rs/agb/latest/agb/macro.include_background_gfx.html) packs 16-color (up to 16 palettes) or 256-color tiles from `.aseprite`/`.png`/`.bmp` at compile time—failing the build if palette budgets overflow rather than corrupting tiles silently at runtime.
- **Nightly toolchain & soundness discipline**: `agb` tracks Rust nightly (`build-std` for `thumbv4t-none-eabi`), which occasionally surfaces upstream nightly regressions (fixed in `v0.22.3` and `v0.22.5`). To keep `unsafe` hardware wrappers sound, `agb` runs `miri` on unsafe abstractions and `mgba-test-runner` for on-emulator unit tests—and deliberately removed bitmap display modes in `v0.22.0` when they proved accidentally unsound.
- **C++20 GBA peer (`GValiente/butano`)**: For teams preferring stable C++20 over Rust nightly on GBA, [`GValiente/butano`](https://github.com/topics/gba) remains actively maintained (updated December 2026) and provides a high-level C++20 abstraction over GBA sprites, backgrounds, affine transforms, and Maxmod audio—trading Rust's borrow-checked frame/DMA ownership for stable GCC/devkitARM/Wonderful Toolchain ergonomics.

## 3. Comparative Summary: BlocksDS `2.1` vs. Rust `agb 0.25` vs. Retro SDK Peers

| Dimension | BlocksDS `2.1.0` (NDS / DSi) | Rust `agb 0.25.0` (GBA) |
| :--- | :--- | :--- |
| **Target Silicon** | Dual-CPU ARM946E-S + ARM7TDMI, dual 2D + 3D GPU | Single ARM7TDMI (`thumbv4t-none-eabi`), 2D tiled PPU |
| **Language & Toolchain** | C23/C++23 via Wonderful Toolchain (GCC 16.2.0, picolibc 1.8.12) | Rust 2024 `no_std` + `alloc` (nightly + `lld`) |
| **Concurrency Model** | Preemptive priority threads (ARM9 & ARM7), C11/POSIX threads, single-timer task scheduler | Single-threaded frame loop or optional `embassy-agb` cooperative async |
| **Display & DMA Safety** | Explicit `libnds` C APIs, `memcpy()` VRAM defaults, debug stack/heap canaries | Type-enforced `GraphicsFrame::commit(self)` + safe `HBlankDma` |
| **Asset Pipeline** | External CLI tools (`grit`, `ptexconv`, `SuperFamiconv`, `mmutil`) | Rust proc-macros (`include_background_gfx!`, `include_aseprite!`, `include_wav!`) |
| **Persistence** | FatFs R0.16p2 / NitroFS / custom `device_io_t` (`littlefs`) | `agb-save` Serde atomic multi-slot checksummed saves |
| **Automated CI / Testing** | `blocksds_testing` (`libretro.py` + headless `melonDS DS`, 183/230 automated) + Headless Maxmod WAV diffs | `mgba-test-runner` headless unit tests + `miri` unsafe checks |
| **Core License Boundary** | Zlib (`libnds`), ISC (`Maxmod`), MIT (`DSWiFi`), **MPL-2.0 (`crts`)** | **MPL-2.0** (`agb` & subcrates), zlib-style (`agbabi` subset), CC0 (template) |

## 4. Cross-Platform, Wasm, Android & Nix Implications

- **Headless audio & Wasm preview**: BlocksDS `v1.25.0`'s Headless Maxmod (`maxmod_headless.h`) compiling cleanly with SDL3 and Emscripten to WebAssembly—and `agb`'s browser-editable live examples—demonstrate that retro cartridge SDKs increasingly ship a **Wasm/host preview target** alongside bare-metal ROMs so developers can iterate and verify audio/visuals in browser CI.
- **Deterministic headless emulator CI under Nix**: Running `melonDS DS` via `libretro.py` (BlocksDS) or `mgba-test-runner` (`agb`) in headless mode avoids X11/Wayland/GPU dependencies, making both patterns straightforward to wrap as pure Nix check derivations or Cloudflare/GitHub Actions artifacts.
- **License hygiene for `id` / ROC Arcade**: Both `BlocksDS` (`crts`) and `agb` use **MPL-2.0** (file-level weak copyleft). Studying their ABI patterns or running them as external SDKs is clean; any verbatim file reuse must preserve MPL-2.0 file-level source notices.

## 5. Concrete Relevance to ROC Arcade (`#28437`), `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

1. **Adopt `GraphicsFrame::commit()` semantics in the ROC Arcade host ABI**: Modeling frame submission as a single-use linear/commit token cleanly separates Roc game-logic updates from host rendering, palette swaps, and HBlank/effect commands—eliminating partial-frame state bugs across desktop, WebAssembly, and Android hosts.
2. **Adopt `agb-save`'s atomic multi-slot save contract for ROC Arcade cartridges**: A small, checksummed, copy-on-write multi-slot save format (either old slot or new slot valid on power loss, never torn) fits both local storage (`id` / Android / handhelds) and replicated cartridge save sync (`Fleet` / Cloudflare).
3. **Replicate `blocksds_testing` + Headless Maxmod WAV diffing for ROC Arcade CI**: Combine headless frame-screenshot region diffs, structured debug-log assertions (`"test passed"` / `"test failed"`), and deterministic WAV time-range regression checks to gate ROC Arcade cartridge and audio-mixer PRs without flaky GUI runners.
4. **Watch the `devkitARM` → Wonderful Toolchain + Codeberg governance lesson**: Just as `dreamcast-rs` archival showed the cost of out-of-tree compiler forks, BlocksDS's move to Wonderful Toolchain (upstream GCC 16.2.0 / binutils 2.47) and Codeberg underscores the value of keeping ROC Arcade's host/Wasm toolchains pinned to upstream Nix-reproducible releases.

## 6. Related Catalog Entries & Queued Follow-Ups

### Cross-Linked Sibling Articles
- [mGBA `0.10.5`–`0.11` (2025–2026): GBA/GB Accuracy, Savestate-in-PNG, Lua Scripting & GDB Stub](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
- [mGBA Savestate-in-PNG and Lua/GDB Harness for ROC Arcade Cartridge Testing](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)
- [melonDS `1.0`–`1.1`, `melonDS DS` libretro, and `melonDS Android 2.0` (2025–2026)](./melonds-10-to-11-melonds-ds-libretro-and-melonds-android-20-2025-2026-multi-instance-core-compute-renderer-dsi-dsp-hle-and-dual-screen-lessons-for-roc-arcade-2026.md)
- [GBDK-2020 `4.4`, SDCC, RGBDS, and GB Studio Homebrew Toolchains (2026)](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
- [KallistiOS `2.2.1`–`2.2.2`, `kos-chain` (`GCC 15.2.0`), `SH4DER-PVR`, and `dreamcast-rs` Archival (2025–2026)](./kallistios-222-kos-chain-gcc15-sh4der-pvr-and-dreamcast-rs-archival-2025-2026-sh4-powervr2-dma-and-retro-sdk-lessons-for-roc-arcade-2026.md)
- [WASM-4 and Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)

### Newly Queued Follow-Up Topics
- **`GValiente/butano` & `Wonderful Toolchain` deep dive**: Compare C++20 `Butano` asset pipelines, fixed-point math, and `wf-pacman` multi-target packaging (GBA, NDS, WonderSwan) against `agb` and `BlocksDS`.
- **`embassy-agb` & `no_std` async game loops**: Evaluate cooperative async state machines on 16.78 MHz ARM7TDMI vs. preemptive threads in `BlocksDS 2.x` for ROC Arcade scripting and cutscenes.
- **`NESFab` & `llvm-mos` (6502 LLVM backend)**: Survey modern compiled 8-bit console toolchains alongside `GBDK-2020` and `BlocksDS`.

## 7. Primary Sources & Citations

- [BlocksDS Changelog (`v0.1`–`v2.1.0`, updated Dec 23, 2026)](https://blocksds.skylyrac.net/docs/changelog/)
- [BlocksDS Updating Guide (`2.0.0` preemptive multithreading migration)](https://blocksds.skylyrac.net/docs/guides/updating_guide/)
- [BlocksDS Licenses Inventory](https://blocksds.skylyrac.net/docs/guides/licenses/)
- [`agbrs/agb` GitHub Repository (`MPL-2.0`)](https://github.com/agbrs/agb)
- [`agbrs/agb` GitHub Releases (`v0.22.0`–`v0.25.0`, May 2025 – Jul 2026)](https://github.com/agbrs/agb/releases)
- [`agb::display` API Documentation (`0.25.0`, Docs.rs)](https://docs.rs/agb/latest/agb/display/index.html)
- [`agb::include_background_gfx!` Macro Documentation (`0.25.0`, Docs.rs)](https://docs.rs/agb/latest/agb/macro.include_background_gfx.html)
- [GitHub `gba` Topic (`GValiente/butano` active C++20 GBA engine listing)](https://github.com/topics/gba)

# NDS4MiSTer v1.1.5 & Nintendo DS Hybrid ARM+FPGA Architecture on MiSTer DE10-Nano (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `research-library-lane1-b218-v1`
- **Status**: Completed (2026-12-31)
- **Next Refresh**: 2027-03-31
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [melonDS 1.0–1.1, melonDS DS libretro & melonDS Android 2.0 (2025–2026)](./melonds-10-to-11-melonds-ds-libretro-and-melonds-android-20-2025-2026-multi-instance-core-compute-renderer-dsi-dsp-hle-and-dual-screen-lessons-for-roc-arcade-2026.md)
  - [MiSTer PICO-8 Hybrid FPGA Core (2026)](./mister-pico-8-hybrid-fpga-core-2026-zepto8-arm-hps-native-256x224-crt-ddr3-dcfifo-audio-inp-replay-and-ci-manifest-guardrails-for-roc-arcade-2026.md)
  - [BlocksDS 2.1 & Rust `agb` 0.25 (2025–2026)](./blocksds-21-and-rust-agb-025-2025-2026-preemptive-nds-multithreading-graphicsframe-atomic-saves-and-headless-emulator-ci-for-roc-arcade-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [SuperStation One & MiSTer Pi Cyclone V Hardware Cost Curve (2026)](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
  - [ES-DE 3.3–3.50 Dual-Screen Companion & Android Licensing](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)

---

## 1. Executive Summary

For years, the Nintendo DS (`NTR-001`, 2004) was widely treated as beyond the Cyclone V SE (`5CSEBA6U23I7`, 110K LEs, limited BRAM) budget of the MiSTer DE10-Nano for a pure-FPGA core—particularly because its dual-CPU (`ARM946E-S` + `ARM7TDMI`) + dual-2D + 3D geometry/rasterization pipeline requires high internal memory bandwidth and substantial block RAM for `656 KB` of banked VRAM, double-buffered vertex/polygon RAM, and texture/palette caches. In August–December 2026, [`SplashDev88/NDS4MiSTer`](https://github.com/SplashDev88/NDS4MiSTer) (GPL-3.0; 58 releases reaching **`v1.1.5`** in late December 2026) broke that ceiling by adopting the **hybrid ARM HPS + FPGA** pattern pioneered on MiSTer by DreamSTer and the 2026 PICO-8 hybrid core: combining FPGA RTL (`fpga/mister_nitro_console_island`, SystemVerilog `28.1%`, VHDL `15.3%`, Verilog `2.6%`) with DE10-Nano ARM Hard Processor System (HPS) C++ (`30.7%`) and custom Linux kernel packet-input optimization (`5.15.1-MiSTer` / `6.18.38-MiSTer`).

For `developing-today/code` and the **ROC Arcade Catalog (`#28437`)**, `NDS4MiSTer` provides a concrete 2026 case study in three high-value engineering patterns: (1) **heterogeneous compute partitioning** (splitting deterministic 2D/video-timing/audio islands on FPGA fabric from heavy command/3D/CPU orchestration on an ARM Linux host), (2) **dual-screen display and touch ergonomics** across 15 kHz CRTs (single-screen + `Screen Peek`), HDMI (`720p60`/`1080p60` with `2x–5x` integer pixel grid and asymmetric `Large Main`/`Large Touch` layouts), and `DV1` Direct Video 4K scalers (RetroTINK-4K), and (3) **transparent performance telemetry** (separate `Main`, `Touch`, and `3D` submission counters plus per-release game FPS benchmarks).

---

## 2. Nintendo DS Hardware Architecture Baseline

Verified against [GBATEK](https://problemkaputt.de/gbatek.htm) ([mGBA mirror](https://mgba-emu.github.io/gbatek/)) and [OSDL NDS Hardware Documentation](https://osdl.sourceforge.net/main/documentation/misc/nintendo-DS/homebrew-guide/HomebrewForDS.html):

| Subsystem             | Original Nintendo DS (`NTR-001`) Specification                                                                                          | Why It Stresses DE10-Nano Cyclone V                                                                                            |
| :-------------------- | :-------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU (`ARM9`)** | `ARM946E-S` @ `67.027964 MHz` (`2 × 33.513982 MHz` bus clock), 32-bit RISC                                                              | High clock + tightly coupled memory (`ITCM`/`DTCM`) & cache coherence                                                          |
| **Sub CPU (`ARM7`)**  | `ARM7TDMI` @ `33.513982 MHz` (sound, Wi-Fi, touchscreen SPI, RTC, GBA compat)                                                           | Concurrent bus master with IPC FIFO & shared WRAM                                                                              |
| **Main RAM**          | `4 MB` PSRAM (16 MB on DSi)                                                                                                             | Fits easily in MiSTer 128 MB SDRAM, but arbitration with dual CPUs + DMA is tight                                              |
| **Video Memory**      | `656 KB` banked VRAM (9 banks `A`–`I`, 16/32-bit writes only; up to `512 KB` textures, max `1024×1024`)                                 | Exceeds Cyclone V internal BRAM budget when combined with CPU caches + 3D buffers                                              |
| **Displays & Timing** | Dual `256×192` TFT LCDs (18-bit RGB, 4:3, ~21 mm / ~92-line physical gap), `263` total lines, **`59.8261 Hz`** vertical refresh         | Dual independent 2D engines (`Engine A` + `Engine B`) plus 3D output routed to `BG0`                                           |
| **3D Engine**         | Fixed-point geometry + scanline rasterizer: up to **`6,144` transformed vertices** and **`2,048` polygons** per frame (double-buffered) | Geometry matrix stack, clipping, W-buffering, toon/edge/fog/alpha blending exceed pure-FPGA LE/BRAM headroom alongside 2D+CPUs |
| **Audio**             | 16-channel PCM / IMA-ADPCM / PSG stereo mixer (hardware `32.768 kHz` native sample rate)                                                | Straightforward on FPGA/HPS, though slowdown causes audio hitching when frame budget slips                                     |

**Key architectural insight**: Because the Nintendo DS 3D rendering engine composites into the `256`-pixel-wide `BG0` layer of 2D Engine A (and can be captured via Display Capture into VRAM for dual-screen 3D tricks like _Golden Sun: Dark Dawn_), the boundary between 3D command submission, 3D rasterization, and 2D scanline composition is a natural—yet bandwidth-sensitive—seam for a hybrid ARM+FPGA split.

---

## 3. NDS4MiSTer Architecture & 2026 Evolution (`v1.0.4` → `v1.1.5`)

### 3.1 Origin & Hybrid Partitioning

In August 2026, community discussion on [r/MiSTerFPGA (`Preview Hybrid Nintendo DS Core Available`)](https://www.reddit.com/r/MiSTerFPGA/comments/1vkg1r9/preview_hybrid_nintendo_ds_core_available/) documented a turning point: pure-FPGA 2D/audio work merged with developer **Splash**'s (`SplashDev88`) hybrid 3D pipeline, followed in October 2026 by full dual-screen support ([r/MiSTerFPGA](https://www.reddit.com/r/MiSTerFPGA/comments/1xbsuaj/nintendo_ds_core_now_supports_dual_screens/)).

Verified from [`SplashDev88/NDS4MiSTer`](https://github.com/SplashDev88/NDS4MiSTer) (`v1.1.5`, GPL-3.0, 1,007 commits, 58 releases):

- **Launch & Lifecycle Model**: Unlike standard MiSTer `_Console/*.rbf` cores, `NDS4MiSTer` is launched via `Scripts → NDS.sh` (similar to DreamSTer). It temporarily takes over from the standard MiSTer menu daemon, loads its companion RTL bitstream (`fpga/mister_nitro_console_island`) plus hidden `Scripts/.NDS/` runtime assets, and hands control back on `System → Reboot`.
- **Hardware & Kernel Requirements**: Requires a MiSTer DE10-Nano with **`128 MB` SDRAM** and **MiSTer Linux `5.15.1-MiSTer` or `6.18.38-MiSTer`** to load the bundled ARM **packet-input kernel module** (`kernel/`), which accelerates HPS↔FPGA command/input transport.
- **No Proprietary BIOS Required**: Ships with open BIOS replacement support (crediting Gilead Kutnick's FreeBIOS and the melonDS team) for direct `.nds` booting; optional real DS firmware boot (`bios7.bin` `16,384 B` CRC32 `1280F0D5`, `bios9.bin` `4,096 B` CRC32 `2AB23573`, `firmware.bin` `262,144 B`) is experimental and cannot launch games directly from the firmware menu.
- **Distribution**: Integrated directly into MiSTer's `Update All` / Downloader (`Other Cores → Hybrid Cores → NDS4MiSTer`) since `v1.0.6`–`v1.0.9`.

### 3.2 Verified Performance Trajectory (`v1.0.5` → `v1.1.5`)

Upstream release notes ([`SplashDev88/NDS4MiSTer/releases`](https://github.com/SplashDev88/NDS4MiSTer/releases)) publish concrete per-title FPS measurements showing rapid optimization of ARM→FPGA 3D command submission, indexed quad acceleration, movie decoder offload, and ARM9 cache coherence:

| Title                                          | Earlier Measured FPS                  | Updated Measured FPS                                           | Release & Notes                                   |
| :--------------------------------------------- | :------------------------------------ | :------------------------------------------------------------- | :------------------------------------------------ |
| _Castlevania: Dawn of Sorrow_                  | `27 FPS`                              | `52 FPS` → smoother in `v1.1.5`                                | `v1.0.5`, `v1.1.5` (Frankenstein lightning fixes) |
| _Castlevania: Portrait of Ruin_                | `53.41 FPS`                           | **`59.66 FPS`**                                                | `v1.0.6` (near-native `59.83 Hz`)                 |
| _Castlevania: Order of Ecclesia_               | `56.25 FPS`                           | **`59.66 FPS`**                                                | `v1.0.6`                                          |
| _New Super Mario Bros._                        | `35.92 FPS` (`v1.0.6`) → `40 FPS`     | **`59 FPS`** (`v1.1.0`) → smoother maps/transitions (`v1.1.5`) | `v1.0.6`, `v1.1.0`, `v1.1.3`, `v1.1.5`            |
| _Lunar Knights_                                | `32.64 FPS`                           | **`55.22 FPS`**                                                | `v1.0.8`                                          |
| _SMT: Strange Journey_                         | `23.45 FPS`                           | **`41.10 FPS`**                                                | `v1.0.8`                                          |
| _Aliens: Infestation_                          | `22 FPS`                              | **`48 FPS`**                                                   | `v1.0.9`                                          |
| _Batman: The Brave and the Bold_               | `9 FPS`                               | **`28 FPS`**                                                   | `v1.0.9` (colored/translucent indexed quad accel) |
| _Pokémon Diamond / Pearl / Platinum / HG / SS_ | Sub-native                            | **Native speed**                                               | `v1.1.1` / `v1.1.3`                               |
| _Pokémon Black / White / B2 / W2_              | `29.79 FPS` (Bianca battle, `v1.0.6`) | **Near-native speed** (minor 3D intro slowdown)                | `v1.1.1`                                          |
| _Dragon Quest V_ / _Infinite Space_            | `16 FPS`                              | `27 FPS`                                                       | `v1.1.0`                                          |
| _Mario Kart DS_                                | `21.00 FPS` (`v1.0.6`)                | Modest speedups (`v1.1.1`, `v1.1.2`, `v1.1.5`)                 | Still heavy 3D-bound                              |
| _COP: The Recruit_ / _Dragon Quest IV_         | `4` / `8 FPS`                         | `11` / `10 FPS`                                                | `v1.0.5` / `v1.1.0` (heavy 3D ceiling)            |

**Distinguishing verified facts vs. limitations**:

- **Verified**: 2D-heavy and light-to-moderate 3D DS titles (_Castlevania_ trilogy, _New Super Mario Bros._, Gen 4–5 _Pokémon_, _Lunar Knights_, _Aliens: Infestation_) reach native or near-native speed on DE10-Nano by `v1.1.5`, with **47 titles** receiving targeted game-specific optimizations.
- **Verified limitations**: Full speed is explicitly not guaranteed; heavy 3D titles (_Mario Kart DS_, _Dragon Quest IX_, _COP: The Recruit_) still drop frames and hitch audio; **Wi-Fi / local wireless / Download Play, GBA Slot-2 accessories, and DSi mode are not implemented**; microphone support is blow-only (no real voice capture); save states are experimental (`v1.1.1+`) and older NSMB save states must be bypassed via in-game saves after `v1.1.5` optimizations.

### 3.3 Dual-Screen Video Output, CRT 240p & DV1 Scaler Ergonomics

`NDS4MiSTer` sets a high bar for multi-target display engineering on a single core:

- **HDMI (`direct_video=0`)**: Supports `720p60` (`video_mode=0`) and `1080p60` (`video_mode=8`) with optional `2x–5x` integer **Pixel Grid** (`Off`, `Light`, `Medium`, `Strong`, added in `v1.0.4`). Offers six digital layouts: `Top/bottom` (default), `Side-by-side`, **`Large Main`** (`512×384` left + native `256×192` vertically centered right; scales to `1024×768` + `512×384` at `1080p` integer), **`Large Touch`**, `Main`, and `Touch`, plus `0–24 px` configurable screen gap and `90 CW` / `90 CCW` rotation with independent **Touch Rotation** for book-style games (_Brain Age_, _Hotel Dusk_).
- **15 kHz CRT (`direct_video=1`, `Direct Video Target → CRT`)**: Outputs native **`240p` at `~59.64 Hz`** (no 50 Hz PAL mode; dual-screen layouts disabled on 15 kHz CRTs). Users select `Main` or `Touch` and hold a dedicated **`Screen Peek`** button (`F10` or mapped controller button) to glance at the secondary screen—an ergonomic solution for map-on-bottom titles like _Castlevania_.
- **4K Scalers (`direct_video=1`, `Direct Video Target → Scaler`)**: Unlocks full dual-screen layouts over `DV1` Direct Video into scalers such as the **RetroTINK-4K** (`1:1 Sq. Pixel` mode, with bundled `NDS4MiSTer_RetroTINK4K_MrMoro_Profiles.zip` profiles `NDS Default` and `NDS Rotate`). Splitters are discouraged because they can break `DV1` lock.
- **Detailed FPS Telemetry (`v1.1.3`)**: Distinguishes `Main`, `Touch`, and `3D` scene submission rates (e.g., `Main 60 Touch 30 3D 30`) so testers can separate 2D animation cadence from 3D submission bottlenecks.

---

## 4. Comparison: NDS4MiSTer (`v1.1.5`) vs. melonDS (`v1.1` / `blackmagic3` 2026)

| Dimension                           | `NDS4MiSTer` (`v1.1.5`, Dec 2026)                                                                | `melonDS` (`v1.1` Nov 2025 + `blackmagic3` Jan 2026)                                                                                                                      |
| :---------------------------------- | :----------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Execution Model**                 | Hybrid ARM HPS (C++ + kernel packet module) + Cyclone V FPGA RTL (`mister_nitro_console_island`) | Software emulator (C++, ARM/x64 JIT with `W^X` / PaX MPROTECT, multi-instance core)                                                                                       |
| **3D Rendering**                    | Native `1×` (`256×192`), FPGA+HPS command pipeline; `3D Anti-aliasing` defaults `Off` for speed  | Software 3D + OpenGL + **OpenGL Compute Shader renderer** (tile size scaling in `1.1`; unified `blackmagic3` hi-res Display Capture & mosaic refactor in Jan 2026)        |
| **DSi & Peripherals**               | DS mode only; no Wi-Fi, no GBA Slot-2, no DSi, blow-only mic                                     | Full DSi mode with **DSP HLE** (3 ucode classes, LLE fallback), DSi mic, `48 kHz` blip-buf audio, LAN multiplayer, Slot-2 (Rumble, Motion Pak, Solar Sensor, Guitar Grip) |
| **CRT / Low-Latency Output**        | First-class 15 kHz `240p` (`~59.64 Hz`) & `DV1` Direct Video (`RetroTINK-4K`)                    | Standard desktop/Android/libretro (`JesseTG/melonds-ds`) HDMI/display pipeline                                                                                            |
| **Save Format**                     | Raw `.sav` only (supports verified zero-padded oversized saves; no `.dsv`)                       | Raw `.sav` + save states + per-instance multiplayer firmware                                                                                                              |
| **Cross-Platform / Wasm / Android** | Locked to MiSTer DE10-Nano Cyclone V + MiSTer Linux (`5.15.1`/`6.18.38`)                         | Windows (`x64`/`arm64`), Linux, macOS Universal, FreeBSD/NetBSD/OpenBSD, Android, libretro                                                                                |

---

## 5. Concrete Relevance & Actionable Ideas for `developing-today/code` & ROC Arcade (`#28437`)

1. **Asymmetric Dual-Screen Layout & `Screen Peek` UX for ROC Arcade**: For any dual-screen or companion-HUD game in `doc/roc-arcade-program/` (or mobile/desktop `id` + `super` companion views), adopt `NDS4MiSTer`'s exact integer-safe layout taxonomy: `Large Main` (`2×` primary + `1×` vertically centered secondary), configurable `0–24 px` bezel gap, independent `Video Rotation` vs. `Touch Rotation`, and a momentary hold-to-peek (`Screen Peek`) binding for single-screen CRT/cabinet targets.
2. **Decoupled Telemetry Counters (`Main` / `Secondary` / `3D Submit`)**: `NDS4MiSTer v1.1.3`'s `Main 60 Touch 30 3D 30` overlay is a clean diagnostic pattern for ROC Arcade runtime overlays—exposing simulation tick rate, 2D HUD refresh, and 3D/effect submission cadence separately prevents misdiagnosing 30 Hz intentional updates as frame drops.
3. **Raw Save Validation Guardrail**: `NDS4MiSTer` accepts oversized `.sav` files **only** when trailing bytes are verified empty padding and rejects corrupted/incompatible extra data _before_ game boot. Applying the same pre-boot structural/padding check to ROC Arcade cartridge SRAM/save blobs avoids silent save corruption.
4. **Hybrid FPGA vs. Software Emulation Boundary**: On Cyclone V hardware (MiSTer Pi / SuperStation One), pure-FPGA preservation hits a practical transistor/BRAM wall around 2004 dual-CPU 3D handhelds. For ROC Arcade targets, keep FPGA-portable game specs within single-pipeline 2D/tile/sprite budgets (or treat ARM HPS + FPGA hybrid cores as a distinct tier with explicit kernel-ABI coupling to MiSTer Linux `5.15`/`6.18`).

---

## 6. Primary Citations & Sources

- [SplashDev88/NDS4MiSTer GitHub Repository (`v1.1.5`, README & Architecture)](https://github.com/SplashDev88/NDS4MiSTer)
- [SplashDev88/NDS4MiSTer Releases (`v1.0.4`–`v1.1.5` Benchmarks & Changelogs)](https://github.com/SplashDev88/NDS4MiSTer/releases)
- [GBATEK — Nintendo DS Technical Specifications (`problemkaputt.de`)](https://problemkaputt.de/gbatek.htm) and [mGBA GBATEK Mirror](https://mgba-emu.github.io/gbatek/)
- [OSDL Nintendo DS Hardware & Homebrew Guide (`656 KB` VRAM, `2048` Polygons)](https://osdl.sourceforge.net/main/documentation/misc/nintendo-DS/homebrew-guide/HomebrewForDS.html)
- [r/MiSTerFPGA — Preview Hybrid Nintendo DS Core Available (Aug 10, 2026)](https://www.reddit.com/r/MiSTerFPGA/comments/1vkg1r9/preview_hybrid_nintendo_ds_core_available/)
- [r/MiSTerFPGA — Nintendo DS Core Now Supports Dual Screens (Oct 21, 2026)](https://www.reddit.com/r/MiSTerFPGA/comments/1xbsuaj/nintendo_ds_core_now_supports_dual_screens/)
- [melonDS GitHub Releases (`v1.1`, Nov 18, 2025)](https://github.com/melonDS-emu/melonDS/releases)
- [melonDS 1.1 Release Announcement & `blackmagic3` Renderer Devlogs (Nov 2025 – Jan 2026)](https://melonds.kuribo64.net/?p=3)
- [JesseTG/melonds-ds libretro Releases](https://github.com/JesseTG/melonds-ds/releases)

# SGDK `2.11` (`XGM2`, `rescomp`) and 240p Test Suite / MDFourier (2026): Hardware Display, Audio, and Latency Calibration Contracts for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b083`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/` CRT/HDR shader & audio-latency verification, built-in diagnostic calibration cartridges, and reproducible retro build pipelines
- **Related catalog notes**:
  - [RetroArch `1.22.2` vCRT Slang Shaders and HDR CRT Emulation (2026)](./retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
  - [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency and Cycle Accuracy (2026)](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [GBDK-2020 `4.4`, SDCC, RGBDS, and GB Studio Homebrew Toolchains (2026)](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
  - [ROC Arcade Run-Ahead and Frame-Delay Low-Latency Host Spec](./roc-arcade-run-ahead-and-frame-delay-low-latency-host-spec.md)

## Executive Summary

Pairing **SGDK `2.11`** (the flagship open-source C SDK for the Sega Mega Drive / Genesis) with **Artemio Urbina's 240p Test Suite** and **MDFourier** reveals two complementary engineering blueprints for ROC Arcade (`#28437`):

1. **SGDK `2.11` (`Stephane-D/SGDK`, Apr 2025) — Deterministic Asset Pipeline & Dual-CPU Audio Offload**: Compiles C code to Motorola 68000 + Z80 hardware via reproducible official Docker images (`ghcr.io/stephane-d/sgdk`, native `arm64`/Linux without `wine32`), pairing the **`rescomp`** asset compiler (automatic VDP sprite cutting, TMX 8x8 tile priority, embedded `LZ4W` compression, per-frame animation timing arrays) with the **`XGM2`** Z80 sound driver (`xgm2tool`, PAL/NTSC tempo adaptation, half-rate PCM/DAC fixes) and standardized fixed-point math (`F16_`/`F32_`/`FF16_`/`FF32_`) ([SGDK Releases](https://github.com/Stephane-D/SGDK/releases); [SGDK Changelog](https://github.com/Stephane-D/SGDK/blob/master/changelog.txt); [SGDK Repo](https://github.com/Stephane-D/sgdk)).
2. **240p Test Suite & MDFourier (2026 Updates) — Reference Display, Timing & Audio-Signature Calibration**: Originally created on Mega Drive and now spanning 10+ consoles — including the **April 27, 2026 Nintendo 64 Release Candidate** (`6.4 MB`, Keith Raney's Monoscope) and **April 2026 Atari Jaguar `v1.3.1`** — the 240p Test Suite turns a tiny cartridge (`78–248 kB` on 8/16-bit targets; `168 kB` on Mega Drive `v1.32`) into a deterministic verifier for geometry, black levels, 60 Hz deinterlacing artifacts, scroll pacing, and input lag ([240p Test Suite on Itch.io](https://artemiourbina.itch.io/240p-test-suite); [N64 RC Devlog](https://artemiourbina.itch.io/240p-test-suite/devlog/1501968/nintendo-64-240p-test-suite-release-candidate); [Classic Console Upscaler Wiki](https://junkerhq.net/240p/)). Its companion **MDFourier** (manual updated **October 25, 2026**) pairs a console-side tone generator with host-side FFT differential analysis to quantify audio-filter accuracy, noise floor, stereo balance, and sound-chip clock drift across retail hardware, FPGA cores, and emulators ([MDFourier PDF Manual, Oct 25, 2026](https://junkerhq.net/MDFourier/files/mdfourier.pdf); [MDFourier HTML Guide](https://junkerhq.net/MDFourier/mdfourier.html)).

## Architecture & Diagnostic Pattern Matrix

| Component / Pattern | Technical Mechanism | What It Catches / Verifies | Relevance to ROC Arcade (`#28437`) |
| --- | --- | --- | --- |
| **SGDK `rescomp` (`2.11`)** | Build-time compiler for PNG, TMX, JASC `.pal`, sprite-cutting (`optLevel`), embedded `LZ4W`, per-frame `time` arrays, and `.ramprog` RAM relocation | Eliminates runtime asset-parsing overhead and enforces strict tile/palette/VRAM budgets before link time | Blueprint for ROC Arcade's ahead-of-time cartridge asset packer and deterministic fixed-point (`F16_`/`F32_`) math libraries |
| **SGDK `XGM2` Driver** | Z80-resident music/PCM driver (`xgm2tool` + `musicg`), PAL/NTSC tempo scaling, YM2612 + PSG + PCM orchestration | Prevents 68000 frame drops during heavy audio/SFX mixing; catches DAC state & loop-point bugs | Reinforces isolating ROC Arcade audio mixing on a dedicated deterministic thread/ring-buffer independent of frame logic |
| **Monoscope, Full 240p Grid & Overscan** | Pixel-exact geometry grid, aspect-ratio circles, and overscan edge markers (full 240p, not cropped 224p) | Integer-scaling errors, non-square PAR distortion (circles reveal stretch faster than squares), CRT convergence, and overscan clipping | Mandatory screen in a built-in ROC Arcade Display Calibration Cartridge for validating HDR/CRT Slang shaders and handheld aspect ratios |
| **Gray Ramp, IRE `0`/`7.5`, PLUGE & RGB** | Stepped luminance ramps, NTSC `7.5%` setup toggle, PLUGE bars, HCFR colorimeter screens (Neo Geo) | Black crush, washed-out blacks, HDR tone-mapping clipping, and color-space/gamma mismatches | Verifies ROC Arcade scRGB/HDR CRT shader brightness compensation and OLED/LCD gamma accuracy |
| **Drop Shadow, Striped Sprite & Scroll Test** | 60 Hz alternating even/odd frame flicker (`25/30 Hz` strobe) and half-cell-per-field scroll | Improper deinterlacing ("YouTube syndrome" combing/dropped frames), frame-pacing micro-stutter, and local-dimming backlight haloing | Catches Android/Wasm compositor frame drops, VSync judder, and broken BFI/CRT-beam-simulator shaders |
| **Manual Lag / Timing & Reflex Test + Stopwatch** | Visual/audio alignment cues + frame counter (`Stopwatch` notes ~1 s drift per 10 min on NES NTSC) | End-to-end input-to-photon latency and audio-video desync | Baseline human-in-the-loop latency check alongside ROC Arcade's run-ahead and frame-delay host controls |
| **MDFourier (Tone Gen + Host FFT)** | Standardized tone sweep (as small as a `4096`-byte NES ROM) compared via FFT against a reference WAV | Filter roll-off differences, aliasing, resampling artifacts, stereo balance %, noise floor, and clock-rate drift | Automated CI audio-regression gate for ROC Arcade synth/mixer backends across desktop, Wasm, and Android |

*Sources: [SGDK Releases](https://github.com/Stephane-D/SGDK/releases), [240p Test Suite](https://artemiourbina.itch.io/240p-test-suite), [NESDev 240p Thread](https://forums.nesdev.org/viewtopic.php?t=13394&start=165), [MDFourier Manual (Oct 25, 2026)](https://junkerhq.net/MDFourier/files/mdfourier.pdf), [Neo Geo 240p Release](https://www.neo-geo.com/forums/index.php?threads/240p-test-suite-for-the-neo-geo-aes-mvs-and-ngcd.269586/).*

## Design Trade-Offs & Failure Modes

- **SGDK's C-on-68000 Pragmatism vs. Raw Assembly**: SGDK trades a small percentage of hand-tuned 68000 assembly speed for rapid C iteration, deterministic `rescomp` asset packing, and containerized CI (`ghcr.io/stephane-d/sgdk`). Its `.ramprog` linker section and `F16_`/`FF16_` fixed-point primitives let authors selectively move hot inner loops into RAM without abandoning C.
- **240p Pattern Regression & Cropping Pitfalls**: Community feedback on Itch.io highlights two real UX failure modes for calibration tools: (1) cropping a 240p grid to 224p removes the top/bottom lines needed for CRT geometry/convergence, and (2) removing legacy circle linearity patterns in favor of square grids makes subtle aspect-ratio distortion much harder to spot visually. Calibration suites should always preserve legacy circle/full-height patterns behind a toggle.
- **Audio Clock & Emulation Checksum Coupling**: As Artemio notes on Itch.io and Neo Geo forums, some emulators fail to boot homebrew test ROMs if they rely on hardcoded retail ROM checksum databases, and MDFourier comparisons across hardware revisions (e.g., MVS vs. AES vs. NGCD) must account for slight master-clock differences (`Align Transform to 1Hz`).

## Cross-Platform, Wasm & Android Implications

- **Zero-dependency diagnostic cartridge for ROC Arcade**: Unlike console-specific ROMs (which require separate C/ASM builds for Mega Drive, SNES, N64, Jaguar, etc.), a single **ROC Arcade Calibration Cartridge** written against the ROC Arcade host ABI can run identically on desktop (Linux/macOS/Windows), Android handhelds, and browser Wasm — exposing platform-specific compositor judder, Android audio-buffer latency, and WebGPU/Slang CRT-shader scaling bugs from one shared ROM.
- **Automated CI audio & visual regression**: Borrowing MDFourier's reference-vs-comparison FFT differential methodology lets ROC Arcade run headless audio-output diffs in CI across native (CPAL/SDL3), Android (Oboe/AAudio), and WebAudio backends without subjective listening tests.

## Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Ship a First-Party ROC Arcade Calibration Cartridge (`roc-arcade-240p-suite`)**: Include a compact, built-in diagnostic cartridge implementing the core 240p Test Suite contract: full-resolution Monoscope + circle linearity grid, overscan markers, Gray Ramp / PLUGE / RGB purity, 60 Hz Drop Shadow & Scroll Test (for VSync/BFI/shader validation), Input/Controller analyzer, and Timing & Reflex lag test.
2. **Add an MDFourier-Style Headless Audio-Signature CI Harness**: Emit a short deterministic tone-sweep cartridge and compare captured PCM output across host audio backends via FFT differential plots to catch resampling, clipping, stereo-swap, or clock-drift regressions before release.
3. **Adopt `rescomp`-Style Build-Time Asset Budgets**: Enforce sprite/tile/palette packing, embedded fast decompression (`LZ4W`-class), and per-frame animation tables at cartridge build time so ROC Arcade cartridges remain tiny, deterministic, and fast to cold-start on Wasm and mobile.

## Verification & Source Classification

- **Verified facts**: SGDK `2.11` released April 2, 2025 (`Stephane-D/SGDK`), with `XGM2` / `xgm2tool`, `rescomp` (TMX 8x8 priority, embedded `LZ4W`, per-frame `time` arrays), `F16_`/`F32_`/`FF16_`/`FF32_` math refactor, `.ramprog` section, and official `ghcr.io/stephane-d/sgdk` Docker image (no `wine32`, Apple Silicon `arm64` support); 240p Test Suite released Nintendo 64 RC (`6.4 MB`) on April 27, 2026 and Atari Jaguar `v1.3.1` in April 2026 alongside Mega Drive `1.32` (`168 kB`), SNES `1.10` (`248 kB`), Wii/GC `1.20`, Dreamcast `2.03`, and PC Engine `1.15` (`78 kB`); MDFourier manual updated October 25, 2026 covering FFT audio-signature diffing, noise floor, stereo balance %, CD start time, and clock-frequency measurement.
- **Community feedback / qualitative notes**: Perceptual preference for circle linearity patterns over square-only grids and 240p vs. 224p grid cropping complaints are drawn from user/author replies on `artemiourbina.itch.io/240p-test-suite`.
- **Speculation / synthesis**: Designing a first-party ROC Arcade Calibration Cartridge and MDFourier-style CI audio-regression harness for `#28437`.

## Primary Sources

- [Stephane-D/SGDK Releases (`v2.10`–`v2.11`, April 2025)](https://github.com/Stephane-D/SGDK/releases)
- [Stephane-D/SGDK Repository & `changelog.txt`](https://github.com/Stephane-D/SGDK/blob/master/changelog.txt)
- [240p Test Suite by Artemio Urbina — Itch.io Releases & Notes](https://artemiourbina.itch.io/240p-test-suite)
- [Nintendo 64 240p Test Suite Release Candidate Devlog (April 27–28, 2026)](https://artemiourbina.itch.io/240p-test-suite/devlog/1501968/nintendo-64-240p-test-suite-release-candidate)
- [Classic Console Upscaler Wiki — 240p Test Suite Pattern Reference](https://junkerhq.net/240p/)
- [MDFourier Official Manual PDF (Updated October 25, 2026)](https://junkerhq.net/MDFourier/files/mdfourier.pdf)
- [MDFourier HTML Guide — Junker HQ](https://junkerhq.net/MDFourier/mdfourier.html)
- [NESDev — 240p Test Suite (NES/GB/GBA) & 4096-Byte MDFourier Notes](https://forums.nesdev.org/viewtopic.php?t=13394&start=165)
- [Neo Geo Forums — 240p Test Suite for AES/MVS/NGCD (HCFR & MDFourier)](https://www.neo-geo.com/forums/index.php?threads/240p-test-suite-for-the-neo-geo-aes-mvs-and-ngcd.269586/)
- [JoeMatt GitHub — Atari Jaguar 240p Test Suite `v1.3.1` (April 2026)](https://github.com/JoeMatt)

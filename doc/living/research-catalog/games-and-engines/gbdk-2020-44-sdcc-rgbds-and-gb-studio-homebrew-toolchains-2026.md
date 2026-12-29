# GBDK-2020 4.4 (SDCC + Linux ARM) & Modern Game Boy Homebrew Toolchains (RGBDS, hUGETracker, romusage) vs. GB Studio (2026)

- **Slug**: `gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026`
- **Category**: Retro Consoles, Constrained Toolchains & Homebrew Authoring
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [ROM Bank Budgeting & Deterministic Log-Diff Testing for ROC Arcade Starter](./rom-bank-budgeting-and-log-diff-testing-for-roc-arcade-starter.md)
  - [GB Studio 4.2–4.3.2: GBVM Bytecode, Web MIDI Music Editor & Cartridge Authoring (2026)](./gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)
  - [GB Studio 4.3.2 GBVM Constraints & Web Music Tracker Patterns for ROC Arcade Starter](./starter-gb-studio-432-gbvm-constraints-and-web-music-tracker-patterns-for-roc-arcade-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Modern **Game Boy / Game Boy Color (SM83)** homebrew development spans a clean three-tier authoring ladder—**RGBDS** (hand-tuned assembly), **GBDK-2020** (C via **SDCC**), and **GB Studio** (visual scenes + GBVM bytecode backed by GBDK-2020)—supported by a mature ecosystem of ROM-budgeting, audio-tracking, and cycle-accurate verification tools ([awesome-gbdev](https://github.com/gbdev/awesome-gbdev)). A practical cross-platform milestone landed with **GBDK-2020 `4.4.0`**, which added native **Linux ARM** toolchain binaries (unblocking GB Studio builds on Raspberry Pi and ARM64 Linux hosts, though an 8 GB Pi 4 still took ~8 minutes for a sample project) ([gb-studio #1406](https://github.com/chrismaltby/gb-studio/issues/1406)).

## 2. Three-Tier Game Boy Authoring & Verification Stack

| Layer / Tool                        | Role                                                                                                                                                                                                                                                                                                                    | Key Trade-Offs                                                                                                                                                                                                |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RGBDS**                           | Official community SM83 assembler & linker ([awesome-gbdev](https://github.com/gbdev/awesome-gbdev))                                                                                                                                                                                                                    | Maximum cycle/bank control and zero runtime overhead; steepest authoring cost                                                                                                                                 |
| **GBDK-2020 (`4.4+`) + SDCC**       | Modernized C compiler, assembler, linker, and GB/GBC hardware libraries; `4.4.0` added Linux ARM support ([awesome-gbdev](https://github.com/gbdev/awesome-gbdev), [gb-studio #1406](https://github.com/chrismaltby/gb-studio/issues/1406))                                                                             | Fast C iteration and shared audio/FX drivers (`hUGETracker`, `CBT-FX`); SDCC generates larger/slower SM83 code than hand-written RGBDS and ties glibc compatibility to older Ubuntu build hosts (e.g., 22.04) |
| **GB Studio**                       | Visual drag-and-drop + GBVM bytecode compiler emitting real GB/GBC ROMs via GBDK-2020 ([gb-studio #1406](https://github.com/chrismaltby/gb-studio/issues/1406))                                                                                                                                                         | Fastest onboarding for non-programmers and game jams; tighter sprite/engine ceiling unless dropping down to custom C/GBDK plugins                                                                             |
| **Experimental Alt-Languages**      | `Rust-GB` (Rust SDK/toolchain) and `gbdk-go` (Go-to-C transpiler targeting GBDK) ([awesome-gbdev](https://github.com/gbdev/awesome-gbdev))                                                                                                                                                                              | Illustrates how high-level languages bridge onto tiny 8-bit targets via C/IR lowering                                                                                                                         |
| **Budgeting, Audio & Verification** | `romusage` (free-space estimator from `.map`/`.noi`/`.ihx` for GBDK-2020 & RGBDS), `hUGETracker` (OpenMPT-based compact music driver), `CBT-FX`, **Game Boy Doctor** (line-by-line Blargg test-ROM log diffing), **SameBoy**, **Mooneye GB** (Rust), **mGBA** ([awesome-gbdev](https://github.com/gbdev/awesome-gbdev)) | Gives constrained game devs instant feedback on bank utilization and cycle-exact hardware accuracy                                                                                                            |

## 3. Trade-Offs & Failure Modes

- **Build-Host glibc Pinning**: GBDK-2020 maintainers explicitly noted that compiling `gbdk`/`sdcc` on newer Ubuntu releases degrades downstream Linux compatibility, preferring older LTS build images (e.g., Ubuntu 22.04) for portable binary releases ([gb-studio #1406](https://github.com/chrismaltby/gb-studio/issues/1406)).
- **ARM SBC Build Latency**: While GBDK `4.4.0` unlocked native Linux ARM execution, compiling C + SDCC ROMs on low-power ARM boards (8 minutes for a sample project on Raspberry Pi 4) underscores why caching and incremental builds matter for constrained targets.

## 4. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **`romusage`-Style Size Budgets**: ROC Arcade games targeting Wasm or fantasy-console cartridges benefit from an automated `romusage`-style CI report showing exact code/asset/audio footprint per bank or bundle budget.
- **Deterministic Log-Diff Testing**: **Game Boy Doctor**'s line-by-line execution log comparison against a golden reference is a clean pattern for verifying deterministic Roc game simulations across native, Wasm, and Android hosts.
- **Compact Embedded Trackers**: `hUGETracker`'s design—familiar tracker authoring paired with a tiny runtime driver—is an ideal blueprint for ROC Arcade chiptune/procedural audio packs.

## 5. Verification & Epistemic Notes

- **Verified Facts**: GBDK-2020 `4.4.0` Linux ARM release enabling GB Studio on Raspberry Pi (~8-minute sample build on 8 GB Pi 4) and Ubuntu 22.04 glibc compatibility guidance are verified directly from `chrismaltby/gb-studio#1406`. RGBDS, GBDK-2020/SDCC, `Rust-GB`, `gbdk-go`, `romusage`, `hUGETracker`, `CBT-FX`, `Game Boy Doctor`, `SameBoy`, `Mooneye GB`, and `mGBA` descriptions are verified directly from `gbdev/awesome-gbdev`.

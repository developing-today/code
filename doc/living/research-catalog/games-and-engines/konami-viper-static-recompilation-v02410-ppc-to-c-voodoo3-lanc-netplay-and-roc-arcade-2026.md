# Konami Viper Static Recompilation (`konami-viper-recomp` v0.24.10): PowerPC-to-C, Voodoo3, K056230 LANC Netplay & ROC Arcade Lessons (Dec 2026)

- **Lane:** Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Series:** `research-library-lane1-b240-v1` (`Refs #20785`, ROC Arcade Catalog `#28437`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [spita90/konami-viper-recomp repository](https://github.com/spita90/konami-viper-recomp) (v0.24.10, Dec 17, 2026)
  - [konami-viper-recomp README](https://github.com/spita90/konami-viper-recomp/blob/main/README.md)
  - [konami-viper-recomp releases](https://github.com/spita90/konami-viper-recomp/releases)
  - [MAME `src/mame/konami/viper.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/konami/viper.cpp)
  - [MAMEdev AI/LLM PR description policy update (Dec 16, 2026)](https://www.mamedev.org/)

## Scope & Core Significance

`spita90/konami-viper-recomp` (latest release `v0.24.10`, Dec 17, 2026) brings **static PowerPC-to-C binary recompilation** to Konami's early-2000s **Viper** arcade board, producing native executables for Windows x86-64, Linux x86-64, and macOS Apple Silicon (with `android/` and `ios/` targets also present in the repository tree). Unlike dynamic emulators, it ships **zero copyrighted game code or assets**: players run a local builder (`viper-setup` or `make -j8 game GAME=thrild2`) against their own MAME ROM sets and `kviper` BIOS dump, compiling native binaries in roughly a minute on first setup.

## Hardware Profile: Konami Viper (2000–2002)

Based on MAME's `konami/viper.cpp` and arcade preservation records:

- **CPU:** Motorola PowerPC `XPC8240` @ 200–250 MHz
- **GPU:** `3dfx` `355-0024-020` (Voodoo3 / Avenger 3500 class)
- **Audio:** Yamaha `YMZ280B`
- **Storage & Security/RTC:** CompactFlash (CF) card, `M48T58` timekeeper RAM, `DS2430A` serial ID chip, `uPD78K4` I/O MCU
- **Cabinet Linking:** Konami `K056230` LANC controller (4-player cabinet link network)

## Architecture of `konami-viper-recomp` (`v0.24.10`)

- **Recompilation + Thin Board Runtime:** Original PowerPC guest binaries are statically recompiled into C and linked against a shared runtime (`runtime/`) that reimplements Voodoo3 graphics, audio, I/O, CF storage, `M48T58` timekeeper, and `K056230` LANC.
- **License & Clean-Room Boundary:** Project code covers only the recompiler and runtime. `runtime/voodoo/` embeds MAME's 3dfx Voodoo emulation core, `poly.h`, and `rgbutil` under **BSD-3-Clause**, and `runtime/hw.c` references MAME's `M48T58`, `K056230`, and `konami/viper.cpp` implementations under BSD-3-Clause.
- **Dual-Mode Execution (`--classic` vs. enhanced):**
  - _Classic mode_ (`./td2 --classic`): Preserves original coin-op loop, attract mode, `TEST MODE`, 30 fps pacing, original audio, and automatic wheel/pedal calibration; isolates save files from enhanced mode.
  - _Enhanced mode_: Replaces coin/operator menus with modern pause/options menus, internal rendering up to **6X (4K)**, **21:9 widescreen**, GPU hardware renderer (diagnostic flag `DIAG_WFLOAT` replaced `DIAG_ZBUF`/`DIAG_DEPTH0` in `v0.24.10`), configurable course difficulty and language, and extra rule modes.
- **Peripherals & Netplay:**
  - USB steering wheels, pedals, shifters, and native force feedback (tested on Logitech G920 across Windows, macOS, and Linux; Windows Xbox-mode wheels require Logitech G HUB).
  - Light-gun support and calibration for _Jurassic Park III_ (off-screen shot reloads, matching cabinet behavior).
  - Up to **4-player Internet multiplayer** via 7-character session codes, replacing physical `K056230` LANC cabinet links; repo commit history notes Android/iOS apps also link over the Internet.

### Supported Game Matrix (10 Sets Across 5 Titles)

| Game                           | Year | Version        | MAME Set     | Executable     | Status          |
| ------------------------------ | ---- | -------------- | ------------ | -------------- | --------------- |
| Thrill Drive 2                 | 2001 | EBB (Europe)   | `thrild2`    | `./td2`        | Playable        |
| Thrill Drive 2                 | 2001 | JAA (Japan)    | `thrild2j`   | `./td2j`       | Boots and races |
| Thrill Drive 2                 | 2001 | AAA (Asia)     | `thrild2a`   | `./td2a`       | Boots and races |
| GTI Club: Corso Italiano       | 2000 | JAB (Japan)    | `gticlub2`   | `./gticlub2`   | Playable        |
| Driving Party: Racing in Italy | 2000 | EAA (Europe)   | `gticlub2ea` | `./gticlub2ea` | Boots and races |
| Xtrial Racing                  | 2002 | JAB (Japan)    | `xtrial`     | `./xtrial`     | Playable        |
| Code One Dispatch              | 2000 | 1.21 UAD (USA) | `code1d`     | `./code1d`     | Playable        |
| Code One Dispatch              | 2000 | 1.16 UAB (USA) | `code1db`    | `./code1db`    | Playable        |
| Jurassic Park III              | 2001 | EBC (Europe)   | `jpark3`     | `./jpark3`     | Playable        |
| Jurassic Park III              | 2001 | UBC (USA)      | `jpark3u`    | `./jpark3u`    | Boots and plays |

## Caveats, Packaging Risks & AI Governance Note

- **Unsigned binaries:** Release builders (`viper-setup.exe` and macOS binary) are unsigned, triggering Windows SmartScreen and macOS Gatekeeper (`xattr -dr com.apple.quarantine` required).
- **Verified fact vs. community reports:** Official repo facts confirm the 10-set matrix, `v0.24.10` `DIAG_WFLOAT` renderer diagnostic, and BSD-3-Clause MAME reuse. Note that the broader arcade emulation ecosystem tightened AI contribution governance in December 2026: on **Dec 16, 2026**, MAME updated its contribution policy to require PR descriptions written in plain human English (permitting traditional machine translation like Google Translate, explicitly banning LLM-drafted descriptions) while continuing to allow AI-assisted debugging/code.

## Concrete Lessons for ROC Arcade (`#28437`)

1. **Zero-asset local-build distribution model:** Shipping a tiny, self-contained recompilation setup script that ingests user-supplied ROM sets cleanly separates legal redistribution of runtime tooling from copyrighted assets — directly applicable to ROC Arcade preservation targets.
2. **Dual-mode save isolation:** Separating `classic` (cabinet-accurate 30 fps, coins, `TEST MODE`) and `enhanced` (4K, widescreen, modern menus) save stores prevents enhanced rules or unlock flags from corrupting authentic cabinet leaderboards/NVRAM.
3. **Session-code LAN-to-WAN bridge:** Modeling multi-cabinet link controllers (`K056230` LANC) behind a simple 7-character session-code relay gives arcade link games cross-platform Internet multiplayer across desktop and mobile (`android/` + `ios/`).
4. **Hardware-renderer diagnostics:** Versioned environment toggles like `DIAG_WFLOAT` make floating-point depth/W-buffer regressions reproducible across heterogeneous GPUs without recompiling.

## Cross-Links (Sibling Articles in `games-and-engines/`)

- [Static Binary Recompilation: N64Recomp, XenonRecomp & Arcade AOT (2026)](./static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026.md)
- [Static Recompilation, Wasm & ROC Arcade Host ABI (Starter)](./static-recompilation-wasm-and-roc-arcade-host-abi-starter.md)
- [RetroRecomp v1.15 (2026): Multi-Machine Static Recompilation & Rollback Netplay](./retrorecomp-v115-2026-multi-machine-static-recompilation-counted-interpreter-fallback-shared-paths-rollback-netplay-and-gpl-boundary-for-roc-arcade-2026.md)
- [PSXRecomp, Wasm-First Static Recompilation (Repsiman) & PS2Recomp (2026)](./psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026.md)
- [Konami System GX Arcade Hardware Architecture (Oct 2026 MiSTer FPGA)](./konami-system-gx-arcade-hardware-architecture-68ec020-k056832-k055555-k054338-tms57002-59185hz-oct-2026-mister-fpga-and-roc-arcade-lessons-2026.md)

## Follow-Up Queue Items

- Evaluate `konami-viper-recomp`'s `android/` and `ios/` build pipelines and cross-platform Internet link protocol for ROC Arcade mobile cabinet-linking patterns.
- Track Konami Viper unported titles (e.g., _Silent Scope EX_ / _Sogeki_, `GKA13`) and hardware renderer parity against MAME's `voodoo` core.

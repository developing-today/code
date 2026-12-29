# `RetroRecomp` (`v1.15.6`, Dec 2026): Multi-Machine Static Binary Recompilation, Counted Interpreter Fallback, Crowd-Sourced Execution Paths, Rollback Netplay, & MIT/GPL Boundaries for ROC Arcade (2026)

- **Lane**: `research-library-lane1` (Games & Engines)
- **Batch**: `research-library-lane1-b141-v1`
- **Date**: 2026-12-28
- **Status**: Living Research Reference
- **Related Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Prior static binary recompilation efforts (`N64Recomp`, `XenonRecomp`, `PSXRecomp`, `PS2Recomp`) targeted single console architectures and typically required hand-authored per-game symbol maps or patches. **`RetroRecomp`** ([retro-recomp.com](https://retro-recomp.com/), [`ArthurReboulSalze/RetroRecomp`](https://github.com/ArthurReboulSalze/RetroRecomp), reaching **`v1.15.6`** on December 18, 2026) generalizes static recompilation into a single multi-machine desktop pipeline spanning **33–39 retro console, home computer, and arcade machine profiles** (33 documented in the GitHub README; 39 profiles listed on the project site as of late December 2026), turning user-supplied ROMs, arcade romsets, and disk images into **standalone native Windows and Linux executables** without an emulator setup or FPGA hardware.

Four architectural patterns in `RetroRecomp` are directly applicable to the **ROC Arcade Program (`#28437`)**, `id`, and `Launchpad`:

1. **C-Translation + Counted Interpreter Fallback**: Rather than failing on dynamically computed jumps or undiscovered code paths, `RetroRecomp` translates known basic blocks to C, compiles them locally against a reference CPU check, routes unseen instructions through a fallback interpreter, and **explicitly counts and reports interpreter fallback per CPU and per device** ([`RetroRecomp` README](https://github.com/ArthurReboulSalze/RetroRecomp); [News & Releases, Dec 18, 2026](https://retro-recomp.com/news)).
2. **Zero-ROM-Byte Crowd-Sourced Path Discovery**: As of late December 2026, the project indexes **17,426 game identities** with **38M+ shared execution paths** contributed by 58 players while sharing **0 ROM bytes** ([retro-recomp.com](https://retro-recomp.com/)). Local play records newly reached paths, and a one-click incremental recompile upgrades only titles with newly discovered paths (while presentation/menu updates refresh binaries without rediscovery).
3. **Uniform Multi-Machine Multiplayer & `HOST_KIT` Cabinet UX**: Supports 2–4 player LAN/Internet play with **rollback netplay** ("Smooth mode") on most machines, 1–2 frame delay-based netplay ("Standard") on heavier targets (PlayStation, N64, GBA, Mega-CD, 32X), handheld **link cable** emulation (GB/GBC/GG/GBA), lobby dump/version hash verification, and a consistent `F2` overlay (controls, display, MAME-named arcade DIP switches, 10 visual quick states).
4. **Honest Multi-Axis Qualification & Mixed License Hygiene**: Separates five independent metrics (`QUALIFICATION.md`: native code %, CPU fidelity, hardware fidelity, validation, and host CPU frame time — refusing to collapse them into a single score) while flagging per-machine copyleft boundaries (original code is **MIT**, whereas exported Commodore 64 binaries built atop `VirtualC64`'s core are **GPL**).

## 2. Architecture & Pipeline Mechanics

### 2.1 From User Dump to Standalone Native Executable

`RetroRecomp` operates as a local batch compiler and gamepad-first launcher (`windows-x64-setup.exe`, `amd64.deb`, `linux-x86_64-install.run`) that imports existing Batocera, RetroPie, or RetroBat ROM trees automatically ([retro-recomp.com](https://retro-recomp.com/)):

1. **Auto-Detection & Identity Hashing**: Drops of ROMs, ZIPs, arcade romsets, or disk images (e.g., C64 `.d64`/`.g64`/`.prg`/`.t64` as of Dec 16, 2026) are auto-classified by machine profile and matched against the verified path database.
2. **Static Translation to C & Reference CPU Check**: Known execution paths are translated to C and compiled on the user's PC (auto-installing required build tools on first run), validated against a reference CPU. Parallel batch conversion pauses/resumes cleanly, and a single failed title never halts the batch.
3. **Counted Interpreter Fallback & Incremental Recompile**: Any code path not reached during static analysis executes in an embedded interpreter that increments per-CPU and per-device fallback counters. Newly executed paths are saved when a game exits, enabling one-button incremental recompilation of only the games that gained new path coverage.
4. **Build-Stamp Stability**: Minor releases like `v1.15.6` preserve existing `v1.15.5` exports (no game, host, or build stamp churn), avoiding unnecessary full-library rebuilds while warning explicitly when save-state compatibility changes (e.g., `v1.15.1` quick states refused in `v1.15.2`+) ([News & Releases](https://retro-recomp.com/news)).

### 2.2 Multiplayer & Hardware-Accurate Link Modes

Every supported machine except ScummVM adventures supports LAN or Internet multiplayer where **each player supplies their own dump and only controller inputs cross the wire** ([retro-recomp.com](https://retro-recomp.com/), [`RetroRecomp` README](https://github.com/ArthurReboulSalze/RetroRecomp)):

| Machine Class                           | Netplay Mode                       | Seats / Special Topology | Lobby Integrity Check                                               |
| --------------------------------------- | ---------------------------------- | ------------------------ | ------------------------------------------------------------------- |
| 8-bit / 16-bit consoles & arcade boards | **Rollback ("Smooth" / Advanced)** | 2–4 players              | Verifies identical dump + `RetroRecomp` version before start        |
| PS1, N64, GBA, Mega-CD, 32X             | **1–2 Frame Delay ("Standard")**   | 2–4 players              | Same dump + version gate; avoids heavy state-snapshot rollback cost |
| GB, GBC, Game Gear, GBA                 | **Virtual Link Cable**             | 2 linked consoles        | Deterministic lockstep/cable link                                   |
| ScummVM adventures                      | Single-player only                 | 1 player                 | N/A                                                                 |

### 2.3 Unified `HOST_KIT` Cabinet & Gamepad Contract

Across all 33–39 machines, `RetroRecomp` enforces a uniform host shell (`HOST_KIT` D67/D68 in [`docs/RELEASE_NOTES.md`](https://github.com/ArthurReboulSalze/RetroRecomp/blob/main/docs/RELEASE_NOTES.md)):

- **Consistent `F2` Menu**: Controls, Display (aspect-preserving scale, per-game bezel/frame), Options (including **MAME-named arcade DIP switches** persisted per game), 10 thumbnail quick states, and Resume Last Session.
- **Gamepad-First Ergonomics**: D-pad navigation, `LB`/`RB` machine switching, `F3`/`F4` picture/display cycling on pad, calibrated hold-to-trigger durations (`0.5 s` for Quit/Restart/Quick Load, `0.25 s` for Quick Save) to prevent accidental resets during arcade play.

## 3. Failure Modes, Caveats, & License Boundaries

1. **Per-Machine License Contagion (MIT Core vs. GPL Exported Cores)**: Original `RetroRecomp` code is **MIT-licensed**, but imported hardware cores retain their upstream licenses — for example, the Commodore 64 profile (added Dec 16, 2026) wraps `VirtualC64`'s core + 1541 drive, making **exported C64 executables GPL** ([News & Releases](https://retro-recomp.com/news)). Any downstream pipeline embedding or distributing compiled outputs must track per-machine license obligations.
2. **Unsigned Native Installers & Local Toolchain Dependency**: Windows builds trigger SmartScreen ("unknown publisher" without a paid code-signing certificate), and first-time conversion requires installing a local C compiler toolchain on the user's machine.
3. **Quick-State Fragility Across Host Revisions**: As seen between `v1.15.1` and `v1.15.2`, host-kit or core layout changes can invalidate F8 quick states (requiring in-game SRAM/memory-card saves across upgrades).
4. **No Wasm / Android / macOS Target Yet**: Currently ships standalone native **Windows x64** and **Linux x86_64** executables only (Linux benchmarks in `PERFORMANCE.md` are even measured under WSL2), leaving browser/Wasm and Android handheld targets uncovered.
5. **AI-Agent-Built Codebase Verification Discipline**: The author transparently discloses that `RetroRecomp` is built by one human + specialized AI agents with written rules, reviews, and tests, and explicitly refuses to claim unmeasured physical latency or collapse its five qualification gates into a single marketing score — a healthy engineering norm, though individual machine profiles vary widely in maturity (e.g., C64 lacks tapes, cartridges, second drive, and SID 8580).

## 4. Concrete Relevance & Recommendations for ROC Arcade (`#28437`), `id`, & `Launchpad`

1. **Adopt `RetroRecomp`'s 5-Axis Qualification Matrix for ROC Arcade (`doc/roc-arcade-program/`)**: Never collapse cartridge/port readiness into a single score. Track **native/Wasm execution coverage**, **determinism/CPU fidelity**, **peripheral/input fidelity**, **automated test validation**, and **host CPU ms/frame** (against the `16.7 ms` 60 Hz budget) independently.
2. **Reuse the `HOST_KIT` Cabinet UX Contract**: Standardize ROC Arcade's host overlay on a single universal menu hotkey (`F2`), MAME-style per-game DIP-switch metadata, calibrated gamepad hold durations (`0.5 s` quit/restart, `0.25 s` quick save), and pre-match lobby hash verification (matching cartridge hash + host ABI version before starting rollback netplay).
3. **Mirror Zero-ROM-Byte Metadata Sharing via `id`**: `RetroRecomp`'s separation of copyrighted ROM dumps (strictly local) from shareable execution-path metadata (`38M+` paths, `0` ROM bytes) maps cleanly to `id`'s content-addressed sync: share deterministic replay traces, DIP-switch presets, box-art/catalog manifests, and verification profiles without distributing copyrighted assets.
4. **Enforce Strict Per-Core License Manifests**: Follow `RetroRecomp`'s explicit GPL labeling (e.g., C64/VirtualC64) by requiring every ROC Arcade host or imported core to declare its output binary license in its manifest so MIT/Apache Roc cartridges never accidentally inherit GPL obligations.

## 5. Related Catalog Entries

- [Static Binary Recompilation: `N64Recomp`, `XenonRecomp`, & Arcade AOT (2026)](./static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026.md)
- [Static Recompilation, Wasm, & ROC Arcade Host ABI (Starter)](./static-recompilation-wasm-and-roc-arcade-host-abi-starter.md)
- [`PSXRecomp` & Wasm-First Static Recompilation: `repsiman` & `PS2Recomp` (2026)](./psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026.md)
- [MAME `0.285`–`0.289` & FBNeo / Fightcade (2026): C++20, Lua Plugins, CHD Preservation, & GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [GGPO Rollback Netcode: Determinism, Snapshot, & Audio Costs (2026)](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
- [Amiberry `8.0`–`8.6` (2026): Multithreaded 68k CPU, Exact FPU, Android Native UI, & GPLv3 Boundary for ROC Arcade](./amiberry-80-to-86-2026-multithreaded-68k-cpu-exact-fpu-android-native-ui-host-tools-210-security-and-gplv3-boundary-for-roc-arcade-2026.md)

## 6. Primary Sources

- [`RetroRecomp` Official Site (39 profiles, 17,426 game identities, 38M+ shared paths, 0 ROM bytes, multiplayer & front-end)](https://retro-recomp.com/)
- [GitHub — `ArthurReboulSalze/RetroRecomp` (README, architecture, 33 machines, qualification & performance methodology, Dec 19, 2026)](https://github.com/ArthurReboulSalze/RetroRecomp)
- [`RetroRecomp` News & Releases (`v1.15.2`–`v1.15.6`, C64/VirtualC64 GPL export boundary, Dec 18, 2026)](https://retro-recomp.com/news)
- [GitHub — `ArthurReboulSalze/RetroRecomp` `docs/RELEASE_NOTES.md` (`HOST_KIT` D67/D68, F2 MAME DIP switches, lightgun playtest)](https://github.com/ArthurReboulSalze/RetroRecomp/blob/main/docs/RELEASE_NOTES.md)
- [YouTube — `RetroRecomp`: Turn Your Retro Games into Native Windows & Linux Apps (MIT core / component license notice, Nov 9, 2026)](https://www.youtube.com/watch?v=q17Ujf-lf2A)

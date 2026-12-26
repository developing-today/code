# DOSBox Staging (`0.81`–`0.83.1`, 2024–2026): Authentic CRT Colour, Steady `dos-rate` VRR Presentation, Nuked-SC55, CLAP Audio & Fixed-Cycle Contracts for ROC Arcade

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md](./retroarch-1222-vcrt-slang-shaders-and-hdr-crt-emulation-2026.md)
  - [scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
  - [romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md](./romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md)
  - [ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
  - [batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)

## 1. Architecture & 2024–2026 Evolution (`0.81.0` -> `0.83.1` & Dec 2026 `dev-latest`)

**DOSBox Staging** (`GPL-2.0-or-later`, C++17/20, SDL2) is the modern, preservation-focused continuation of upstream DOSBox (`0.74-3`, last released in 2019 on SDL 1.2) ([DOSBox Staging Home](https://www.dosbox-staging.org/), [GitHub Releases](https://github.com/dosbox-staging/dosbox-staging/releases)). Rather than chasing kitchen-sink GUI dialogs or Windows 9x/PC-98 completeness, DOSBox Staging prioritizes **sensible, authentic out-of-the-box defaults** for MS-DOS gaming: automatic PC CRT rendering, cycle-faithful audio synthesis and analog output filters, deterministic fixed-cycle budgets, and clean CLI/config-driven launch semantics.

Key milestones from 2024 through December 2026:

- **`0.81.0` (2024)**: Introduced the `crt-auto` adaptive CRT shader as the default (automatically matching double-scanned VGA vs. single-scanned EGA with fat scanlines to original developer intent), three screenshot capture modes (`raw`, `upscaled`, `rendered`) executed on **background worker threads** (eliminating 4K capture micro-pauses and audio glitches), automatic DMA conflict resolution across Sound Blaster / Gravis Ultrasound / Tandy DAC, CD-ROM seek-delay emulation, and a fix raising the Sound Blaster 16 native maximum sample rate back to 45,454 Hz ([0.81.0 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.81.0/)).
- **`0.82.0` (Oct 27, 2024) & `0.82.2` (Jun 17, 2025)**: Replaced the legacy protected-mode `cycles = max` default with a **fixed `60 000 cycles`** budget (real mode remains `3000 cycles`), added the `pentium_mmx` CPU type alongside cleaner `cputype` naming (`386`, `386_fast`, `486`, `pentium`), improved multithreaded software 3dfx Voodoo performance (`voodoo_threads`), enabled continuous host sample rates from 8 kHz to 96 kHz with non-power-of-two `blocksize`, and made `nosound` mode continue advancing audio frame counters and supporting WAV capture ([0.82.0 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.82.0/)). `0.82.2` restored the macOS 11 (Big Sur) minimum requirement and fixed POSIX read-only directory handling ([0.82.2 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.82.2/)).
- **`0.83.0` (Aug 27, 2026)**: Delivered a major audio/video and presentation overhaul ([0.83.0 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.83.0/), [0.83.0 Overview](https://uptodown.radio.fm/dosbox-staging/windows/)):
  - **Steady-Rate Presentation & Fixed VSync**: Completely removed variable-frame-rate (VFR) presentation (which previously only presented dirty frames) in favor of steady `dos-rate` (emulated DOS mode refresh, e.g., 70 Hz VGA) or `host-rate` presentation with proper VRR support and decoupled vsync—eliminating the classic ~16% gameplay and audio slowdown when running 70 Hz VGA titles (e.g., *Pinball Dreams*) with vsync enabled on a 60 Hz monitor.
  - **CRT Colour, Wide-Gamut Transforms & Dedithering**: Added authentic CRT colour emulation, real-time image adjustment controls (brightness, contrast, saturation, colour temperature), wide-gamut monitor colour transforms, an FMV deinterlacer, and a port of Hyllian's checkerboard dedither shader (explicitly documented as a non-authentic "fantasy representation" for CGA/EGA/VGA).
  - **Audio, Storage & Headless Support**: Integrated Roland SC-55 emulation via **Nuked-SC55**, unified disc automounting under `MOUNT`, added disk speed throttling, macOS document packages, partial Windows Unicode path support, improved non-x86 FPU emulation, reduced idle CPU usage, `SDL_VIDEODRIVER=dummy` headless execution, Linux KMSDRM startup fixes, and automatic failover from OpenGL to `texture` output when GL init fails.
- **`0.83.1` (Nov 14, 2026)**: Shrank the DOSBox Staging executable from **~45 MB down to 13 MB** by removing large static framebuffer arrays (`#5140`), added the `CHCP` command to switch code pages without overriding keyboard layouts (`#4997`), removed unreliable automatic locale detection heuristics (`#5080`), fixed a DOS private memory pool leak when toggling EMS/XMS ~70 times (`#5063`), synced CRT phosphor mask overlays to the output image (`#5087`), fixed rendered screenshots under `host-rate`/`vsync = on`, fixed `innovation = entertainer` port overlaps with the IBM Game Control Adapter, and tightened `MOUNT` argument validation ([0.83.1 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.83.1/)).
- **Post-`0.83.1` `dev-latest` (Dec 20, 2026, commit `f1b5f99bc`)**: Added generic **CLAP audio plugin support** (`#5102`), optional **`oplmode = cqm` (Nuked-CQM)** (`#5153`), in-place runtime updates for audio filters and CPU settings without full module reinitialization (`#5066`), UTF-8 <-> Codepage 437 filename conversion (`#4966`), and improved `CHOP` FPU rounding on near-integer results (`#5149`) ([GitHub Releases](https://github.com/dosbox-staging/dosbox-staging/releases)).

## 2. Design Trade-Offs & Failure Modes

- **Why `cycles = max` Fails as a Cross-Machine Default**:
  - Verified from the `0.82.0` release notes: `cycles = max` ties emulation speed to the host CPU's single-thread throughput, making configs non-transferable across machines, causing audio dropouts, and breaking speed-sensitive DOS games on modern CPUs—while dynamic speed swings confuse timing-sensitive software. Replacing it with a fixed `60 000 cycles` default (roughly a slow Pentium) trades raw peak speed for **reproducible cross-hardware behavior** ([0.82.0 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.82.0/)).
- **VFR Presentation & External Frame Limiters vs. Steady `dos-rate` Pacing**:
  - Removing VFR presentation in `0.83.0` resolves stuttering on VRR monitors and decouples simulation speed from host refresh rate. However, the team explicitly warns that **external GPU driver frame limiters or forced global vsync break DOSBox Staging's pacing** ([0.83.0 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.83.0/)).
- **Automatic Locale Guessing vs. Explicit Configuration**:
  - Automatic keyboard-layout and country detection proved inconsistent across platforms (especially Windows) and silently altered user input bindings (such as swapping Y/Z on German layouts when using `KEYB`). Removing `auto` locale heuristics in `0.83.1` and splitting codepage switching into `CHCP` favors **explicit, deterministic configuration** over fragile host-OS sniffing ([0.83.1 Release Notes](https://www.dosbox-staging.org/download/release-notes/0.83.1/)).
- **Software Multithreaded Voodoo vs. Hardware Acceleration**:
  - DOSBox Staging emulates 3dfx Voodoo in **multithreaded software** (`voodoo_threads`) for cross-platform fidelity and shader compositing, whereas DOSBox Pure uses OpenGL hardware acceleration ([r/emulation 0.83 discussion](https://www.reddit.com/r/emulation/comments/1ta2p0j/dosboxstaging_083_rc1_now_released/)). Software Voodoo avoids driver-specific GL bugs but draws significantly more CPU power on battery-powered laptops/handhelds unless `voodoo_threads` is capped (`<= 3`).
- **No Built-In GUI or Save States**:
  - By deliberate scope choice, DOSBox Staging omits an interactive settings GUI and save-state serialization, relying on external frontends (such as DBGL Extended Edition, ES-DE, or Batocera) for library browsing and profile management ([DOSBox-X issue #4334](https://github.com/joncampbell123/dosbox-x/issues/4334), [DBGL Extended Edition](https://www.vogons.org/viewtopic.php?t=113077)).

## 3. Fork Landscape Comparison (2025–2026)

| Variant | License / Base | Video, Voodoo & Shaders | Audio & Preservation Focus | GUI, Save States & Packaging |
| :--- | :--- | :--- | :--- | :--- |
| **DOSBox Staging** (`0.83.1`, Nov 2026) | `GPL-2.0-or-later`; modern C++/SDL2 | `crt-auto`, CRT colour/wide-gamut transforms, FMV deinterlacer, software multithreaded Voodoo | Nuked-SC55, MT-32, FluidSynth, analog output filters, CLAP (`dev`), Nuked-CQM (`dev`), fixed `60k` cycles | Config/CLI-first (13 MB binary in `0.83.1`), no GUI or save states; headless `dummy` video driver |
| **DOSBox-X** (CalVer `2026.12.01`) | `GPL-2.0-or-later`; SDL1/SDL2 | Broad hardware & PC-98 / Windows 9x / IDE CD support | High-completeness PC/PC-98 hardware emulation | Full menu GUI + save states, but large multi-build matrix and complex config surface ([DBGL Extended Edition](https://www.vogons.org/viewtopic.php?t=113077)) |
| **DOSBox Pure** (libretro core) | `GPL-2.0-or-later`; libretro ABI | OpenGL hardware-accelerated Voodoo + RetroArch Slang shaders | Direct `.zip` booting, automatic controller mapping, RetroArch audio/rewind | Deep RetroArch / Android / handheld / RomM integration with save states and Quick Menu ([r/RetroArch](https://www.reddit.com/r/RetroArch/comments/1ntcnjp/is_there_any_reason_to_use_retroarch_with_dosbox/)) |
| **Upstream DOSBox** (`0.74-3`, 2019) | `GPL-2.0-or-later`; SDL 1.2 | Legacy `surface`/OpenGL; WDDM lag on modern Windows | Baseline OPL/SB emulation | No GUI; effectively stagnant official releases (SVN snapshots only) ([NamuWiki](https://en.namu.wiki/w/DOSBox)) |

## 4. Cross-Platform, Wasm, Android & Packaging Implications

- **Desktop & Linux Appliances (Nix / Wayland / KMSDRM)**:
  - DOSBox Staging's `0.83.0` KMSDRM startup fix, OpenGL->`texture` failover, `SDL_VIDEODRIVER=dummy` headless driver, and `0.83.1` binary size drop (45 MB -> 13 MB) make it clean to package in NixOS / Batocera cabinet images and headless CI capture rigs without bloated static BSS/data segments.
- **Android & Browser/Wasm Boundary**:
  - DOSBox Staging targets Windows, macOS (11+ Universal/Apple Silicon), and Linux; it does **not** ship an official Android app or browser Wasm build. For Android handhelds and browser streaming (e.g., RomM), the ecosystem relies on **DOSBox Pure** (via libretro/RetroArch) and **`js-dos` / Emscripten** ports.
- **GPLv2 Copyleft Boundary**:
  - Because DOSBox Staging is `GPL-2.0-or-later`, any integration with `Launchpad`, `id`, or ROC Arcade tools must remain **strictly out-of-process** (invoked via CLI with per-game `dosbox.conf` + `--working-dir`), never statically or dynamically linked into permissive-licensed (`MIT`/`Apache-2.0`) host binaries.

## 5. Concrete Relevance to ROC Arcade, `id`, `Launchpad` & Nix/Cloudflare

1. **Fixed-Budget Determinism Over Host-Bound "Max Speed"**:
   - DOSBox Staging's abandonment of `cycles = max` in favor of a fixed `60 000 cycles` default mirrors the exact contract ROC Arcade cartridges need: never bind simulation budgets to host CPU throughput; declare explicit fixed instruction/tick budgets so replays and gameplay remain identical across Android phones, laptops, and desktop cabinets.
2. **Decoupled Simulation Rate vs. Host Refresh (`dos-rate` vs. `host-rate`)**:
   - `0.83.0`'s elimination of VFR presentation and decoupling of 70 Hz VGA simulation from 60 Hz vsync is a direct blueprint for ROC Arcade's host loop: support non-60 Hz retro modes (e.g., 59.94 Hz, 70 Hz VGA, 75 Hz handhelds) with steady presentation and VRR without coupling audio pitch or simulation speed to host vsync.
3. **Headless Deterministic Capture & `nosound` Audio Frame Progression**:
   - Combining `SDL_VIDEODRIVER=dummy` (`0.83.0`), `nosound` audio frame progression + WAV export (`0.82.0`), and background-threaded `raw`/`upscaled`/`rendered` PNG captures (`0.81.0`) gives ROC Arcade a clean reference pattern for **headless CI golden-frame and golden-WAV regression harnesses** (including verifying CRT/shader output separately from raw framebuffer output).
4. **Explicit Locale & Config Hygiene Over Host Heuristics**:
   - `0.83.1`'s removal of `auto` locale guessing (`#5080`) and strict rejection of unknown `MOUNT` flags (`#5053`) reinforces a core `id` / `Launchpad` principle: cartridge and runtime manifests should fail loudly on invalid parameters and never silently alter keymaps or encodings based on ambient host locale.
5. **Binary Footprint Discipline**:
   - Cutting ~32 MB from the executable in `0.83.1` (`#5140`) simply by replacing static framebuffer arrays with heap allocation is a sharp reminder for Rust/Zig/Wasm ROC Arcade hosts and Cloudflare/Nix binary-cache artifacts: audit static `.bss`/`.data` tables early to keep mobile and Wasm downloads lean.

## 6. Verification Notes & Source Provenance

- **Verified Facts**: All version numbers, release dates (`0.82.0` Oct 27, 2024; `0.82.2` Jun 17, 2025; `0.83.0` Aug 27, 2026; `0.83.1` Nov 14, 2026; `dev-latest` `f1b5f99bc` Dec 20, 2026), PR numbers, license (`GPL-2.0-or-later`), and technical changes above are verified directly from DOSBox Staging's official release notes and GitHub releases.
- **Unverified / Open Questions**: Exact host CPU/power benchmarks comparing DOSBox Staging `0.83.1` software multithreaded Voodoo (`voodoo_threads`) against DOSBox Pure's OpenGL hardware Voodoo on ARM64 handhelds were not measured in this run; SDL3 migration status in DOSBox Staging `main` remains to be tracked in a future refresh.

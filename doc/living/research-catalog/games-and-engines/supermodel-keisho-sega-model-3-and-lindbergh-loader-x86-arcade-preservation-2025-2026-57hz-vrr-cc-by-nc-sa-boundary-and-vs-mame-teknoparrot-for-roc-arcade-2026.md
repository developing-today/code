# Supermodel, Keisho (Sega Model 1/2/3), and `lindbergh-loader` / `windowsarcadeloader` (2025–2026): 57.524 Hz VRR Pacing, Open-Source x86 Arcade Loaders, and License Boundaries vs. MAME & TeknoParrot for ROC Arcade

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 1 — Games & Engines (`Refs #20785`, `Refs #28437`)
- **Scope**: **Supermodel** (`trzy/Supermodel`, `Super3` Android, `Supermodel-VK` Oct 2026), **Keisho** (`Keisho-Emu/Keisho` unified Model 1/2/3 Nov 2026), and modern x86/PC arcade preservation (**`lindbergh-loader` `v2.1.1`–`v2.1.4`** + **`windowsarcadeloader`** vs. **TeknoParrot** and **MAME `0.289`**) evaluated for the **ROC Arcade Catalog (`#28437`)** and `doc/roc-arcade-program/`.

## 1. Executive Summary

Late-1990s custom 3D arcade boards (Sega Model 3) and 2000s–2020s PC-based arcade cabinets (Sega Lindbergh, RingEdge, ALLS) expose two architectural blind spots that pure 60 Hz retro-console emulation rarely teaches: **non-60 Hz CRT refresh pacing (`57.524 Hz`)** and **host-OS compatibility-loader sandboxing & license isolation**.

1. **Sega Model 3 (`1996`–`1999`) Splits Between `Supermodel` and Newcomer `Keisho` (Late 2026)**:
   - **`trzy/Supermodel`** (2003–2026) remains the canonical reverse-engineered Sega Model 3 emulator (OpenGL, SDL2, built-in `SDL2_net` LAN link play, automated Windows/Linux/macOS builds), now flanked by **`Super3`** (`izzy2lost/Super3`, open-source Android port derived from `trzy/Supermodel` + `DirtBagXon/model3emu-code-sinden` ARM branch) and **`Supermodel-VK`** (Oct 2026 Vulkan fork adding exclusive fullscreen VRR/G-SYNC, exact **`57.524 Hz`** arcade refresh pacing, true widescreen frustum expansion, MSAA, and multi-pass CRT shaders). Running Model 3 locked to a standard `60 Hz` display runs gameplay **~4% faster** than authentic cabinet hardware.
   - **`Keisho`** (`github.com/Keisho-Emu/Keisho`, formerly `sm2-emu`, expanded in November 2026 to cover **Model 1, Model 2/2A/2B/2C, and Model 3**) introduced a clean-sheet Linux/Batocera/AppImage + macOS (MoltenVK) architecture with **Vulkan, OpenGL, OpenGL ES, and software renderers**, a **PowerPC JIT on both `arm64` and `x86-64`**, `163` database sets (`52/54` tested Model 3 sets reaching gameplay), drive/net/DSB1/DSB2 boards, 4-speaker cabinet surround (`Scud Race`, `Daytona USA 2`, `Sega Rally 2`, `The Lost World`), async frame building (`model3_async = true`), and a compact **`90`–`110 MB`** RAM footprint.
2. **Modern x86 Arcade Preservation Shifts Toward Open Compatibility Loaders (`lindbergh-loader` + `windowsarcadeloader`)**:
   - Rather than emulating an x86 CPU, Sega Lindbergh (Linux-based x86 arcade) games run natively on modern Linux via **`lindbergh-loader`** (`v2.1.1` Oct 2025 → **`v2.1.4`** Feb 2026: AppImage `107 MB`, Flatpak `5.34 MB`, Zink support for Steam Deck, Mesa non-NVIDIA shader patching, Virtual Card files for *Initial D 4/5*, 2P custom lightgun crosshairs & WiiRemote support, 2P–4P network link play, and `4:3` `640x480` CRT mode).
   - **Critical License & Sandboxing Boundary**: `lindbergh-loader` is licensed under **`CC BY-NC-SA 4.0`** (non-commercial, **GPL-incompatible**). Modern open-source multi-game launchers (such as `akitaonrails/rea-teknoparrot-initial-d-series`, Nov 2026, GPL-3.0 + Rust `rea-launcher-sdk`) solve this by **never bundling `lindbergh-loader`**—building it on-demand from a pinned commit inside the user's environment, wrapping game dumps in read-only **`bubblewrap` (`bwrap`) + `gamescope`** sandboxes, and pairing `lindbergh-loader` (Lindbergh) + `windowsarcadeloader` (RingEdge/ALLS under Wine/Windows, replacing closed-source/Patreon-gated **TeknoParrot**) + **Flycast** (NAOMI 2).

For **ROC Arcade (`#28437`)**, the direct engineering lessons are: (1) design the ROC Arcade runtime clock and display presenter around **arbitrary VRR refresh rates (e.g., `57.524 Hz`, `59.18 Hz`, `60 Hz`)** rather than hardcoding `16.667 ms` ticks; (2) enforce strict **read-only cartridge/asset mounting + isolated per-title save/log sandboxes** (`bwrap`/overlay pattern); and (3) keep **GPL/MIT/Apache core launchers cleanly decoupled from `CC BY-NC-SA` or proprietary third-party runners**.

## 2. Sega Model 3 Architecture & Emulation Landscape (2025–2026)

### 2.1 Hardware Profile & Timing Constraints

Sega Model 3 (`1996`–`1999`) combined a **PowerPC** main CPU, Lockheed Martin **Real3D Pro-1000** 3D rasterizer (multi-pass transparency compositing, hardware scroll fog, 2D tilegen layers), **SCSP** audio plus **DSB1/DSB2** MPEG/music boards, optional **4-speaker surround** cabinets, force-feedback **drive boards**, and fiber-optic **net boards** outputting native **`496x384`** resolution at **`57.524 Hz`**. Because no public vendor hardware manuals exist, every emulator relies on clean-room reverse engineering ([trzy/Supermodel](https://github.com/trzy/supermodel)).

### 2.2 Supermodel vs. Supermodel-VK vs. Super3 vs. Keisho

| Project | Platforms & Renderers | Key Technical Characteristics (2025–2026) | Best Fit / Trade-Offs |
| --- | --- | --- | --- |
| **`trzy/Supermodel`** | Windows (MSYS2/GCC or VS 2026), Linux, macOS; **OpenGL + SDL2** | Canonical Model 3 codebase (`2003`–`2026`); `SDL2_net` LAN link play built in by default; automated GitHub CI builds ([GitHub](https://github.com/trzy/supermodel)). | High compatibility reference; OpenGL-only upstream lacks native Vulkan/VRR polish on modern displays. |
| **`Supermodel-VK`** | Windows, Linux, macOS (Oct 2026 fork synced with upstream) | **Vulkan** backend, exclusive fullscreen **VRR/G-SYNC** at exact **`57.524 Hz`**, true widescreen frustum expansion, `2x`/`4x` MSAA, FXAA, multi-pass CRT shader ([r/emulation Oct 2026](https://www.reddit.com/r/emulation/comments/1x9pl8c/supermodelvk_a_vulkanfocused_supermodel_fork_sega/)). | Best desktop visual/timing fidelity on VRR monitors; community fork (unsigned on macOS, requires `xattr -c -r`). |
| **`Super3`** | **Android** (`izzy2lost/Super3`, based on `trzy/Supermodel` + `DirtBagXon` ARM fork) | Native `496x384` + `2x`–`8x` integer scaling, `-wide-screen`/`-wide-bg`, experimental multi-pass Enhanced Real3D, 10 save-state slots with thumbnails, on-screen wheel/touch controls, Android SAF export ([GitHub](https://github.com/izzy2lost/Super3)). | Validates Model 3 playability on mobile ARM64; Enhanced Real3D taxes lower-end mobile GPUs. |
| **`Keisho`** (ex-`sm2-emu`) | Linux (**Batocera-first**, AppImage), macOS (MoltenVK); **Vulkan, OpenGL, GLES, Software** | Unified **Model 1 + Model 2 (2/2A/2B/2C) + Model 3** (Nov 2026); **PowerPC JIT on `arm64` & `x86-64`**; `163` sets (`52/54` Model 3 playable); drive/net/DSB1/DSB2 + 4-speaker surround; `model3_async = true`; `software_slow_cores = true` for big.LITTLE; `90`–`110 MB` RAM ([GitHub](https://github.com/Keisho-Emu/Keisho)). | Strongest unified Sega Model 1–3 architecture for Linux/Batocera & ARM64 SBCs; rapid new codebase (Model 1/2 CPUs remain single-threaded interpreters). |

## 3. Modern x86 Arcade Preservation: `lindbergh-loader`, `windowsarcadeloader` vs. TeknoParrot & MAME

### 3.1 Why Modern x86 Cabinets Use Loaders Instead of Full Emulators

From Sega **Lindbergh** (Pentium 4 + GeForce 6800/7800 + Linux) through **RingEdge / RingWide / ALLS** (Windows Embedded x86/x64), arcade cabinets became locked-down PCs differentiated by **JVS I/O boards, USB security keychips, card readers, network dongles, and vendor-specific NVIDIA OpenGL/Direct3D shaders**. Running them in **MAME (`0.282`–`0.289`, GPL-2.0-or-later)** via full x86 + GPU software emulation is impractical at full speed, so preservation relies on **API/syscall/I/O compatibility loaders**:

- **`lindbergh-loader` (`v2.1.1` Oct 2025 → `v2.1.4` Feb 2026)**: Runs native 32-bit Linux Lindbergh ELF binaries directly on modern 64-bit Linux hosts (AppImage `107 MB`, Flatpak `5.34 MB`, `build.tar.gz`), emulating JVS, security keychips, and card readers ([GitHub Releases](https://github.com/lindbergh-loader/lindbergh-loader/releases)).
  - Key 2025–2026 milestones: **Zink** bundled in AppImage (fixing Steam Deck / AMD Vulkan translation) + on-the-fly Mesa version switching (`v2.1.1`), **non-NVIDIA shader-patching fix** (`v2.1.3`), **Virtual Card files** (`ID4`/`ID5`), WiiRemote & 2P on-screen crosshairs (`HOD4`/`RAMBO`), preliminary gamepad force-feedback, `2P`–`4P` LAN link play (*Harley*, *R-Tuned*, *Hummer*, *Sega Race TV*, *2 Spicy*, *ID4*/*ID5*), and `4:3` `640x480` CRT rendering for *OutRun* (`v2.1.4`).
- **`windowsarcadeloader` vs. TeknoParrot**: Historically, Windows-based arcade dumps (RingEdge/ALLS/Taito Type X) leaned on **TeknoParrot** (closed-source core with Patreon-gated newer titles). By late 2026, open-source community efforts (e.g., **`windowsarcadeloader`**, GPL-3.0) paired with Rust launchers (`rea-launcher-sdk`) demonstrated full open-source execution of modern Windows arcade titles under Wine/Linux and Windows—including Mesa shader translation for NVIDIA-authored shaders, atomic card-file writes (`card.ic.bak` to prevent save corruption on exit), and `XAudio2` audio routing ([rea-teknoparrot-initial-d-series](https://github.com/akitaonrails/rea-teknoparrot-initial-d-series)).

### 3.2 License & Legal Hygiene Pattern (Verified Nov 2026)

`lindbergh-loader`'s **`CC BY-NC-SA 4.0`** license is **non-commercial and GPL-incompatible** ([RESEARCH.md, Nov 2026](https://github.com/akitaonrails/rea-teknoparrot-initial-d-series/blob/main/docs/RESEARCH.md)). Clean open-source arcade frontends handle this with three strict rules:

1. **Zero game dumps, BIOS files, or keychip secrets** in the launcher repository or packages.
2. **Never redistribute `CC BY-NC-SA` loaders inside GPL/MIT packages**—invoke user-initiated, pinned-commit local builds or user-supplied runner paths instead.
3. **Read-only dump mounting (`bubblewrap` / `bwrap`) + private per-game save/log directories** so crashes or card-write bugs never corrupt pristine arcade archives.

## 4. Concrete Architectural Lessons for ROC Arcade (`#28437`)

1. **VRR-Aware Fractional Frame Clocks (`57.524 Hz` Lesson)**: Do not assume every arcade cabinet or ROC Arcade cartridge runs at an integer `60.000 Hz`. Expose a rational frame-rate contract (`fps_num / fps_den`) from cartridges to the ROC Arcade host so VRR displays pace natively without `4%` speed drift or audio pitch skew, while falling back cleanly to fractional cadence or audio-synced resampling on fixed `60 Hz` panels.
2. **Thread-Pipelined Rendering & `big.LITTLE` Scheduling (`Keisho` Lesson)**: `Keisho`'s `model3_async = true` (building the next frame's scene walk on a worker thread) and `software_slow_cores = true` (offloading software drawing to efficiency cores so main simulation stays on performance cores) map cleanly to mobile/ARM64 ROC Arcade hosts (Android phones, Steam Deck, Apple Silicon).
3. **Atomic Save-Card Persistence (`card.ic.bak` Lesson)**: Arcade cabinets save progress atomically at the end of a credit/run; abrupt `Alt+F4` or power loss during a save corrupts state. ROC Arcade cartridge storage APIs should enforce **write-temp-fsync-rename** atomic persistence and defer window-close termination until an in-flight save completes.
4. **Strict Runner / License Isolation for ROC Arcade Frontends**: Keep `doc/roc-arcade-program/` core runtimes permissively/cleanly licensed and treat external emulators or compatibility loaders (`Supermodel`, `Keisho`, `lindbergh-loader`, `Flycast`, `MAME`) strictly as **out-of-process, user-configured runners** isolated with read-only media mounts (`bwrap`/`gamescope` on Linux) and clean input/exit lifecycle hooks.

## 5. Related Research Catalog Entries

- [Flycast `v2.5`–`v2.7` (2025–2026): Dreamcast/NAOMI Multi-Screen, GGPO Battle Cable, and DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- [Dolphin `2603`–`2609` (2026): Triforce Arcade Mainline, Android Vulkan, and Buildbot Security](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
- [Batocera Linux `v43` Glasswing to `v44` Malachite: Wayland `labwc`, Lightguns, and Cabinet Appliance Architecture for ROC Arcade](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
- [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards (2025–2026): 1-Frame I/O, 4-Slot Cartridges, and 60 Hz Cabinet Contracts](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [86Box `v5.0`–`v6.0` (2025–2026): Low-Level x86 Preservation, Windows ARM64, Roland DMCA Takedown, Bus Factor, and GPLv2 Boundary vs. DOSBox Staging](./86box-v50-to-v60-2025-2026-low-level-x86-preservation-windows-arm64-roland-dmca-takedown-bus-factor-and-gplv2-boundary-vs-dosbox-staging-for-roc-arcade-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 6. Primary Sources

| Source | Focus | URL |
| --- | --- | --- |
| `trzy/Supermodel` (GitHub) | Official Sega Model 3 emulator (`2003`–`2026`), OpenGL/SDL2/`SDL2_net`, CI builds | https://github.com/trzy/supermodel |
| `izzy2lost/Super3` (GitHub) | Open-source Android Sega Model 3 port (`496x384`, `2x`–`8x`, Enhanced Real3D, SAF) | https://github.com/izzy2lost/Super3 |
| `Supermodel-VK` (Reddit `r/emulation`, Oct 2026) | Vulkan fork with VRR/G-SYNC, exact `57.524 Hz` pacing, MSAA & CRT shader | https://www.reddit.com/r/emulation/comments/1x9pl8c/supermodelvk_a_vulkanfocused_supermodel_fork_sega/ |
| `Keisho-Emu/Keisho` (GitHub, Nov 2026) | Unified Sega Model 1/2/3 emulator (`Vulkan`/`GL`/`GLES`, `arm64`/`x86-64` PPC JIT, `90`–`110 MB` RAM) | https://github.com/Keisho-Emu/Keisho |
| `lindbergh-loader` Releases (GitHub, Oct 2025–Feb 2026) | `v2.1.1`–`v2.1.4`: Zink/Steam Deck, Mesa shaders, Virtual Cards, 2P–4P LAN, `4:3` CRT | https://github.com/lindbergh-loader/lindbergh-loader/releases |
| `rea-teknoparrot-initial-d-series` (`RESEARCH.md`, Nov 2026) | `CC BY-NC-SA 4.0` vs. GPL-3.0 boundary, `bwrap`/`gamescope` sandboxing, `windowsarcadeloader` | https://github.com/akitaonrails/rea-teknoparrot-initial-d-series/blob/main/docs/RESEARCH.md |
| `rea-teknoparrot-initial-d-series` (GitHub README) | Atomic `card.ic.bak` writes, Mesa shader translation, clean multi-loader lifecycle | https://github.com/akitaonrails/rea-teknoparrot-initial-d-series |
| MAME Release Tracking (`mac-emu.net`, Dec 2026) | MAME `0.282`–`0.289` (`GPL-2.0-or-later`) preservation baseline | https://mac-emu.net/en/emulators/mame |

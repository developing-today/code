# Atari Lynx (1989, Epyx Handy): Mikey/Suzy Custom Architecture, Hardware Sprite Scaling Blitter, Variable 50–79 Hz Refresh, MiSTer FPGA & Felix Preservation, and ROC Arcade Lessons

- **Category**: `games-and-engines` (Research Library Lane 1)
- **Status**: `completed`
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-03-30`
- **Issue Reference**: `Refs #20785`, `Refs #28437`
- **Applies To**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, handheld/tate orientation UX, fixed-point sprite/blitter pipelines, deterministic frame pacing

## 1. Executive Summary

Released in September 1989 by Atari (originally engineered at Epyx as **Handy** by former Commodore Amiga architects **Dave Needle** and **RJ Mical**), the **Atari Lynx** was the first handheld game console with a backlit color LCD and hardware sprite scaling, distortion, and tilting. Rather than pairing a conventional tilemap PPU with fixed-count hardware sprites (like the Game Boy, Game Gear, or [SNES/Mega Drive](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)), the Lynx used a **two-chip custom CMOS architecture**—**Mikey** (8-bit 65C02 CPU, 4-channel audio, timers, ComLynx UART, LCD DMA) and **Suzy** (16 MHz 16-bit Sprite Control Block blitter + parallel hardware multiply/divide math unit)—sharing **64 KB of 120 ns DRAM**.

For **ROC Arcade (`#28437`)**, the Lynx is a rich architectural case study in:
1. **Command-list ("SCB") framebuffer rendering without tilemaps**: Suzy walks linked Sprite Control Blocks in RAM to render arbitrary-count, hardware-scaled, skewed, and RLE-compressed sprites with per-pixel collision buffers.
2. **Variable refresh rate (50–79 Hz) & modern display friction**: Because Mikey's programmable timers drive LCD refresh directly, games run anywhere from ~50 Hz to ~79 Hz—exposing the exact frame-pacing trade-offs (tearing vs. triple-buffer lag vs. 60 Hz speed lock) that modern Web/Android/CRT arcade hosts must manage.
3. **First-class orientation & ambidextrous input**: Built-in hardware screen flip (`Option 2 + Pause`) plus vertical/tate games (*Klax*, *Gauntlet*) demonstrate why per-game orientation metadata and control remapping belong in the ROC Arcade cartridge manifest rather than global host settings.

## 2. Hardware Architecture & Specifications

| Subsystem | Verified Hardware Specification | Engineering Significance |
| :--- | :--- | :--- |
| **Mikey** (16 MHz custom CMOS) | VLSI `VL65NC02` (Lynx I) / full `65C02` (Lynx II) up to 4 MHz (~3.6 MHz avg); 8 system timers (2 LCD, 1 UART); interrupt controller; LCD DMA driver; 512-byte boot ROM (`lynxboot.img`, CRC32 `0d973c9d`) | Integrates CPU, audio, timers, and serial I/O into one ASIC; 512-byte boot ROM decrypts/boots game cards. |
| **Suzy** (16 MHz 16-bit custom CMOS) | Hardware sprite blitter (SCB linked-list walk, packed/literal 1–4 bpp, H/V flip, scaling, tilting/distortion, clipping, collision buffer, XOR/transparency modes) + parallel math engine (`16×16 → 32-bit` MAC; `32÷16 → 16-bit` divide) | No fixed sprite count limit; enables pseudo-3D scaling (*RoadBlasters*, *Blue Lightning*, *S.T.U.N. Runner*) via planar expansion/shrinking and stretched triangles. |
| **Memory & Media** | 64 KB 120 ns DRAM (shared); ROM cartridges 128 KB–512 KB (1 MB bank-switched) | Framebuffer, collision buffer, SCB lists, and code all share 64 KB DRAM; cartridge reads stream through Mikey/Suzy serial address counters rather than flat CPU-mapped ROM. |
| **Display** | 3.5" backlit color LCD; **160 × 102** pixels (16,320 addressable pixels); 12-bit BRG palette (4,096 colors), 16 simultaneous colors (4 bpp) per scanline; variable refresh **~50–79 Hz** (up to 75+ fps) | Compact 160×102 4 bpp framebuffer (~8 KB) leaves room for double-buffering + collision buffer inside 64 KB DRAM. |
| **Audio** | 4 channels × 8-bit DAC or LFSR-tap PSG (pulse/noise); mono headphone jack on Lynx I, stereo panning on Lynx II (1991) | Flexible hybrid of hardware LFSR chiptune synthesis and direct 8-bit PCM sample playback. |
| **Multiplayer (ComLynx)** | Single-wire daisy-chained serial UART (8E1, up to 62,500 Bd standard / 1,000,000 Bd TurboMode); up to **8 players** | Early handheld LAN networking; deterministic serial lockstep across daisy-chained consoles. |
| **Hardware Revisions** | Lynx I (1989, \$179.99, 6×AA 4–5 hrs, mono) → Lynx II (1991, \$99 standalone, rubber grips, clearer LCD with backlight power-save, stereo) | Demonstrates how backlight power draw (CCFL tube) and BOM cost constrained early color handhelds. |

## 3. Design Trade-offs & Failure Modes

- **Variable Refresh Rate vs. Fixed 60 Hz Modern Displays**: Games freely program Mikey's LCD timers between ~50 Hz and ~79 Hz (and some switch modes mid-game). On modern 60 Hz HDMI/Android/Wasm hosts, every mitigation carries a cost: raw pass-through tears, triple buffering adds input latency, and locking the core to 60 Hz alters game speed and audio pitch.
- **512-Byte Boot ROM Fragility in Emulators**: Real Lynx cartridges rely on the 512-byte encrypted boot ROM (`lynxboot.img`, SHA-1 `E4ED47FAE31693E016B081C6BDA48DA5B70D7CCB`, CRC32 `0d973c9d`). While upstream Mednafen throws an explicit exception if the BIOS is missing or undersized, the libretro `Beetle Lynx` fork silently fills the ROM buffer with `0x88` and continues without error—causing silent boot failures if hosts do not validate BIOS hashes upfront.
- **Per-Game Orientation & Input Drift**: Lynx games include both horizontal titles (with user-toggleable left/right 180° flip) and vertical/tate titles (*Klax*, *Gauntlet* at 90°/270°). As tracked in `MiSTer-devel/Main_MiSTer#745`, lacking per-game orientation/controller config overrides forces players to manually re-toggle rotation every time they launch a tate game.
- **Shared 64 KB DRAM & Bus Contention**: Because CPU, Suzy blitter, and LCD DMA share 64 KB DRAM, heavy overdraw or deep SCB chains stall the 65C02 while Suzy owns the bus—making sprite packing, clipping, and occlusion culling essential for 60 fps gameplay.

## 4. Current Preservation, FPGA & Emulation Landscape (2025–2026)

| Implementation | License & Platform | Strengths | Verified Gaps / Constraints |
| :--- | :--- | :--- | :--- |
| **[`MiSTer-devel/AtariLynx_MiSTer`](https://github.com/MiSTer-devel/AtariLynx_MiSTer)** | GPL-2.0 (MiSTer FPGA + SDRAM) | Plays all official games and most homebrew; 4 savestate slots; 80s rewind (~0.5% slowdown); 4× FastForward; CPU/GPU Turbo; 90°/270° rotation; 240p CRT mode; 2–3 frame LCD flickerblend; ComLynx over `USER_IO[0]` | Custom external homebrew EEPROMs unsupported; requires `boot.rom` (`SHA-1 E4ED47FA...`); per-game orientation configs remain a MiSTer Main feature request (`#745`). |
| **[`laoo/Felix`](https://github.com/laoo/Felix)** | MIT (Windows C++ / CMake) | Actively developed modern cycle-accurate Lynx emulator | Windows-only native build (Wine/Parallels workaround); Android explicitly closed as out-of-scope (`#116`). |
| **[Mednafen](https://mednafen.github.io/documentation/lynx.html) / [Beetle Lynx](https://abdess.github.io/retrobios/emulators/beetle_lynx/)** | GPL (Cross-platform / Libretro) | Broad platform reach (Linux, macOS, Windows, Android via RetroArch); based on K. Wilkins' Handy | Older Handy-derived accuracy; Beetle Lynx silently degrades on missing `lynxboot.img` and omits upstream `lynx.pal` custom 12-bit BRG palette loading. |
| **[`sp00nznet/lynxrecomp`](https://github.com/sp00nznet/lynxrecomp)** | Open-source static recompilation toolkit | Models Suzy SCB blitter (packed/literal, 1–4 bpp, H/V flip, XOR/transparency, math unit) and Mikey timers for static recompilation | Emerging static-recomp research frontier rather than drop-in universal emulator. |

*Fact vs. Inference*: All hardware specifications, BIOS checksums, MiSTer core features/limitations, Beetle Lynx `0x88` silent-degradation behavior, and Felix platform boundaries are verified directly from primary project repositories and documentation.

## 5. Concrete Lessons for ROC Arcade (`#28437`)

1. **Declarative Sprite Command Lists (SCB Pattern) Fit Pure-Functional Roc**: Suzy's linked Sprite Control Blocks map cleanly onto a pure-functional Roc game loop returning an immutable list of draw commands (`position`, `scale_x`, `scale_y`, `tilt`, `palette_index`, `flip`, `collision_mask`) that the Rust/Zig/Wasm host blits deterministically—without forcing tilemap-only constraints.
2. **Per-Cartridge Orientation & Refresh Metadata**: Mirroring the Lynx's horizontal + 90°/270° tate library (`Main_MiSTer#745`) and variable 50–79 Hz refresh rates, ROC Arcade game manifests should declare `orientation` (`landscape` | `portrait` | `flip_180`) and fixed logical tick rate (`60 Hz` canonical) so Android (`id`), desktop, and Wasm hosts auto-rotate and map controls cleanly without tearing or pitch drift.
3. **Fail-Loud Asset & BIOS Integrity Checks**: Avoid Beetle Lynx's silent `0x88` fallback anti-pattern—validate cartridge/runtime asset hashes (BLAKE3/SHA-256) at load time and surface actionable errors immediately.
4. **Compact Indexed Palettes & Optional LCD Persistence Shaders**: The Lynx's 160×102 4 bpp framebuffer + 12-bit palette (and MiSTer's 2–3 frame `Flickerblend` option) show how tiny indexed framebuffers unlock cheap rewind/savestate snapshots (just ~64 KB of state, similar to [WASM-4](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)) and authentic retro visual polish.

## 6. Primary Sources & Related Catalog Entries

### Primary Sources
- [Atari Lynx — Wikipedia](https://en.wikipedia.org/wiki/Atari_Lynx) — Mikey/Suzy specs, 160×102 12-bit BRG display, 4-channel DAC/LFSR PSG audio, ComLynx 8E1 UART, Lynx I vs. Lynx II revisions.
- [MiSTer-devel/AtariLynx_MiSTer (GitHub)](https://github.com/MiSTer-devel/AtariLynx_MiSTer) — FPGA core features, `boot.rom` SHA-1/MD5, 50–79 Hz refresh compensation modes, 80s rewind, Flickerblend, ComLynx `USER_IO[0]`, EEPROM gap.
- [MiSTer-devel/Main_MiSTer Issue #745](https://github.com/MiSTer-devel/Main_MiSTer/issues/745) — Per-game core config need for Atari Lynx tate titles (*Klax*, *Gauntlet*).
- [laoo/Felix (GitHub)](https://github.com/laoo/Felix) & [Issue #116 (Android scope)](https://github.com/laoo/Felix/issues/116) — Modern MIT Windows C++ emulator and mobile scope boundary.
- [Mednafen Atari Lynx Documentation](https://mednafen.github.io/documentation/lynx.html) & [RetroBIOS: Beetle Lynx](https://abdess.github.io/retrobios/emulators/beetle_lynx/) — 512-byte `lynxboot.img` CRC32 `0d973c9d`, `0x88` silent degradation vs. upstream Mednafen exception, `lynx.pal` divergence.
- [sp00nznet/lynxrecomp (GitHub)](https://github.com/sp00nznet/lynxrecomp) — Static recompilation toolkit modeling Suzy SCB blitter, math unit, and Mikey timers.

### Related Catalog Entries
- [GCE Vectrex (1982): Vector Console Architecture, MiSTer FPGA, PiTrex & ROC Arcade Lessons](./gce-vectrex-1982-vector-console-architecture-6809-6522-via-dac-integrator-exec-bios-oct-2026-mister-fpga-pitrex-rp2350-and-roc-arcade-lessons-2026.md)
- [Sharp X68000 (1987): Arcade Workstation Architecture, MiSTer FPGA & ROC Arcade Lessons](./sharp-x68000-1987-arcade-workstation-architecture-68000-cynthia-ym2151-msm6258-cps1-dev-host-nov-2026-mister-fpga-zuiki-x68000z-and-roc-arcade-lessons-2026.md)
- [SNES `PVSnesLib` & Sega Mega Drive `SGDK`: 16-Bit PPU/VDP DMA & Asset Pipeline Lessons for ROC Arcade](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
- [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [MAME 0.285–0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins, CHD Preservation & GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)

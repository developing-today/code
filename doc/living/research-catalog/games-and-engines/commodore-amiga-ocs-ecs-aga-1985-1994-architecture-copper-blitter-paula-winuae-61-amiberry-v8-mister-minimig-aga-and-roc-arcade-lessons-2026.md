# Commodore Amiga (OCS / ECS / AGA, 1985–1994): Copper, Blitter & Paula Architecture, WinUAE 6.1, Amiberry v8, MiSTer Minimig-AGA & ROC Arcade Lessons (2025–2026)

- **Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1-b256-v1`)
- **Last Verified:** 2027-01-02
- **Tracking:** Refs #20785 (ROC Arcade Catalog #28437)
- **Relevance:** ROC Arcade (`doc/roc-arcade-program/`) deterministic display-list/copper-style effects, DMA sprite/blitter budgets, PCM tracker audio, savestate sandboxing, and Android/multi-platform emulator UX

## Executive Summary

The **Commodore Amiga** family (1985–1994; A1000, A500, A2000, CDTV, A600, A3000, A1200, A4000, CD32) paired a Motorola 68000-series CPU with Jay Miner's three-chip custom DMA architecture—**Agnus** (DMA controller, **Copper**, **Blitter**), **Denise/Lisa** (bitplane/sprite video), and **Paula** (4-channel hardware PCM audio and I/O)—evolving across **OCS**, **ECS**, and **AGA** ([Wikipedia: Amiga OCS](https://en.wikipedia.org/wiki/Amiga_Original_Chip_Set), [Amiga FAQ](https://wiki.abime.net/hardware/custom_chipset)). Rather than forcing the CPU to busy-wait on raster beams or mix audio in software, the Amiga offloaded scanline register changes, masked rectangle blitting, and 4-channel DMA sample playback to deterministic coprocessors sharing Chip RAM.

In 2025–2026, the Amiga preservation and emulation ecosystem reached major milestones: **[WinUAE 6.1.0](https://www.winuae.net/2026/12/08/winuae-6-1-0/)** (December 8, 2026) expanded the canonical cycle-exact codebase to native **macOS, Linux, and Windows ARM64 (with JIT)** builds alongside unified sync-pulse PAL/NTSC/ECS/AGA display timing and GDB debugging; **[Amiberry v8.x](https://github.com/BlitterStudio/amiberry/releases)** (March–December 2026) shipped a full **native Android Kotlin/Compose app** (`v8.0.0`), multi-threaded `68020–68060` execution, a `3–7x` faster `1 ulp` Exact FPU core, **11,454 bundled WHDLoad titles**, and strict savestate host-permission sandboxing; and **[Minimig-AGA_MiSTer](https://github.com/MiSTer-devel/Minimig-AGA_MiSTer)** plus low-cost Lattice ECP5 ports ([`icepi-zero-minimig`](https://github.com/m1nl/icepi-zero-minimig), Dec 30, 2026) brought cycle-accurate FPGA AGA + RTG hardware blitting to modern boards.

## Custom Chipset Architecture (OCS → ECS → AGA)

The Amiga's hardware architecture is organized around deterministic **Chip RAM DMA time-slots** governed by `280 ns` color clocks (two `140 ns` low-res pixels or four `70 ns` high-res pixels; [Wikipedia: MOS Technology Agnus](https://en.wikipedia.org/wiki/MOS_Technology_Agnus)):

1. **Agnus (Address Generator & DMA Arbiter):** Original OCS Agnus (`8361`/`8367`, ~21,000 transistors) addressed `512 KB` of Chip RAM; Fat Agnus / ECS (`8372A`/`8375`) expanded this to `1 MB` and `2 MB` (retained by AGA's Alice). Agnus interleaves CPU and custom-chip accesses on alternating cycles, meaning up to 4 bitplanes at lores run with zero CPU bus contention while 5–6 bitplanes or heavy Blitter workloads steal odd CPU cycles.
2. **The Copper (Display-Synchronized Coprocessor):** A minimal 3-instruction (`MOVE`, `WAIT`, `SKIP`, 4 bytes each) DMA state machine inside Agnus that executes synchronously with the CRT electron beam ([Wikipedia: Amiga OCS](https://en.wikipedia.org/wiki/Amiga_Original_Chip_Set)). Games and AmigaOS use Copper lists to:
   - Switch horizontal resolution, bitplane pointers, and color depth mid-frame (e.g., a lores Hold-And-Modify canvas paired with a hires HUD/toolbar).
   - Rewrite palette registers per scanline ("raster bars" and **Sliced HAM / S-HAM**).
   - Multiplex the 8 hardware sprites vertically or even horizontally on the same scanline.
   - Chain Blitter operations asynchronously without interrupting the 68000.
3. **The Blitter:** A word-aligned (`16-bit`) parallel DMA logic engine supporting up to three source channels (`A`, `B`, `C`) and one destination (`D`) with programmable boolean **minterms** (e.g., cookie-cut sprite masking `D = (A AND B) OR (NOT A AND C)`), `0–15` pixel barrel shifting, ascending/descending overlap handling, patterned Bresenham line drawing, and horizontal span polygon filling.
4. **Denise (OCS/ECS) / Lisa (AGA):** Fetches `1–5` bitplanes (`2–32` colors from a 12-bit 4,096-color OCS palette), plus a 6th bitplane for **Extra Halfbrite (EHB, 64 colors)** or **Hold-And-Modify (HAM, 4,096 simultaneous colors)**, Dual Playfield hardware parallax, 8 sprites, quarter-pixel smooth scrolling, and hardware collision registers. AGA (`A1200`/`A4000`/`CD32`) widens palette depth to 24-bit RGB, 8 bitplanes (`256` colors / `HAM8` up to `262,144` colors), and 32/64-bit fetch modes.
5. **Paula (Audio, Interrupts & I/O):** Four independent DMA-driven **8-bit PCM** channels with 65 hardware volume levels and arbitrary period-based sample rates (~20 Hz–29 kHz), paired into hard-panned stereo (channels 0/3 left, 1/2 right), spawning the `.MOD` ProTracker music format. Paula also handles interrupts, floppy MFM DMA, UART/MIDI (`31,200` bps), and mouse/joystick I/O, remaining functionally unchanged across all Commodore models.

## Design Trade-Offs & Classic Failure Modes

- **Bitplane (Planar) vs. Chunky Framebuffers:** Planar bitplanes excelled at 2D parallax, cookie-cut Blitter objects ("BOBs"), and low-bitdepth palette tricks, but made per-pixel 3D texture mapping (e.g., *Doom*-era raycasters) expensive without chunky-to-planar (`c2p`) conversion passes or RTG cards (Picasso96) / CD32's Akiko chip.
- **PAL 50 Hz vs. NTSC 60 Hz Fragmentation:** Most European Amiga arcade games targeted `320x256` @ `50 Hz` PAL; running them on `320x200` @ `60 Hz` NTSC clipped the bottom 56 lines or ran 20% fast unless explicitly coded for dual-standard Copper/timing tables.
- **OS Multitasking vs. Hardware Banging:** Although AmigaOS (`Exec`/`Intuition`) offered true preemptive multitasking, most commercial games killed the OS (`Forbid()`/`Disable()`) to claim all Chip RAM and custom registers directly—creating severe compatibility breakage across `68000`→`68020`→`68060` caches, Fast RAM, and Kickstart `1.3`→`3.1`. The modern **WHDLoad** ecosystem resolves this via per-game slave patches (`11,454` entries bundled in Amiberry).
- **Savestate & Host-Bridge Security Risks:** Because Amiga emulators expose host directory mounts (`uaehf`), TCP/IP (`bsdsocket.library`), and native-code hooks, unsandboxed savestates can become a host escape vector—a real failure mode explicitly hardened in Amiberry's 2026 release (`#2989`).

## Current State: 2025–2026 Emulation & FPGA Ecosystem

| Platform / Emulator | Current Milestone (2025–2026) | Accuracy & Performance | Cross-Platform / Mobile / FPGA Notes |
| :--- | :--- | :--- | :--- |
| **[WinUAE 6.1.0](https://www.winuae.net/2026/12/08/winuae-6-1-0/)** | Released Dec 8, 2026 | `100%` cycle-exact A500 ([Features](https://www.winuae.net/features/)); improved 68020/6888x cycle-exact, full ECS Denise Superhires, unified sync-pulse PAL/NTSC/ECS/AGA display, GDB debugger | **Native macOS & Linux** from same source tree + **Windows ARM64** with JIT; QEMU 11 PPC emulation |
| **[Amiberry v8.x](https://github.com/BlitterStudio/amiberry/releases)** | `v8.0.0` (Mar 2026) + late-2026 updates ([amiberry.com](https://amiberry.com/)) | WinUAE core + ARM64/x86-64 JIT; multi-threaded `68020–68060` CPU thread (`#2641`); `1 ulp` double-double Exact FPU (`3–7x` faster than softfloat, `#2643`) | **Native Android (Kotlin/Compose)** & Android TV (`#1768`), iOS native, Dear ImGui desktop (ARM64/x64/RISC-V/LoongArch64), libretro core; `11,454` WHDLoad DB + savestate host-permission sandbox (`#2989`) |
| **[Minimig-AGA_MiSTer](https://github.com/MiSTer-devel/Minimig-AGA_MiSTer)** | Active MiSTer FPGA + Dec 30, 2026 ECP5 port ([`icepi-zero-minimig`](https://github.com/m1nl/icepi-zero-minimig)) | Hardware-level OCS/ECS/AGA (`A500`/`A600`/`A1200`/`A4000`/CDTV/CD32), RTG up to `1920x1080` with hardware blitter | Emulates A2065 Zorro II Ethernet (`~500 KB/s` on 68020), AROS Kickstart ROM, `MiSTerFileSystem` host share |

## Concrete Lessons for ROC Arcade (`#28437`) & `developing-today/code`

1. **Declarative Per-Scanline / Per-Band Effects ("Virtual Copper Lists"):** Rather than forcing Roc cartridge code to mutate GPU state imperatively mid-frame, ROC Arcade's host renderer can expose a compact, pure-data **Copper-inspired raster command list** (palette swaps, parallax scroll offsets, split-screen HUD viewports) that the host applies deterministically per scanline/band—giving cartridges iconic 16-bit visual richness while keeping Roc game logic pure and serializable.
2. **DMA-Budgeted Blitter & 4-Channel Tracker Audio:** Amiga's Paula demonstrates how far 4 hardware-mixed PCM channels + compact `.MOD`-style pattern tables go for tiny cartridge footprints (`< 256 KB`). Adopting a deterministic sample-tracker audio primitive in ROC Arcade minimizes WASM/Android asset bloat while guaranteeing bit-identical replay.
3. **WHDLoad-Style Declarative Hardware Profiles:** Amiberry's `11,454`-entry WHDLoad database proves the value of separating **cartridge metadata/capability manifests** (resolution, refresh rate, input bindings, memory tier) from cartridge code—directly applicable to ROC Arcade catalog manifests (`#28437`).
4. **Savestate Capability Sandboxing (Amiberry `#2989` Lesson):** Never serialize host file paths, network handles, or elevated host capabilities inside portable cartridge savestates; validate every restored state against the current host sandbox policy before resuming execution.
5. **Android First-Class Controls:** Amiberry `v8.0.0`'s move to a native Kotlin/Compose UI with virtual joystick overlays and `SDL_GameControllerDB` mirrors the exact mobile ergonomics needed for `id` / ROC Arcade on Android.

## Related Catalog Entries

- [Sharp X68000 (1987): 68000 Arcade Workstation, Cynthia, YM2151, CPS-1 Dev Host & MiSTer FPGA](./sharp-x68000-1987-arcade-workstation-architecture-68000-cynthia-ym2151-msm6258-cps1-dev-host-nov-2026-mister-fpga-zuiki-x68000z-and-roc-arcade-lessons-2026.md)
- [Atari Lynx (1989): Handy Architecture, Mikey/Suzy Sprite-Scaling Blitter & Variable Refresh](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md)
- [Bandai WonderSwan Color / SwanCrystal (1999–2002): NEC V30MZ, Dual Orientation & 75 Hz](./bandai-wonderswan-color-swancrystal-1999-2002-handheld-architecture-nec-v30mz-aswan-sphinx-dual-orientation-75hz-mister-fpga-ares-wonderful-toolchain-and-roc-arcade-lessons-2026.md)
- [PC Engine / TurboGrafx-16: HuC6280 MMU, VDC, Wavetable PSG & Homebrew Architecture](./pc-engine-turbografx16-huc6280-mmu-vdc-wavetable-psg-and-huc-pceas-homebrew-architecture-lessons-for-roc-arcade-2026.md)
- [MSX / MSX2 (V9938): openMSX 21–22, MSXgl 1.5, Slot ABI, VDP Blitter & Deterministic Replay](./msx-msx2-v9938-openmsx-21-to-22-and-msxgl-15-standardized-slot-abi-vdp-blitter-and-deterministic-replay-for-roc-arcade-2026.md)
- [GCE Vectrex (1982): 6809 Vector Console, 6522 VIA DAC Integrator, PiTrex RP2350 & MiSTer FPGA](./gce-vectrex-1982-vector-console-architecture-6809-6522-via-dac-integrator-exec-bios-oct-2026-mister-fpga-pitrex-rp2350-and-roc-arcade-lessons-2026.md)

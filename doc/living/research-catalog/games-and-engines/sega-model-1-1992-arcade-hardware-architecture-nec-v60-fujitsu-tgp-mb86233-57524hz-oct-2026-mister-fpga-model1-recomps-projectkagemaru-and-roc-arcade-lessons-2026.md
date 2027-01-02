# Sega Model 1 (1992–1994) Arcade Hardware Architecture: NEC V60, Fujitsu TGP `MB86233`, `57.524 Hz` Timing, Oct 2026 MiSTer FPGA Core, and Dec 2026 Static Recompilation (`model1-recomps` & `ProjectKagemaru`)

- **Catalog lane:** Lane 1 — Games & Engines
- **Status:** Active research entry (2026; completes the Sega arcade lineage between Super Scaler / System 32 and Model 2 / Model 3 / NAOMI)
- **Last verified:** 2027-01-01
- **Tracking:** `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Relevance to `developing-today/code`:** Establishes architectural and preservation lessons for `doc/roc-arcade-program/`: non-60 Hz (`57.524 Hz`) medium-res (`496×384`, `24 kHz`) display contracts, `30 Hz` simulation-to-`60/120 Hz` render interpolation, deterministic floating-point flags (`-fno-fast-math -ffp-contract=off`), MAME-oracle lockstep fuzzing for RTL/emulator verification, and clean-room bring-your-own-ROM static recompilation.

## Executive Summary

Introduced in 1992 as Sega's first dedicated 3D polygon arcade platform (hosting six titles: _Virtua Racing_, _Virtua Formula_, _Virtua Fighter_, _Wing War_, _Star Wars Arcade_, and _NetMerc_), **Sega Model 1** paired a **NEC V60 (`16 MHz`)** main CPU with **Fujitsu TGP (`MB86233`)** floating-point geometry DSPs, a **Motorola `68000` (`10 MHz`) + `YM3438` + dual `MultiPCM`** sound board, and a **`496×384` `24 kHz` (`57.524 Hz`)** display pipeline running `30 Hz` internal 3D logic.

In **September–December 2026**, Model 1 preservation hit a simultaneous dual inflection point across both FPGA hardware and native static recompilation:

1. **Full-catalog MiSTer FPGA core (`alphanu1/sega-model1-mister`, Sep–Oct 2026):** All six Model 1 titles run on MiSTer FPGA hardware at native frame rate as of October 30, 2026, executing CAPS0ff-decapped `MB86233` microcode, real `Z80` I/O board firmware (`model1io` and `model1io2`), `uPD71051C` USART audio, and _Star Wars Arcade_'s unique MPEG-1 Layer II Digital Sound Board (DSB), validated by millions of MAME-oracle lockstep/fuzz test cases.
2. **Cross-platform & handheld static recompilation (`svera/model1-recomps` & `DanimanX/ProjectKagemaru`, Dec 2026):** Bring-your-own-ROM static recompilers now run Model 1 games natively on macOS, Windows, Linux/Steam Deck, experimental Android (up to `6x` resolution, `48:9` ultrawide, `120 FPS` interpolation, optional ray-traced shadows/reflections), and budget ARM64 handhelds (`ProjectKagemaru` via Zig `0.17.0` + on-device SLJIT ARM64 + OpenGL ES 2.0 in `~95–130 MB` RSS).

## Hardware Architecture & Timing Specification

| Subsystem                     | Sega Model 1 Specification                                                                                                                                                                    | Preservation & Emulation Notes                                                                                                                                                                                     |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Main CPU**                  | NEC V60 @ `16 MHz` (variable-length CISC ISA, ~32 MB address space)                                                                                                                           | Shared lineage with Sega System 32; variable-length decode makes interpreter/DRC validation against MAME essential.                                                                                                |
| **Geometry Coprocessor**      | Fujitsu TGP `MB86233` @ `16 MHz` (4-deep hardware PC stack, 2 RAM banks, custom/IEEE-754 single FP)                                                                                           | Original hardware uses multiple TGP units; MAME and `sega-model1-mister` instantiate one `MB86233` executing CAPS0ff-decapped microcode ROMs.                                                                      |
| **Primary Sound PCB**         | Motorola `68000` @ `10 MHz`, Yamaha `YM3438` FM, dual `Sega MultiPCM` (12-bit interpolated PCM, ~8.5 MB ROMs), `uPD71051C` USART                                                              | _NetMerc_'s `mpr-18134` sample ROM is a known bad dump (all `0xFF`) across all archived sets including MAME.                                                                                                       |
| **Secondary Sound PCB (DSB)** | Z80 driving an MPEG-1 Layer II player with `4 MB` music ROM (_Star Wars Arcade_ only)                                                                                                         | Listens to commands from the sound `68000`; handles _Star Wars Arcade_'s music while the primary board handles SFX (`epr-16471.2`, `mpr-16514.57`, `mpr-16515.58`).                                                |
| **I/O Controller Boards**     | Standard `model1io` (`Z80` @ `4 MHz`, `epr-14869.25`, `93C45` EEPROM); _Wing War_ uses distinct `SEGA_MODEL1IO2` (`TMPZ84C015` Z80+CTC/SIO/PIO, `315-5338A`, `93C46`, `MSM6253`, `EPR-16891`) | `sega-model1-mister` runs real Z80 I/O firmware with zero behavioral fallback—requiring both the game zip and `model1io.zip`/`model1io2.zip`.                                                                      |
| **Display & Frame Cadence**   | `496×384` (4:3, `24 kHz` medium-res CRT) @ **`57.524 Hz`** (`17.38 ms` frame budget); `30 Hz` internal 3D logic                                                                               | Non-60 Hz refresh causes judder on fixed `60 Hz` panels without VRR or `30 → 57.524/60/120 Hz` transform interpolation; `sega-model1-mister` adds a `15 kHz` interlaced scan converter (`15.7`/`15.4`/`15.1 kHz`). |

## Late-2026 Preservation & Recompilation Ecosystem

### 1. `alphanu1/sega-model1-mister` (MiSTer FPGA, Sep–Oct 2026)

- **Lockstep & Fuzzing Methodology:** Rather than hand-tuning RTL against visual glitches, the `MB86233` spike (`M0`) validated every sub-block against MAME's BSD-3-Clause behavioral model (`mb86233.cpp`): `1,885,699` `fp_mul` fuzz cases, `1,968,564` `fp_add` cases, `2,170,367` ALU cases across all 24 decoded + 4 undecoded opcodes, `3,000,000` cases each for AGU, sequencer, register file (`0x00`–`0x3f`), and decoder, `178,399` memory lockstep cases, and `8,000` whole-CPU lockstep retires (`x 7` registers)—catching two real RTL bugs (a truncated source register index and an FP post-path firing on non-FP instruction types) plus three harness bugs before board bring-up.
- **Clean-Room Licensing Discipline:** Explicitly documents `frangarcj/geometrizer` (an AI-driven V60/MB86233 interpreter+DRC project with no license file → all rights reserved) as an external oracle only, copying zero code or test harnesses from it and deriving all harnesses from MAME's BSD-3-Clause model.
- **Hardware Status:** _Virtua Racing_ and _Virtua Formula_ are released MRAs; _Virtua Fighter_, _Wing War_, _Star Wars Arcade_, and _NetMerc_ all play at native frame rate on hardware as of October 30, 2026 (shipped as candidate MRAs until full hardware sign-off).

### 2. Static Recompilation (`model1-recomps` & `ProjectKagemaru`, Dec 2026)

- **`svera/model1-recomps` (Dec 25, 2026):** Extends Mr. Finster's _Virtua Fighter_ static recompilation to _Virtua Racing_, _Star Wars Arcade_, and _Wing War_ across macOS, Windows, Linux/Steam Deck, and experimental **Android**. Users supply their own MAME zips (`vr.zip` + `model1io.zip`, `swa.zip`, `wingwar.zip` + `model1io2.zip`). Adds up to `6x` internal resolution, ultrawide up to `48:9` (anchoring HUD/menus inside the center `16:9` region), `30`/`60`/`120 FPS` modes, free camera, experimental ray-traced shadows/reflections, and experimental 2-player local split-screen + LAN linked cabinets for _Wing War_.
- **`DanimanX/ProjectKagemaru` (ARM64 Handheld / PortMaster):** Targets low-power `aarch64` handhelds (e.g., Anbernic RG34XX, 4× Cortex-A53 @ `1.5 GHz`, 1 GB RAM) using **Zig `0.17.0`** cross-builds (`max GLIBC_2.28`, static `zlib`/`libc++`), on-device **SLJIT ARM64** static recompilation (`vf_map.txt`), a pre-decoded computed-goto `MB86233` compiled with **`-fno-fast-math -ffp-contract=off`** for deterministic float math, an OpenGL ES 2.0 renderer with 8-bit hardware stencil shadows, and ARM64 NEON dirty-row 2D uploads—achieving locked `57.52 FPS` with `60 FPS` 3D interpolation in `~95–130 MB` peak RSS (vs. `~25–50 ms` per frame on the CPU software rasterizer fallback).
- **Supermodel Expansion (Dec 2026):** Reportedly added experimental Sega Model 1 and Model 2 emulation alongside Model 3, drawing partially on MAME's reference code.

## Failure Modes & Design Trade-Offs

- **Single-TGP vs. Multi-TGP Fidelity:** Implementing one `MB86233` (matching MAME) fits comfortably on Cyclone V (DE10-Nano) with margin, but gives up cycle-exact multi-TGP pipeline concurrency present on original PCBs.
- **Floating-Point Determinism Across Compilers:** Recompiling or emulating `MB86233` geometry math without `-fno-fast-math -ffp-contract=off` (FMA contraction) introduces polygon/clipping divergence across `x86_64` and `aarch64`.
- **Two-Zip BIOS Dependency & Bad Dumps:** Requiring separate I/O board firmware (`model1io.zip` / `model1io2.zip`) avoids fragile HLE hacks at the cost of stricter user ROM validation; unarchived/bad ROMs (like _NetMerc_'s `mpr-18134`) remain unfixable without fresh board redumps.

## Concrete Lessons for ROC Arcade (`#28437`) & `developing-today/code`

1. **Decouple Simulation Tick from Display Refresh (`30 Hz` → `57.524/60/120 Hz`):** Like Model 1's `30 Hz` 3D logic interpolated to `57.524`/`60`/`120 FPS` in `ProjectKagemaru` and `model1-recomps`, ROC Arcade cartridges should expose deterministic fixed-tick state snapshots so hosts can interpolate smoothly onto `60`/`120 Hz` and VRR displays without tying game speed to refresh rate.
2. **Ultrawide Safe-Zone HUD Contract:** `model1-recomps`'s `48:9` strategy—widening the 3D frustum while pinning HUD/menus to the center `16:9` safe zone—is a clean layout rule for ROC Arcade's responsive shell across desktop, ultrawide, and Android screens.
3. **Oracle Lockstep Fuzzing for Pure-Roc/Zig/Rust Runtime Verification:** `sega-model1-mister`'s multi-million-case per-unit fuzzing + whole-core lockstep retire gate against a reference oracle is directly transferable to testing Roc Arcade VM/ABI boundaries and deterministic fixed-point/FP math (paired with `-fno-fast-math -ffp-contract=off`).

## Related Catalog Entries

- [Sega Super Scaler (OutRun, X Board, Y Board) Arcade Hardware Architecture](./sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026.md)
- [Sega System 32 & Multi-32 Arcade Hardware Architecture (NEC V60, YM3438, RF5C68)](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md)
- [Sega Model 2, Model 3, and NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- [Supermodel Keisho (Sega Model 3) & Lindbergh Loader x86 Arcade Preservation](./supermodel-keisho-sega-model-3-and-lindbergh-loader-x86-arcade-preservation-2025-2026-57hz-vrr-cc-by-nc-sa-boundary-and-vs-mame-teknoparrot-for-roc-arcade-2026.md)
- [Namco System 22 & Super System 22 Arcade Hardware Architecture](./namco-system-22-and-super-system-22-arcade-hardware-architecture-68020-tms32025-evans-sutherland-tr3-c352-599hz-mame-namcos22-and-roc-arcade-lessons-2026.md)
- [Konami Viper Static Recompilation (`v0.24.10`) — PPC-to-C, Voodoo3 & LANC Netplay](./konami-viper-static-recompilation-v02410-ppc-to-c-voodoo3-lanc-netplay-and-roc-arcade-2026.md)

## Sources

- [`alphanu1/sega-model1-mister` (MiSTer FPGA Sega Model 1 Core, Sep–Oct 2026)](https://github.com/alphanu1/sega-model1-mister/)
- [`svera/model1-recomps` (Sega Model 1 Static Recompilations, Dec 25, 2026)](https://github.com/svera/model1-recomps)
- [`DanimanX/ProjectKagemaru` (Virtua Fighter Model 1 SLJIT ARM64 Port)](https://github.com/DanimanX/ProjectKagemaru)
- [`frangarcj/geometrizer` (V60 & MB86233 Lockstep Reference)](https://github.com/frangarcj/geometrizer)
- [Time Extension — New FPGA Model 1 Emulator Core Runs Sega's Virtua Racing (Sep 10, 2026)](https://www.timeextension.com/news/2026/09/new-fpga-model-1-emulator-core-runs-segas-virtua-racing-with-remarkable-precision)
- [OmniRetro — Supermodel Emulates Sega Model 1 and Model 2 (Dec 11, 2026)](https://omniretro.com/en/emulators/supermodel-model-1-model-2-arcade-machine/)

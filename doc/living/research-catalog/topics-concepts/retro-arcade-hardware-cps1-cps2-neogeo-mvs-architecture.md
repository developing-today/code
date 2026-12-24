# CPS-1 / CPS-2 & Neo Geo MVS Arcade Hardware Architecture

- **Slug**: `retro-arcade-hardware-cps1-cps2-neogeo-mvs-architecture`
- **Category**: `topics-concepts`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [Arcade ROM Encryption, Suicide Batteries & Hardware Preservation](./arcade-rom-encryption-suicide-batteries-preservation.md)
  - [Deterministic Replay Overlays](./deterministic-replay-overlays.md)
  - [MML & WebAudio Chiptune Synthesis](../software-tools/mml-webaudio-chiptune.md)
  - [SDL3 GPU API & Cross-Platform Game Rendering](../software-tools/sdl3-gpu-api-cross-platform-game-rendering.md)
  - [RetroAchievements (`rcheevos`) Memory Triggers & Verification](../protocols-standards/retroachievements-rcheevos-memory-triggers-verification.md)

## 1. Executive Summary

Capcom's **CP System / CP System II (CPS-1 / CPS-2)** and SNK's **Neo Geo MVS (Multi Video System)** defined the 1990s 2D arcade ceiling by pairing a **Motorola 68000** main CPU and a **Zilog Z80** audio coprocessor with custom sprite/tile ASICs and direct ROM-bus graphics streaming. Rather than decompressing sprites into scarce video RAM, both platforms streamed 4-bit-per-pixel indexed tiles directly from masked ROM banks during horizontal scanout, enabling 60 Hz fighting and run-and-gun games with hundreds of large animated sprites.

For `developing-today/code` and the **ROC Arcade Catalog (`#28437`)**, studying CPS-1/CPS-2 and Neo Geo MVS illuminates three architectural constraints that still govern browser/Wasm and Roc arcade hosts: (1) **explicit fixed-budget sprite/tile composition** (no unbounded overdraw), (2) **deterministic 60 Hz scanline/frame stepping** cleanly separated from host audio mixing, and (3) **cartridge/ROM integrity and long-term preservation** without hardware-bound DRM traps.

## 2. Hardware Architecture Comparison

| Subsystem             | SNK Neo Geo MVS (1990)                                          | Capcom CPS-2 (1993)                                           | Architectural Implication                                                          |
| --------------------- | --------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| **Main CPU**          | Motorola 68HC000 @ 12 MHz                                       | Capcom DL-1525 (encrypted 68000) @ 16 MHz                     | Fixed-point 16/32-bit integer simulation; zero floating-point drift                |
| **Audio CPU**         | Zilog Z80 @ 4 MHz                                               | Zilog Z80 (Kabuki DL-030P / standard) @ 8 MHz                 | Isolated audio state machine fed by latch/command queues                           |
| **Sound Hardware**    | Yamaha YM2610 (4 FM + 3 SSG + 7 ADPCM channels)                 | DL-1425 Q1 QSound DSP16A @ 4 MHz (16-ch PCM + spatial pan)    | Decoupled synthesis/DSP clock from video frame clock                               |
| **Video Pipeline**    | LSPC2-A2: 1 non-scrolling FIX layer + 380 sprites (96/scanline) | CPS-A & CPS-B @ 16 MHz: 3 scrolling tile layers + 900 sprites | Tile/sprite composition directly from ROM; strict per-scanline budgets             |
| **Active Resolution** | 320×224 (typically 304×224 visible)                             | 384×224 active (512×262 overscan, 262 scanlines)              | Non-square arcade pixel aspect ratios require integer/aspect-aware scaling         |
| **Color Depth**       | 16-bit palette entries (4,096 on-screen from 65,536)            | 12-bit/4,096 colors on-screen from 24-bit palette; 4-bit/tile | Palette swapping drives character variants and hit-flash effects at zero VRAM cost |
| **ROM Delivery**      | Modular MVS cartridges (up to 716 Mbit via bank switching)      | Modular A+B board pair (up to 322 Mbit / 40.25 MB ROM)        | Operator-swappable games sharing a standardized JAMMA cabinet base                 |

_Verified facts_: Neo Geo's 12 MHz 68HC000, non-scrolling FIX layer, 380 total sprites, 96 sprites per scanline limit, and YM2610 audio are documented in Rodrigo Copetti's [Neo Geo Architecture](https://www.copetti.org/writings/consoles/neogeo/) and [Wikipedia's Neo Geo hardware reference](https://en.wikipedia.org/wiki/Neo_Geo). CPS-2's 16 MHz DL-1525 encrypted 68000, 8 MHz Z80, 4 MHz DL-1425 QSound DSP16A, CPS-A/CPS-B @ 16 MHz, 384×224 active resolution, 900 sprites, 4096 on-screen colors, and 322 Mbit maximum ROM capacity are documented in the [Capcom CP System II specification](https://capcom.fandom.com/wiki/CP_System_II).

## 3. Sprite-Only vs. Layered Tilemap Composition

### Neo Geo MVS: Everything Is a Sprite (Plus FIX)

Unlike CPS-1/CPS-2 or the SNES, the Neo Geo has **no hardware scrolling background tilemaps**. It exposes only:

1. **The FIX layer**: a single static, non-scrolling 40×32 grid of 8×8 tiles pinned on top for HUDs, credit counters, and score displays.
2. **Up to 380 vertical sprite strips**: each sprite is 16 pixels wide and up to 512 pixels tall (32 stacked 16×16 tiles), with hardware horizontal/vertical shrinking (`LSPC2-A2`) and "sticky" chaining so adjacent strips move together as giant bosses or parallax backgrounds.

Because every parallax layer consumes the same 96-sprites-per-scanline budget, Neo Geo developers engineered tight horizontal strip culling and chained background columns. Emulators and modern shaders must respect this scanline limit to avoid rendering artifacts or unintended slowdown differences.

### CPS-1 & CPS-2: Dedicated Scroll Planes + Row-Scroll

Capcom's CPS-A and CPS-B custom ASICs provide three hardware scrolling background planes (8×8, 16×16, and 32×32 tile sizes) plus hardware row-scroll for pseudo-3D floor perspective (iconic in _Street Fighter II_ stages) and up to 900 sprites on CPS-2. Separating HUD/scroll planes from foreground actors simplified parallax and stage effects at the cost of less flexible per-sprite scaling compared to Neo Geo's shrink tables.

## 4. Failure Modes & Preservation Hazards

1. **CPS-2 Suicide Battery Failure**: CPS-2 B-boards stored the 68000 opcode decryption keys in battery-backed volatile SRAM. When the lithium battery died, the board erased its keys and refused to boot. In April 2016, Eduardo Cruz, Artemio Urbina, and Ian Court reverse-engineered the CPS-2 security programming protocol, enabling clean key re-injection ("de-suiciding") and non-destructive preservation (see [Arcade ROM Encryption, Suicide Batteries & Hardware Preservation](./arcade-rom-encryption-suicide-batteries-preservation.md)).
2. **Non-Standard Frame Rates**: CPS-2 runs at ~59.6374 Hz and Neo Geo MVS at ~59.1856 Hz rather than exact 60.000 Hz. Naive browser `requestAnimationFrame` loops locked to 60 Hz cause periodic audio buffer underruns or frame-pacing judder unless dynamic rate control or VRR-aware pacing is used.
3. **Memory-Bus Endianness & Swizzling**: Both platforms use big-endian 68000 main RAM. Host emulators that byte-swap 16-bit words for little-endian x86/ARM speedups break external memory-inspection tools (such as `rcheevos`) unless the host explicitly unswizzles reads.

## 5. Cross-Platform, Wasm & Android Implications

- **Fixed-Point Determinism**: 68000 integer arithmetic guarantees bit-identical simulation across x86_64, ARM64 Android, and `wasm32`, making CPS/Neo Geo-style game loops ideal references for `id-run-v1` deterministic replay verification.
- **Palette-Indexed Rendering in WebGPU / `SDL_GPU`**: Storing 4-bit/8-bit indexed sprite atlases plus a small 1D palette texture in `SDL_GPU` or WebGPU lets Roc Arcade titles reproduce classic hit-flashes, team palettes, and palette-cycling animations with tiny memory footprints (~1–4 MB) suitable for instant Cloudflare Workers/R2 cold loads.
- **Audio Decoupling**: Following the 68000 → Z80 command-latch pattern, Roc Arcade games should emit lightweight audio trigger commands from the deterministic tick into an isolated `AudioWorklet` / native audio thread (see [MML & WebAudio Chiptune Synthesis](../software-tools/mml-webaudio-chiptune.md)).

## 6. Concrete Relevance to `developing-today/code`

- **ROC Arcade Catalog (`#28437`)**: Adopt an explicit per-frame sprite/tile budget and palette-swap pipeline for 2D Roc Arcade entries so every title runs at locked 60/120 Hz on both mobile Android browsers and low-power handhelds.
- **Replay & Leaderboard Integrity**: Model Roc Arcade game state on a fixed-point integer core (68000-style) separated from presentation/audio so `id-run-v1` replays remain bit-exact without float nondeterminism.
- **Operator/Cabinet Ergonomics**: Borrow the Neo Geo MVS multi-slot cartridge and CPS-2 A+B board separation by keeping the **Launchpad** host runtime strictly decoupled from versioned, content-addressed game bundles.

## 7. Primary Citations

- Rodrigo Copetti, [Neo Geo Architecture — A Practical Analysis](https://www.copetti.org/writings/consoles/neogeo/)
- Wikipedia, [Neo Geo Technical Specifications](https://en.wikipedia.org/wiki/Neo_Geo)
- Capcom Database / MAME Research Summary, [CP System II Technical Specifications & 2016 Security Reverse Engineering](https://capcom.fandom.com/wiki/CP_System_II)

# Capcom CP System III (CPS-3) Arcade Hardware Architecture, Suicide-Battery Decryption, 59.599491 Hz Frame Timing, Jotego `JTCPS3` MiSTer FPGA (Aug 2026) & ROC Arcade Catalog (`#28437`) Lessons

- **Lane**: Research Library Lane 1 — Games & Engines (`research-library-lane1`)
- **Series**: `research-library-lane1-b163-v1`
- **Status**: Living Reference (`2026-12-29`)
- **Related Issues**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary & Historical Context

The **Capcom CP System III (CPS-3)** (manufactured 1996–1999) was Capcom's final proprietary 2D arcade system board before the company transitioned to Sega's Dreamcast-derived NAOMI platform ([CP System III — Wikipedia](https://en.wikipedia.org/wiki/CP_System_III)). Unlike contemporaries such as Sega Model 2/3 or Namco System 22 that pivoted aggressively toward 3D polygon rasterization, CPS-3 doubled down on high-frame-rate, high-frame-count 2D sprite animation by pairing a 25 MHz Hitachi SH-2 CPU with a SCSI CD-ROM drive and up to 128 MB of motherboard Flash ROM SIMMs.

Despite shipping only **six commercial titles**—every one of them a 2D fighting game culminating in _Street Fighter III: 3rd Strike_ (May 1999) and _JoJo's Bizarre Adventure: Heritage for the Future_ (September 1999)—CPS-3 remains one of the most consequential pieces of arcade engineering for modern game platforms and the **ROC Arcade Catalog (`#28437`)**. Its architecture, notorious "suicide battery" security cartridge, non-integer `59.599491 Hz` refresh rate, and 2026 preservation milestones—most notably **Jotego's `JTCPS3` MiSTer FPGA beta release (August 21, 2026)** and **MAME `0.289` (July 31, 2026)**—surface concrete lessons for asset-streaming budgets, deterministic fixed-timestep simulation, rollback netcode snapshots, and long-term preservation contracts.

## 2. Verified Hardware Architecture

All specifications below are verified from [CP System III — Wikipedia](https://en.wikipedia.org/wiki/CP_System_III) (last edited November 28, 2026), [MAME `src/mame/capcom/cps3.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/capcom/cps3.cpp), and [Arcade Database (`sfiii2a` / `jojobajr2`)](https://adb.arcadeitalia.net/?mame=sfiii2a).

| Subsystem                 | Verified CPS-3 Specification                                                                                                                                                                          | Architectural Significance                                                                                                                                  |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**              | Hitachi `HD6417099` (SH-2 derivative; MAME `SH7604`) @ `25 MHz`                                                                                                                                       | 32-bit RISC CPU with integrated decryption logic inside the security cartridge; replaced the Motorola 68000 used in CPS-1/CPS-2.                            |
| **System & Video RAM**    | `512 KB` Work RAM, `512 KB` Sprite RAM, `8 MB` Character RAM, `256 KB` Color RAM, `32 KB` SS RAM                                                                                                      | Generous `8 MB` Character RAM allowed dense per-character animation frames to stay resident during combat without mid-round disc seeks.                     |
| **Storage & Boot Media**  | SCSI CD-ROM drive + motherboard Flash ROM SIMMs (variable, up to `8 × 16 MB`)                                                                                                                         | CD contents are rewritten into Flash SIMMs on first installation boot; gameplay executes directly from Flash SIMMs rather than streaming off optical media. |
| **Display & Timing**      | `384×224` standard / `496×224` widescreen (officially used only by _Street Fighter III: 2nd Impact_) @ `59.599491 Hz` (15 kHz 4:3 CRT); unused 24 kHz `512×384` mode documented in `cps3.cpp`         | Exact non-60 Hz refresh requires host-side audio/video resampling or decoupled simulation clocks to prevent frame judder or audio drift.                    |
| **Color & Pixel Formats** | `16,777,216`-color palette (`15-bit` 555 RGB, `32,768` colors on screen, `131,072` pens); `6 bpp` (64 colors) or `8 bpp` (256 colors) sprites/BG tiles; `4 bpp` (16 colors) text overlay              | Mixed `6 bpp` / `8 bpp` + `4 bpp` overlay lets HUD/text stay lightweight while characters consume high-color palettes.                                      |
| **Graphics Pipeline**     | Up to `1,024` hardware-scaled objects; `4` scroll layers + `1` text overlay; LineScroll, LineZoom, framebuffer zooming, color blending; hardware RLE decompression of `6 bpp` / `8 bpp` tiles via DMA | Hardware RLE DMA decompression multiplied effective storage capacity for smooth 60 fps hand-drawn animation frames without stalling the 25 MHz SH-2.        |
| **Audio**                 | Custom `16`-channel `8`-bit stereo PCM sample player                                                                                                                                                  | Replaced CPS-2's QSound DSP; simpler sample-streaming hardware, shifting voice/music quality directly onto Flash SIMM capacity.                             |
| **Security**              | Game-specific security cartridge containing BIOS, SH-2 CPU with integrated decryption, and battery-backed SRAM key                                                                                    | Eliminated bootlegs for nearly a decade, but introduced catastrophic hardware fragility (suicide battery).                                                  |

### Complete Commercial 6-Game Library

Per [CP System III — Wikipedia](https://en.wikipedia.org/wiki/CP_System_III), Capcom released exactly six arcade titles on CPS-3 (all 2D fighting games):

1. _Red Earth_ (_War-Zard_) — November 21, 1996
2. _Street Fighter III: New Generation_ — February 4, 1997
3. _Street Fighter III: 2nd Impact — Giant Attack_ — September 30, 1997 (the sole official title utilizing the `496×224` widescreen mode and the lone title whose boot sequence writes a default decryption key to a dead cartridge)
4. _JoJo's Bizarre Adventure_ (_JOJO's Venture_) — December 2, 1998
5. _Street Fighter III: 3rd Strike — Fight for the Future_ — May 12, 1999
6. _JoJo's Bizarre Adventure: Heritage for the Future_ — September 13, 1999

Capcom ended most CPS-3 technical support on **March 31, 2015**, and ended official security-cartridge battery replacements on **February 28, 2019** ([CP System III — Wikipedia](https://en.wikipedia.org/wiki/CP_System_III)).

## 3. Trade-Offs, Failure Modes & Preservation History

### The Suicide-Battery Failure Mode

CPS-3's defining failure mode was its **active anti-piracy security cartridge**. Each game shipped with a sealed cartridge housing the SH-2 CPU, integrated decryption logic, BIOS, and a per-game decryption key stored in battery-backed SRAM. Any attempt to probe the cartridge—or simply allowing the coin-cell battery to discharge over years in storage—erased the SRAM key and permanently bricked the board until Capcom serviced it (except _2nd Impact_, which uniquely wrote a fallback key on boot).

Other operational failure modes compounded this fragility:

- **Flash SIMM & SCSI CD-ROM degradation**: Aging 1990s SCSI optical drives failed during cold reinstalls, while SIMM socket oxidation caused silent Flash verification failures during the lengthy CD-to-SIMM rewrite cycle.
- **High BOM cost vs. commercial breadth**: Combining custom ASICs, SCSI CD-ROM hardware, high-density Flash SIMMs, and sealed SH-2 security carts made CPS-3 expensive for arcade operators, contributing to its short 3-year release window and 6-game catalog compared to Neo Geo MVS or CPS-2.

### Decryption & Preservation Milestones (2007–2026)

- **June 2007 — Andreas Naive's Decryption**: Reverse-engineer **Andreas Naive** cracked the CPS-3 encryption scheme in June 2007, unlocking accurate software emulation in MAME and FinalBurn Alpha/Neo (FBNeo) and laying the foundation for physical hardware preservation ([Coin-Op Collection CPS-3 overview, December 13, 2026](https://www.patreon.com/atrac17/posts/coin-op-present-178070412)).
- **Hardware Preservation (Darksoft SuperBIOS & SCSI2SD)**: Community preservationists developed the **Darksoft SuperBIOS** and multi-game cartridge kits paired with solid-state SCSI2SD / Flash solutions, allowing dead CPS-3 motherboards to boot decrypted images without suicidal battery keys.
- **MAME `0.289` (July 31, 2026) & Fightcade FBNeo**: Both [MAME `cps3.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/capcom/cps3.cpp) ([Arcade Database `sfiii2a`](https://adb.arcadeitalia.net/?mame=sfiii2a), [Arcade Database `jojobajr2`](https://adb.arcadeitalia.net/?mame=jojobajr2)) and [Fightcade FBNeo (`whatsnew.html`)](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html) maintain cycle-conscious emulation and GGPO rollback netplay for _3rd Strike_ and _JoJo's HFTF_, which remain among the most heavily played competitive fighting games worldwide.
- **Jotego `JTCPS3` MiSTer FPGA Beta (August 21, 2026)**: On August 21, 2026, hardware developer Jotego released the `JTCPS3` beta core for MiSTer FPGA featuring _Street Fighter III: 3rd Strike_ ([r/MiSTerFPGA discussion of Jotego's `JTCPS3` beta](https://www.reddit.com/r/MiSTerFPGA/comments/1vuiiyp/3rd_strike_beta_jotego_cps3_core_is_out/)). Notably, _3rd Strike_ became the **largest game ever supported by a Jotego FPGA core**, requiring an **`82,432 KiB`** stream file loaded from SD card to FPGA memory—nearly **2× larger** than CPS-2's _Vampire Savior_ (`45,320 KiB`). This 2026 FPGA milestone empirically proves that CPS-3's qualitative leap over CPS-2 was driven primarily by **ROM/SIMM storage bandwidth, DMA RLE sprite streaming, and 16-channel PCM audio**, rather than complex 3D shading math.

## 4. Exact Timing (`59.599491 Hz`), Rollback Netcode & Cross-Platform Implications

### Non-Integer Frame Timing (`59.599491 Hz`)

CPS-3 outputs at **`59.599491 Hz`** (`16.77867 ms` per frame) rather than `60.000 Hz` (`16.66667 ms` per frame)—a delta of `~0.40 Hz` (~24 frames per minute).

- **Display & Audio Drift**: On fixed `60 Hz` LCD panels (desktop browsers, standard Android phones) or `120 Hz` displays, naively locking game logic to display `vsync` speeds up _3rd Strike_ by `0.67%` and breaks frame-perfect parry windows and audio pitch unless the host uses **VRR/FreeSync** or **dynamic audio rate control (DRC)** with a decoupled fixed-timestep accumulator.
- **Wasm & Android Implications**: In browser Wasm (`requestAnimationFrame`) and Android (`Choreographer` / `SurfaceView`), host refresh rates vary across `60 Hz`, `90 Hz`, `120 Hz`, and `144 Hz`. Emulators and native arcade runtimes targeting CPS-3-style precision must separate **canonical simulation ticks** (fixed-point integer or rational tick rates, e.g., `59.599491 Hz` or `60 Hz` exact) from **presentation frames**, while keeping rollback state snapshots deterministic across x86_64, ARM64 Android, and Wasm32.

### Rollback Netcode & Snapshot Budget

Fighting games in the CPS-3 tradition rely heavily on **GGPO-style rollback netcode** (as proven daily on Fightcade FBNeo). CPS-3's memory map highlights a vital architectural split for rollback-ready engines:

- **Mutable Simulation State is Small**: CPS-3 Work RAM (`512 KB`), Sprite RAM (`512 KB`), Color RAM (`256 KB`), and SS RAM (`32 KB`) total roughly `1.3 MB` of mutable RAM—and an engine built cleanly from scratch (unlike a full-machine emulator) only needs to snapshot **logical gameplay state** (a few kilobytes of fighter positions, hitboxes, frame counters, meter values, and RNG seeds).
- **Immutable Asset Payload is Huge**: The `82,432 KiB` (~80.5 MB) _3rd Strike_ asset footprint and `8 MB` Character RAM never belong inside rollback snapshots; they must remain strictly immutable, content-addressed, and memory-mapped or GPU-resident so rollback frames never touch asset decompression or allocation paths.

## 5. Concrete Lessons for the ROC Arcade Catalog (`#28437`)

Applying CPS-3's verified hardware constraints and 2026 FPGA/emulation lessons directly to `developing-today/code`'s **ROC Arcade Catalog (`#28437`)** yields five actionable design rules:

1. **Enforce a Strict Split Between Immutable Asset Packs and Tiny Rollback Snapshots**: Model ROC Arcade game cartridges after CPS-3's Flash SIMM vs. Work RAM boundary. Keep sprite atlases, RLE/compressed sheets, and PCM banks in immutable content-addressed bundles, while constraining per-tick pure Roc simulation state to a compact, deterministic value (`< 64 KB` ideal for fighting/action titles) so rollback and replay serialization stay sub-millisecond on Wasm and Android.
2. **Adopt Mixed Color-Depth / Layer Contracts**: CPS-3's combination of `4 bpp` HUD/text overlay + `6 bpp`/`8 bpp` indexed sprites + `4` scroll layers + `1,024` hardware-scaled objects gives ROC Arcade's 2D renderer a proven target ceiling. Defining explicit per-layer budgets (overlay text, parallax backgrounds, scaled sprites, LineScroll/LineZoom effects) prevents shader bloat while enabling authentic 1990s high-craft 2D fighting visuals.
3. **Never Tie Simulation Logic to Host `vsync` Frequency**: Just as CPS-3's `59.599491 Hz` hardware clock diverges from `60 Hz` / `120 Hz` displays, ROC Arcade's host platform layer should drive simulation with a deterministic rational timestep (`tick_hz`) declared in each game's manifest, decoupling pure Roc `step` calls from variable Android/Wasm refresh rates.
4. **Design for Zero-DRM Preservation from Day One**: CPS-3's suicide-battery crisis is a cautionary tale against coupling runtime execution to ephemeral keys or online servers. ROC Arcade cartridges should ship with open, verifiable integrity hashes (e.g., SHA-256 / BLAKE3 manifests) and zero hardware-locked decryption, ensuring every catalog title remains playable decades later.
5. **Pre-Stage / Decompress Assets at Load Time, Never Mid-Frame**: CPS-3's CD-to-Flash SIMM install step eliminated optical seek stalls during gameplay, and hardware RLE DMA kept frame times flat. On Wasm and Android, ROC Arcade hosts should pre-decompress or asynchronously stage sprite sheets and PCM audio buffers between rounds/scenes so active gameplay frames remain allocation-free.

## 6. Verified Facts vs. Engineering Inferences

- **Verified Facts (Primary Sources)**: All CPS-3 hardware specs (`HD6417099` @ `25 MHz`, RAM sizes, `384×224` / `496×224` resolutions, `1,024` scaled objects, `16`-ch `8`-bit PCM, 6-game release list and dates, 2015/2019 Capcom support end dates, `59.599491 Hz` refresh rate in MAME `0.289`, Andreas Naive's June 2007 decryption, and Jotego's August 21, 2026 `JTCPS3` beta with an `82,432 KiB` _3rd Strike_ stream file vs. `45,320 KiB` for _Vampire Savior_) are directly verified from the cited sources below.
- **Engineering Inferences & Recommendations**: Section 5's `< 64 KB` pure-Roc rollback snapshot target, manifest-declared rational `tick_hz`, and pre-staged asset loading contracts are architectural recommendations synthesized for `developing-today/code` (`#28437`), not claims about existing repo code.

## 7. Primary Sources & Cross-References

### Primary External Sources

- [CP System III — Wikipedia (last edited Nov 28, 2026)](https://en.wikipedia.org/wiki/CP_System_III)
- [MAME `src/mame/capcom/cps3.cpp` (master)](https://github.com/mamedev/mame/blob/master/src/mame/capcom/cps3.cpp)
- [Arcade Database — _Street Fighter III: 2nd Impact_ (`sfiii2a`, MAME `0.289`)](https://adb.arcadeitalia.net/?mame=sfiii2a)
- [Arcade Database — _JoJo's Bizarre Adventure: Heritage for the Future_ (`jojobajr2`, MAME `0.289`)](https://adb.arcadeitalia.net/?mame=jojobajr2)
- [Fightcade FBNeo `whatsnew.html`](https://github.com/fightcadeorg/fightcade-fbneo/blob/master/whatsnew.html)
- [Coin-Op Collection — CPS-3 Preservation & Hardware Overview (Dec 13, 2026)](https://www.patreon.com/atrac17/posts/coin-op-present-178070412)
- [r/MiSTerFPGA — Jotego `JTCPS3` _3rd Strike_ Beta Release & `82,432 KiB` Stream Size (Aug 21, 2026)](https://www.reddit.com/r/MiSTerFPGA/comments/1vuiiyp/3rd_strike_beta_jotego_cps3_core_is_out/)

### Related Lane 1 Catalog Documents

- [Neo Geo MVS/AES and Capcom CPS-1/CPS-2 Arcade Hardware Architecture (2026)](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
- [Neo Geo Fix Layer and CPS Sprite Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
- [MAME 0.285–0.289 and FBNeo/Fightcade 2026: C++20, Lua Plugins, CHD Preservation & GGPO Arcade Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
- [GGPO Rollback Netcode: Determinism, Snapshot & Audio Costs (2026)](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
- [Ikemen GO v1.0 (2026): MIT Fighting Arcade Engine, ZSS/Lua, Vulkan, Rollback Netplay & Android for ROC Arcade](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md)
- [Sega Model 2, Model 3, and NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- [Flycast v2.5–v2.7 (2025–2026): Dreamcast/NAOMI Multiscreen, GGPO, Battle Cable & DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)

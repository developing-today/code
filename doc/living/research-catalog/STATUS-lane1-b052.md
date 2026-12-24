# Research Library Status — Lane 1 (`games-and-engines`) — Batch `b052`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Published At**: `2026-12-24T06:20:00Z`
- **Base Commit**: `673b7e99ab026c0e2eb85057520d6653fce0d60c`
- **Bundle**: `research-library-lane1-b052-v1`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed & Refreshed Items (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh` | Game Engines | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `godot-45-to-47-...`, `godot-48-embedded-2d-editing-and-allocation-free-physics-for-roc-arcade-tools` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | Godot `4.8` (Dec 10, 2026) delivers allocation-free physics queries (>10x faster), 16k-node scene tree speedup (`3,134 ms -> 14 ms`), `StreamedTexture2D` mip streaming (512 MB default budget), unified docks, live 2D editing inside the running game, per-line `.tscn` diffs, auto Android/Java SDK manager, split macOS `arm64`/`x86_64` downloads, and `.NET 10` requirement. | Independent Wasm bundle-size benchmark for `4.8` vs. `4.7`; WebXR Android XR runtime testing. |
| `ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026` | Game Engines | `games-and-engines` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `ebitengine-2d-purego-kage-wasm-android-2026`, `ebitengine-210-application-vm-host-guest-harness-for-roc-arcade` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | Ebitengine `v2.10.0` (Sept 8, 2026, Go 1.25+) ships 100% pure-Go desktop builds (zero Cgo on macOS/Linux/BSD/Win), **Application Virtualization (VM)** for host-controlled embedding + headless input injection + frame/audio capture (explicitly supporting CI & AI agents), experimental `exp/shaderprecomp`, and `text/v2` color emoji/BiDi. | `exp/shaderprecomp` API stability and overhead benchmarks on mobile/WebGL. |
| `jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026` | FPGA & Arcade Hardware | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `mister-fpga-vs-software-emulation-...`, `jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | JOTEGO `jtcores`/`JTFRAME` (GPL-3.0) crossed **1,250+ arcade titles** (Sept 2026) with `JTKICAD` PCB schematics, auto-generated `jtbin/game_list`, and `jtsim -s <scene>` verification across MiSTer & Analogue Pocket `openFPGA`; RetroRemake **SuperStation One** ($249 USD, Batch 5) brings open-source Cyclone V + 128 MB SDRAM + 24-bit simultaneous HDMI/CRT output with full MiSTer compatibility. | Next-gen FPGA boards beyond Cyclone V (e.g., MARS FPGA / ReplayOS 2027 readiness for Model 2/3 & Naomi). |

## Starter Drafts Added (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `ebitengine-210-application-vm-host-guest-harness-for-roc-arcade` | ROC Arcade Architecture | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `ebitengine-210-pure-go-desktop-application-vm-and-shader-precomp-2026` |
| `jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade` | ROC Arcade Architecture | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026` |
| `godot-48-embedded-2d-editing-and-allocation-free-physics-for-roc-arcade-tools` | ROC Arcade Tooling | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh` |

## Newly Queued Items for Lane 1 (`lane1-b053+`)

1. **`uxn-varvara-16bit-virtual-machine-and-rom-ecosystem-2026`** (`queued`, priority: high) — Deep-dive Uxn/Varvara (64 KB RAM, 256-byte stacks, tiny portable ROMs, even ported to Analogue Pocket `openFPGA`) as a minimal fantasy-console ABI reference for ROC Arcade.
2. **`neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026`** (`queued`, priority: high) — Sprite/tilemap/sound-chip hardware contracts (fix layer, 380-sprite line limits, YM2610, QSound) that shaped classic 60 Hz arcade feel.
3. **`defold-113-to-115-and-love-12-2026-refresh`** (`queued`, priority: medium) — Refresh Defold & LÖVE 12 late-2026 Wasm/Android/2D shader updates.
4. **`dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026`** (`queued`, priority: medium) — Evaluate DragonRuby GTK (hot-reloading 2D mRuby engine) and Heaps.io (Haxe, Dead Cells/Shiro Games) for 2D arcade hot-reload ergonomics.

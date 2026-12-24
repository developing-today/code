# Research Library Status — Lane 1 (`games-and-engines`) — Batch `b054`

- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b054`
- **Published At**: `2026-12-24T08:38:00Z`
- **Base Commit**: `5f13d238dc0ccd62f0b73696f49dac202eac3389`
- **Bundle**: `research-library-lane1-b054-v1`
- **Tracking**: `Refs #20785`, `Refs #28437`

## Completed Items (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026` | 2D Game Engines & Toolkits | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter`, `defold-113-to-114-and-love-12-late-2026-refresh`, `sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | DragonRuby GTK (`v6.x`, 260 releases) launched a free commercial Web-only **Jam License** (Aug 8, 2026) with live hot-reloading and pure `tick(args)` output lists; Heaps.io pairs Haxe (`4.3.7` / `5.0.0-preview.1`) with WebGL and HashLink (`hl/jit --hot-reload` + `hl/c` AOT native SDL/DX12). | Prototype Roc `State` preservation across live hot-reloads for ROC Arcade. |
| `sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026` | Retro & Classic 3D Arcade Hardware | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `sega-model-naomi-cabinet-linking-and-multiscreen-contracts-for-roc-arcade-starter`, `neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026`, `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | **Supermodel `v0.4`** (Nov–Dec 2026) expanded beyond Model 3 to emulate **Sega Model 1 & Model 2 (2A/2B/2C, ~90 romsets)** with FFB wheel, lightgun, cabinet lamps, and built-in netplay; **Flycast `v2.6`–`v2.7`** (Jan–Aug 2026) added NAOMI multiscreen, mobile OpenGL ES per-pixel rendering, Battle Cable match-code servers, and Android VMU Auto Backup. | Define optional ROC Arcade peripheral/multiscreen host effects and Iroh match-code lobby contract. |
| `gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026` | Visual / No-Code & Hybrid Arcade Engines | `games-and-engines` | `r2` (new) | `2026-12-24` | `2027-06-24` | `declarative-event-sheet-cartridge-authoring-for-roc-arcade-starter`, `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026`, `defold-113-to-114-and-love-12-late-2026-refresh` | `Refs #20785`, `Refs #28437` (staged in `PROPOSED_ISSUES.md`) | GDevelop (open-source, Dec 2026 releases, \$0/\$7.99/mo) and Construct 3 (offline PWA, WebGL/WebGPU 2D, \$0 50-event cap / \$129.99/yr zero royalties) show how condition → action event sheets with JS/TS escape hatches unlock zero-install onboarding. | Draft minimal 15–20 rule Event-Sheet IR that compiles to pure Roc cartridge code. |

## Starter Drafts Added (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter` | 2D Game Engines & Toolkits | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026` |
| `sega-model-naomi-cabinet-linking-and-multiscreen-contracts-for-roc-arcade-starter` | Retro & Classic 3D Arcade Hardware | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026` |
| `declarative-event-sheet-cartridge-authoring-for-roc-arcade-starter` | Visual / No-Code & Hybrid Arcade Engines | `games-and-engines` | `r1` | `2026-12-24` | `2027-03-24` | `gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026` |

## Newly Queued Items for Lane 1 (`lane1-b055+`)

1. **`godot-46-jolt-libgodot-and-accesskit-2026-refresh`** (`queued`, priority: high) — Refresh Godot 4.5–4.6 (default Jolt 3D physics, LibGodot library embedding, AccessKit screen-reader support, typed GDScript `@abstract`, Switch 2 W4 tooling).
2. **`cocos-creator-4-webgpu-and-mcp-headless-cli-2026`** (`queued`, priority: medium) — Evaluate Cocos Creator 4's Vulkan/Metal/WebGL/WebGPU renderer, PinK companion IDE, and headless CLI / MCP agent authoring workflow.
3. **`static-arcade-recompilation-virtua-fighter-and-n64recomp-patterns-2026`** (`queued`, priority: high) — Investigate static binary recompilation (Virtua Fighter / Virtua Fighter 3 Recomp, N64Recomp) vs. dynamic JIT/HLE emulation for 60+ Hz native preservation.
4. **`nesmaker-and-gbdk-2020-bank-switching-cartridge-toolchains-2026`** (`queued`, priority: medium) — Deep-dive NESmaker and GBDK-2020 mapper/bank-switching validation and deterministic ROM budget diagnostics.

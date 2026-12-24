# Aseprite `v1.3.18`–`v1.3.18.7` (Pixel-Art Pipeline & `.aseprite` Binary Format) — Starter Draft

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md](./aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)

## Scope

Quick-start orientation for integrating Aseprite (`v1.3.18`–`v1.3.18.7`, Jul–Dec 2026) into ROC Arcade 2D sprite and tilemap asset pipelines—covering headless CLI power-of-two atlas exports, Lua API v42 hooks, and `.aseprite` binary parser hardening.

## Key Entry Points

- **Upstream Releases**: [aseprite/aseprite Releases](https://github.com/aseprite/aseprite/releases) (`v1.3.18` through `v1.3.18.7`).
- **Pipeline Upgrades**: Modular `dio` encoder (`#5677`), UI/CLI power-of-two sheet sizing (`#5529`, `#5861`), CLI extension install (`#5748`), Lua `beforesave`/`save` events + API v42, and Sprite Sheet JSON escaping/default-path fixes (`#6044`, `#6066`).
- **Security & Parser Floor**: Standardize on `v1.3.18.7+` for the compressed extension path-traversal fix (`#6118`) and mirror its `.aseprite` chunk bounds/tileset-ID/color-chunk checks (`#6207`, `#6168`) in any custom binary loader.

## Next Step

Read the full deep dive in [aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md](./aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md) for the full release breakdown and asset-compiler checklist.

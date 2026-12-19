# ROC Arcade, Utilities & Launchpad Program — Status Ledger

**Branch:** `feat/roc-arcade-census-and-platform-upgrade`  
**Last updated:** 2026-12-19 (Wave 0 start)

## Wave Checklist

| Wave | Scope | Status | Verification Summary |
| --- | --- | --- | --- |
| **Wave 0** | Branch setup, pinned Roc/Zig toolchain, tracking ledgers | `done` | `roc nightly-2026-10-04-130536d` (SRI match) & `zig 0.16.0` installed locally |
| **Wave 1** | 285-app + 37-package + `pkgs/roc` census, bug fixes, multi-platform parity | `pending` | — |
| **Wave 2** | 6 pure Roc shared packages + JS Multi-Replay Overlay engine & viewer tab | `pending` | — |
| **Wave 3** | Upgrade 6 thin games + shallow utilities (`id-utility-kit`) + ID graph integration | `pending` | — |
| **Wave 4** | 8 new flagship end-to-end Roc games (`echo-spire`, `abyss-ledger`, `guildhall-frontier`, `core-arena`, `street-brawler`, `horde-vanguard`, `deck-delver`, `sand-factory`) | `pending` | — |
| **Wave 5** | Super Arcade curation, immutable `cabinet-registry.json`, progressive spreading, per-walk-in copy isolation, Random Cabinet buttons | `pending` | — |
| **Wave 6** | Full metadata/tags manifest, mini arcade cabinet SVG icons, real headless Chrome screenshot suite | `pending` | — |
| **Wave 7** | 4 research dossiers, deduplicated GitHub issues, `.agents/skills/roc-app-factory/SKILL.md`, final audit & push | `pending` | — |

## Live Metrics

| Metric | Baseline | Current |
| --- | ---: | ---: |
| `pkgs/id/apps/` manifests | 285 | 285 |
| `pkgs/id/packages/` Roc libraries | 37 | 37 |
| Apps missing `web/build.sh` | 4 (`atlas-notes`, `eights`, `harbor-hex`, `meeting-planner`) | 4 |
| Apps missing `stdio/main.roc` | 15 | 15 |
| Apps missing `program/main.roc` | 3 (`atlas-notes`, `basalt-borough`, `meeting-planner`) | 3 |
| Apps `<250 LOC` | 40 (excl. 2 services) | 40 |
| Apps declaring `graph` / `graph.read` | 2 | 2 |
| Apps declaring `players` | 8 | 8 |
| Apps with cabinet icons | 0 | 0 |
| Apps with rich genre/tag metadata in `packaged.json` | 0 | 0 |

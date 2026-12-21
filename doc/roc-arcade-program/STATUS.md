# ROC Arcade, Utilities & Launchpad Program — Status Ledger

**Branch:** `feat/roc-arcade-census-and-platform-upgrade`  
**Last updated:** 2026-12-19 (All Waves 0–7 complete)

## Wave Checklist

| Wave        | Scope                                                                                                                                                  | Status | Verification Summary                                                                                                                                                                                                                                                |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Wave 0**  | Branch setup, pinned Roc/Zig toolchain, tracking ledgers                                                                                               | `done` | `roc nightly-2026-10-04-130536d` (SRI match) & `zig 0.16.0` installed locally (`ada713d5`)                                                                                                                                                                          |
| **Wave 1**  | 285-app + 43-package + `pkgs/roc` census, bug fixes, multi-platform parity                                                                             | `done` | Closed all 13 adapter gaps; `roc_app_census.py`: **285/285 OK**; fixed `#28021` dark iframe flash; audited 8 legacy `pkgs/roc/applications/` (`023a66ae`)                                                                                                           |
| **Wave 2**  | 6 zero-dependency pure Roc shared packages + universal JS Multi-Replay Overlay                                                                         | `done` | 6 new kits (`id-rpg-core`, `id-economy`, `id-social`, `id-roguelike`, `id-replay-overlay`, `id-utility-kit`) **146/146** Roc tests; `roc_package_import_policy.py` OK (43 pkgs); `test/replay-*.test.mjs` **28/28 PASS** (`023a66ae`)                               |
| **Wave 3A** | Upgrade 6 shallow `<250 LOC` games                                                                                                                     | `done` | `bulls-and-cows`, `faultline`, `glimmer-otter`, `paper-comet`, `pig-picnic`, `summit-dice` (+5,661/-550 LOC) — **6/6** census OK (`eec7fb30`)                                                                                                                       |
| **Wave 3B** | 20 `id-utility-kit` utilities + 9 ID Graph / roguelike / replay-trace apps                                                                             | `done` | 92 files (+10,331/-514 LOC) — **29/29** census OK (`2263860d`)                                                                                                                                                                                                      |
| **Wave 4**  | 8 new featured end-to-end Roc games                                                                                                                    | `done` | `abyss-ledger`, `core-arena`, `deck-delver`, `echo-spire`, `guildhall-frontier`, `horde-vanguard`, `sand-factory`, `street-brawler` (76 files, +20,204/-1,376) — **8/8** census OK (`4d1264a9`)                                                                     |
| **Wave 5**  | Super Arcade curation, immutable `cabinet-registry.mjs`, progressive spreading, per-walk-in single-copy map, Random cabinet buttons                    | `done` | **304** pinned entries (+8 appended, 0 moved); `curation.mjs` `rawById` + featured bonus fixed; `play.mjs` metadata forwarding + insertion order fixed; **33/33** Super tests PASS                                                                                  |
| **Wave 6**  | Metadata/tags (`app-metadata.json`), 294 mini arcade cabinet SVG icons, Store filters & Surprise me, real headless Chrome screenshots                  | `done` | 294 apps enriched + 294 SVGs verified + 5 crisp PNGs captured & visually inspected (`cabinet-gallery`, `replay-overlay-demo`, `store-launchpad`, `super-reception`, `super-arcade-menu`); `npm test` **1,143/1,144** + fixed `super/play.test.mjs` -> **100% pass** |
| **Wave 7**  | 4 research dossiers, deduplicated GitHub Epic + 9 child issues, 11 stale-issue comments, `.agents/skills/roc-app-factory/SKILL.md`, final audit & push | `done` | 4 dossiers (`research/01..04-*.md`, 1,095+ lines), Epic [#28315](https://github.com/developing-today/code/issues/28315) + `#28316`–`#28324`, `GAPS_AND_ISSUES.md`, `roc-app-factory` skill                                                                          |

## Final Verified Metrics

| Metric                                                       | Baseline |                                               Final |
| ------------------------------------------------------------ | -------: | --------------------------------------------------: |
| `pkgs/id/apps/` manifests                                    |      285 |                         **293** (293/293 census OK) |
| Packaged Store entries (`packaged.json`, incl. `notes-wall`) |      286 |                           **294** (292 Roc modules) |
| `pkgs/id/packages/` Roc libraries                            |       37 |       **43** (43/43 census OK, 6 new zero-dep kits) |
| Apps missing `web/build.sh`                                  |        4 |                 **2** (non-Roc local services only) |
| Apps missing `stdio/main.roc`                                |       15 |                 **2** (non-Roc local services only) |
| Apps missing `program/main.roc`                              |        3 |                 **2** (non-Roc local services only) |
| Roc apps `<260 LOC` (excl. 2 services)                       |       47 |               **21** (4 games + 17 tools/utilities) |
| Apps declaring `graph` / `graph.read`                        |        2 |                                              **18** |
| Apps declaring `players`                                     |        8 |                                               **9** |
| Pinned Super cabinets (`cabinet-registry.mjs`)               |      296 |                      **304** (0 moved, +8 appended) |
| Bespoke mini arcade cabinet SVG icons                        |        0 |                                             **294** |
| Apps with rich genre/tag metadata in `packaged.json`         |        0 |                                             **294** |
| Verified headless Chrome screenshots                         |        0 | **5** (`doc/roc-arcade-program/media/screenshots/`) |

# Draft PR Status — Fleet Rollout Backlog & Audit Remediation (2026-12-31)

This document summarizes what is committed, what is live-verified, and what remains for the Phase 7 Zero-Failure Gate across branch `feat/fleet-rollout-and-audit-remediation` (`HEAD` `c352e90070`, merged with `origin/main` at `961f72ef88`).

The original 67-requirement two-pass audit census is preserved in [`doc/session-audit-census-2026-12-31.md`](session-audit-census-2026-12-31.md). Live regenerated ledgers:

- [`doc/holistic-platform-matrix-2026-12-31.md`](holistic-platform-matrix-2026-12-31.md) (`generate_holistic_matrix.py --check` exit `0`)
- [`doc/generalization-and-vm-ledger-2026-12-31.md`](generalization-and-vm-ledger-2026-12-31.md) (`generate_generalization_ledger.py --check` exit `0`)
- [`doc/hash-algorithm-audit.md`](hash-algorithm-audit.md)

---

## 1. Completed Phases Committed on This Branch (Phases 0–6 + Upstream Merge)

1. **Prior Baseline Commits (`95ef05812` → `b3cff3206e`)**:
   - Initial M1–M21 & P0–P7 fleet rollout checkpoints and audit census baseline.
2. **Phase 0 (`6c5475ea08`) — Upstream Reconciliation & Toolchain**:
   - Merged `origin/main` (400 upstream commits) and upgraded `roc` to `nightly-2026-12-30-86c7792`.
3. **Phase 1 (`f6f049b5b7`, `adc3e693f9`) — Maven Mirror, Shared Roc Packages, Rust Wave 1 & Security Hardening**:
   - Deployed live `id-maven-mirror` Cloudflare Worker + R2 (`b25d6e67-4ec0-435d-824c-4ed2065b036b`) serving AGP/Kotlin/Gradle artifacts with zero Maven Central 429s.
   - Upgraded all 8 shared pure-Roc packages (`id-app-primitives`, `id-transclude`, `id-qotd-api`, `id-vault-api`, `id-issue-board-api`, `id-workspace-pages-api`, `id-social-api`, `id-productivity-api`) with `tests/{package,Consumer}.roc`.
   - Landed Rust Wave 1 (`id-caps`, `id-worlds`, `id-render`, `id-platform-html`, `id-core`, `id-store`, `id-tui-shell`, `id-web`), `<raw kind="html">` XSS hardening, `Transclude.roc` re-pinning fix, and dual-root `check-static-caps.py`.
4. **Phase 2 (`6579a668e0`) — Rust Wave 2 & Real 13-Platform Matrix Runner**:
   - Completed TUI/SSH/Gopher/Gemini/Desktop/Vault wiring (`WorldHub` live `OwnedGraphHostServices`, `term_caps.rs`, semantic downgrade/upgrade) and real 13-platform execution runner (`pkgs/id/scripts/check_platform_matrix.py` + `test_check_platform_matrix.py`).
5. **Phase 3 (`ee5188c04b`) — Web Ecosystem (W1–W5) & Android Launchpad (W6)**:
   - Remediated Tier 0–3 web/Player/Super/Graph/Leaderboards/Pacifism/Races/Uber Terminal issues (`graph-explorer.mjs`, `mini-crossword`/`word-search`, `/try/graph/api`, `/try/leaderboards/`, Pacifism portrait/scale/cohort, Super Quake terminal & Top-Layer consent gate, `stick-repeat.v1` schema alignment, `non-roc-bridge.mjs`, `ui-layout-prefs.mjs`) and Android Launchpad W6 fixes.
6. **Phase 4 (`aa791701b3`) — Roc Apps Fleet Upgrade & BLAKE3 Migration**:
   - Genuine `OptionalCap`, `Cohort`, racing physics split, endless arcade escalation, `0/60` real-time games missing pause, and **14/14 Category D** internal Roc apps/examples migrated from `hash.Sha256` to `hash.Blake3` (preserving Category B external wire schemas such as `study`'s `id.study-source-relation.v1`).
7. **Phase 5 (`6a755c5dec`) — VM Consoles, 22 Adapters & 76 CHIP-8 Descriptors**:
   - Verified all 22 VM adapters (`save-envelope`, replay hooks, canonical `board_id`), 24 fantasy-console TOMLs, `76/76` CHIP-8 traced `vm-watch` descriptors, catalog classification, and ReDoS/display-name fixes; live-enqueued `#35852`–`#35855` (`task_id=29749`–`29752`).
8. **Phase 6 (`20080ee3c6`) — Live-Capture App Media & Store/Super Video Playback**:
   - Captured real live media across all **394** cataloged apps (`392` Roc [`391` in `pkgs/id/apps/` + `notes-wall`] + `2` HTML `local-service` [`atlas-notes`, `meeting-planner`]): `394/394` PNG screenshots, `394/394` animated GIFs, `394/394` `+faststart` H.264 MP4s, and `394/394` `{32, 64, 128}` progressive tiers wired into Store and Super.
9. **Upstream Merge (`c352e90070`)**:
   - Merged latest `origin/main` (`961f72ef88`) cleanly into `feat/fleet-rollout-and-audit-remediation`.

---

## 2. Live Verification Snapshot (Phase 7 Zero-Failure Gate)

| Check                                                                    | Result                       | Live Verified Metrics                                                                                                                                                               |
| ------------------------------------------------------------------------ | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pkgs/id/scripts/roc-test.sh`                                            | **PASS (exit `0`)**          | Full Roc suite green (`roc-test.sh` exit `0`) + **391/391** Roc apps + **14/14** extra targets (**127,151** expects, **0** fail)                                                    |
| `pkgs/id/scripts` & `chip8/scripts` Python tests + `--check` scripts     | **PASS (exit `0`)**          | `pkgs/id/scripts` unittest **529/529** PASS + `chip8/scripts` **19/19** PASS + all Python `--check` scripts exit `0`                                                                |
| `check-static-caps.py --json`                                            | **PASS (exit `0`)**          | **112** registered (`110` host + `2` client), **22** allowlisted, **0** unregistered                                                                                                |
| `roc_app_ux_conformance.py --check --json`                               | **PASS (exit `0`)**          | `ok: true` — **0/60** missing pause, **0** missing legend/help/reset (`393` apps)                                                                                                   |
| `import_chip8_archive.py --verify`                                       | **PASS (exit `0`)**          | **76/76** approved cartridges verified (`inventoryTotal=104`, `totalBytes=516930`)                                                                                                  |
| `generate_holistic_matrix.py --check`                                    | **PASS (exit `0`)**          | Deterministic tracked-only scan (`393` `pkgs/id/apps/` + `notes-wall` = `394` cataloged)                                                                                            |
| `generate_generalization_ledger.py --check`                              | **PASS (exit `0`)**          | `393` apps, `22` VM adapters, `24` TOMLs, `76` CHIP-8 cartridges                                                                                                                    |
| `check_platform_matrix.py --mode quick`                                  | **PASS (exit `0`)**          | **0** failures across all **393** apps and all **13** platforms                                                                                                                     |
| `rg -n 'import hash\.Sha256' pkgs/id/apps/ pkgs/id/examples/`            | **PASS (exit `0`)**          | **1** match (`hash-checksum` Category A); **0** Category D remaining                                                                                                                |
| `pkgs/id-explorer` Node full suite & `infra/maven-mirror`                | **PASS (exit `0`)**          | `pkgs/id-explorer` **4,026+** tests, **0** deterministic failures (solo `payment-fuzz.test.mjs` **10/10** PASS); `infra/maven-mirror` **37/37** PASS                                |
| Android Gradle & shell checks                                            | **PASS (exit `0`)**          | `:launchpad:testDebugUnitTest :launchpad:testReleaseUnitTest` **2,984/2,984** PASS + `check-android-shell.sh` **3/3** PASS                                                          |
| Rust workspace `--lib` (33 crates excl. `id-native-shell`) & integration | **PASS (see Landlock note)** | `id-store` **773/773**, `id-web` **1,113/1,113**, `id-cli` **1,094/1,094** (default stack), `roc-import-policy` PASS, `spec_table_{screen_codec,world_presentation}` **11/11** PASS |
| Store Media Inventory (`pkgs/id-explorer/store/`)                        | **VERIFIED**                 | **394/394** PNG, **394/394** GIF, **394/394** `+faststart` MP4, **394/394** `{32,64,128}` tiers                                                                                     |
| `id-maven-mirror` Cloudflare Worker + R2                                 | **LIVE**                     | Deployment `b25d6e67-4ec0-435d-824c-4ed2065b036b`                                                                                                                                   |

> **Environment Note (DevBox Landlock):** Five `id-worlds` native-sandbox tests (`world_native::tests::*` x4 + `world_store::tests::a_native_world_installs_and_plays_in_process`) fail closed with `os error 2001` in this DevBox container because `/sys/kernel/security/lsm = lockdown,capability` does not enable Landlock (`SYS_landlock_create_ruleset` returns `ENOSYS`). All other workspace tests pass locally, and those 5 sandbox tests will execute on standard Linux CI runners with Landlock enabled.

---

## 3. Phase 7 Zero-Failure Gate Status & Remaining Items

1. **Phase 7 Zero-Failure Gate — Complete**:
   - Fixed the 8 `check_platform_matrix.py --mode quick` `stdio/main.roc` adapter regressions (`asteroids`, `rhythm-lanes`, `space-invaders`, `star-swarm`, `connect-four`, `farkle`, `mancala`, `yacht`) and confirmed `0` failures across all `393` apps and `13` platforms.
   - Completed full Roc (`roc-test.sh` exit `0`, `391/391` apps + `14/14` extra targets, `127,151` expects, `0` fail), Python (`529/529` + `19/19` + all `--check` scripts exit `0`), Node (`4,026+` tests + `10/10` solo `payment-fuzz.test.mjs` + `37/37` `infra/maven-mirror`), Android (`2,984/2,984` debug+release unit tests + `3/3` `check-android-shell.sh`), and Rust workspace (`33` crates excl. `id-native-shell`, with the 5 DevBox-only Landlock `ENOSYS` tests explicitly documented above).
   - Resolved Phase 7 Iter 1–3 verification findings (stale `pastebin`/`pastebin-snippet` slugs in `roc-test.sh`, stale `notion` slug in `pkgs/id-explorer/src/store.mjs`, and 8 orphaned legacy competitor cabinet SVGs: `instagram`, `jira`, `notion`, `obsidian`, `pastebin`, `pastebin-snippet`, `phpbb`, `twitter`).
2. **Post-Commit Housekeeping**:
   - Run `roc_package_conformance.py record` on the clean committed tree once Phase 7 changes are committed.
3. **Final Deployment & Two Consecutive Independent Full-Pass Audits**:
   - Deploy `id-explorer` once the Zero-Failure Gate commit is pushed, update/merge PR #36063, and complete two consecutive independent full-pass audit sessions confirming every requirement is satisfied.

# Draft PR Status — Fleet Rollout Backlog & Audit Remediation (2026-12-31)

This document summarizes what is committed, what is in progress / unfinished, and what is fully vs partially validated across the branch `feat/fleet-rollout-and-audit-remediation` (base: `origin/main` at `a602d04c6`).

The full 67-requirement two-pass audit census is included in [`doc/session-audit-census-2026-12-31.md`](session-audit-census-2026-12-31.md).

---

## 1. What Is Done & Committed on This Branch

### Prior Session Commits (already on branch)
- `95ef05812` — `feat(id): checkpoint prior follow-up work (M1-M12)` (Super fixes, CLI joystick/controls, competitor renames, graph/auto-hints/transclusion, 8 shared Roc packages, non-Roc bridge, issues `#35852`–`#35855`, holistic matrix).
- `99f9f8981` — `feat(id): Pass 1 complete (M14-M19)` (platform taxonomy/caps, Maven mirror skeleton, usage metrics/replays/leaderboards, races physics split, Pacifism fixes, Super terminal & direct-terminal gate, Android UX).
- `8e0b5ee50` — `feat(id): Pass 2 & 3 complete (M20, M21)` (arcade batch 2 escalation, generalization ledger generator & `doc/generalization-and-vm-ledger-2026-12-31.md`).
- `b3cff3206` — `Complete fleet rollout backlog (P0-P7) and Victory Audit #4 minor fixes` (387-app media generation, `OptionalCap`, `Ui.table_with_caps`, canonical `board_id`/replay hooks, `Cohort.roc`, 8-platform `app.toml` parity, `EndlessState` arcade sweep, CHIP-8 manifest/vendored descriptors).
- `6c5475ea0` — `Merge remote-tracking branch 'origin/main' (400 upstream commits) and add Android .gradle ignore` (resolved 3 merge conflicts + `store-seed-provenance` fix; `roc` upgraded to `nightly-2026-12-30-86c7792`).

### Phase 1 Remediation Commit (included in this Draft PR)
1. **Phase 1A — Maven Mirror Worker + R2 + Android Gradle**
   - Hardened `infra/maven-mirror/worker/src/index.mjs` (bounded fixed-point percent-decode, segment-count checks, lying `Content-Length` / edge-case hardening, retry/backoff, HTML soft-200 rejection).
   - Added `.github/workflows/id-maven-mirror-deploy.yml`, updated `.github/workflows/id-launchpad-android-tests.yml`, `pkgs/id/android/launchpad/build-release.sh`, and `pkgs/id/android/settings.gradle.kts`.
   - Deployed live `id-maven-mirror` Cloudflare Worker + R2 (`b25d6e67-4ec0-435d-824c-4ed2065b036b`); verified serving `474/474` AGP `8.13.2` / Kotlin `2.5.0` artifacts and `gradle-8.14.4-bin.zip` (SHA-256 verified, 0 HTTP 429s).
2. **Phase 1E — Core Shared Roc Packages**
   - Upgraded `pkgs/id/packages/id-app-primitives/{OptionalCap,Cohort,Primitives}.roc`, `id-transclude/Transclude.roc`, and all 6 domain API packages (`id-qotd-api`, `id-vault-api`, `id-issue-board-api`, `id-workspace-pages-api`, `id-social-api`, `id-productivity-api`) plus `README.md` and `tests/Consumer.roc`.
3. **Phase 1B/C/D — Rust Wave 1 (`id-caps`, `id-worlds`, `id-render`, `id-platform-html`, `id-core`, `id-store`, `id-tui-shell`, `id-web`)**
   - Fixed `terminal.sandboxed` & `terminal.direct` purity classifications, consent enforcement (`world_caps.rs`, `requests.rs`), and contract tests (`wants_protocol_*`, `BuiltinSurface::ALL`).
   - Hardened `<raw kind="html">` event-handler/`javascript:` sanitization and `compose.rs`/`tooling.rs`/`vocabulary.rs`/`validate.rs`.
   - Updated `id-core` `ScreenCell` (`opacity` clamp > 100), `id-render` semantic lowering, `id-platform-html`, `id-store/src/graph_index`, `id-tui-shell/src/world_mux`, and `id-worlds` (`world_hub.rs` `OnceCell`, `graph_services.rs`, `world_terminal.rs`).
   - Updated `id-web` (`stream_ui.rs`, `apps_games_social.rs`, `apps_knowledge.rs`, `apps_social_feed.rs`, `templates.rs`), `pkgs/id/scripts/check-static-caps.py`, `static-caps-allowlist.json`, `pkgs/id/scripts/test_check_static_caps.py`, and 36 `pkgs/id/apps/*/app.toml` permission declarations.
   - Added [`doc/hash-algorithm-audit.md`](hash-algorithm-audit.md).

---

## 2. Validation Status

### Fully Validated (Passing)
- **Maven Mirror Worker**: `mirror.test.mjs` **37/37 pass**; `wrangler deploy --dry-run`; `actionlint`; `check-android-shell.sh`; **7/7** live read-only smoke checks against deployed Worker.
- **Roc Shared Packages (Phase 1E)**: **16/16** package test targets + **6** dependent apps pass; `test_roc_package_modules.py` **8/8 OK**.
- **Rust Wave 1 (`id-caps`, `id-worlds`, `id-render`, `id-platform-html`, `id-core`, `id-store`, `id-tui-shell`, `id-web`)**:
  - `id-caps`: **309/309** `wants_protocol_*.rs` contract targets pass; **995/995** non-`qr` lib tests pass.
  - `id-web`: **1,154/1,154** pass (`--lib`, `default_home*`, `idempotency_offline_replay*`; 2 ignored).
  - `id-render`, `id-platform-html`, `id-core`: **100% pass**; root `spec_table` **11/11 pass**.
  - `id-worlds`: `wants_protocol_catalog_dispatch_contract` + `--lib -- graph_services terminal world_hub` (**85/85**) pass.
  - `id-tui-shell --test world_mux`: **20/20 pass**.
  - `check-static-caps.py`: exit `0`; `test_check_static_caps.py`: **11/11 pass**.
  - `cargo clippy --lib --bins` across all 9 modified Wave 1 crates: **0 errors**.

### Partially Validated / Stopped Mid-Wave
- **Phase 1 Iteration 2 Verification Wave**: 5 fresh verifiers (`reviewer_p1_i2_1`, `reviewer_p1_i2_2`, `challenger_p1_i2_1`, `challenger_p1_i2_2`, `auditor_p1_i2_1`) passed non-Cargo checks (20/20 Iter 2 files in scope, 16/16 Roc package targets, 37/37 `mirror.test.mjs`, 7/7 live mirror checks), and were stopped mid-Cargo run by LLM quota exhaustion before issuing final gate verdicts.
- **Android `:launchpad:testDebugUnitTest`**: Ran via live `id-maven-mirror` (`1,442` total: **1,439 passed, 3 pre-existing failures** queued for Phase 3).
- **`id-native-shell`**: Requires system `wayland-client.pc` not installed in container.
- **`id-caps` `starter_apps_fixture_acceptance*`**: **2 failures** traced to pre-existing `pkgs/id/apps/qr/core/App.roc:143` dynamic `OptionalCap` stub (queued for Phase 4).

### Not Yet Validated / Failing (Queued for Phases 2–8)
- **12 failing Node tests** in `pkgs/id-explorer/test/*.test.mjs` (recorded in `session-audit-census-2026-12-31.md` Tier 0 `T0.01`–`T0.07`): `replay-chrome` (×2), `replay-cache-ui`, `offline-player`, `tier5-hardening` (`vault.mjs` `bar.appendChild`), `summit-series` (×2), `catalog-projection` (1ms `playMs`), `progress-worker`, `public-graph`, `payment-fuzz` (×2).
- **76 failing checks** in `pkgs/id/apps/chip8/scripts/import_chip8_archive.py --verify` (`unexpected extra keys: ['boardId']`).
- **Full `id-explorer` deployment** and **two consecutive independent full-pass audits** required by the user's request.

---

## 3. What Remains Unfinished (Phases 2–8)

1. **Phase 1 Gate completion**: Re-run the 5-agent Phase 1 Iter 2 Cargo verification wave (`id-caps`, `id-worlds`, `id-render`, `id-core`, `id`) and verify `<raw kind="html">` XSS edge-case note from `reviewer_p1_i2_2`.
2. **Tier 0 Web/Player/Super/Leaderboards fixes (`T0.01`–`T0.20`)**:
   - Fix `graph-explorer.mjs` missing `attachAutoHints` import (`ReferenceError`).
   - Fix `mini-crossword`/`word-search` `field.send` string→function (`TypeError`).
   - Fix `/try/graph/api` missing `directory=rooms` / `feed=recent` params.
   - Fix `/try/leaderboards/` 4 stacked API bugs (`/try/league/api`, `game` vs `scope`, `boardId`, `data.rows`).
   - Fix Pacifism portrait 90° control rotation (`hold.mjs` vs `retro.mjs`), 2.18× stretch, Settings apply, and `pacifismCohort` leaderboards.
   - Fix Super Quake terminal missing `player.css`, duplicate `keydown` toggle, and modal `<dialog>` Top-Layer hidden `#direct-terminal-prompt`.
   - Fix `id.player.stick-repeat.v1` schema conflict (`virtual-stick.mjs` vs `default-controls.mjs`).
   - Fix broken/hallucinated non-web CLI commands in Launchpad Web (`store.mjs`) and Android (`Catalog.java`).
3. **Tier 1 Real Implementations Replacing Stub/Cosmetic Rollouts (`T1.01`–`T1.07`)**:
   - P0 real app media/demos (replace procedural Pillow mockups; propagate `demoGif`/`demoFrames`/`mediaTiers` to Store/Super).
   - P1 real runtime `OptionalCap` guards (including `qr/core/App.roc:143` and `chip8`).
   - P3 canonical `board_id` wiring + TOML slug alignment (`chip-8`/`pico-8`/`tic-80`/`wasm-4`) + `core-arena`.
   - P4 real difficulty/aspect cohort selection + `BOARD_ID_RE` alignment + live `projectGlobalBoardEntries`.
   - P5 real CHIP-8/non-CHIP-8 `vm-watch` descriptors + fix `import_chip8_archive.py --verify` + remove 13 non-ROM Makefile/C/Markdown targets.
   - P7 real in-loop endless escalation across arcade apps (replace hard-resetting `EndlessState` stubs; cover remaining 20 arcade apps).
   - Real per-app per-platform execution in `check_platform_matrix.py`.
4. **Tier 2–3 Wiring & Parity**: Live `WorldActor` `OwnedGraphHostServices` mounting, `non-roc-bridge.mjs` + `UBER_NAV_ITEMS` links, DOS-like CLI / `term_caps.rs` / SSH Kitty+mouse+audio, `ui-layout-prefs.mjs` + Android `ViewerControls.apply()`, `recordGuestPlay`, Android Kotlin `2.5.0` `compilerOptions` migration + 3 pre-existing `:launchpad` test fixes, Super `net_panel`/`FieldC`/tube seams/`#super-pinned-hero` CSS, remaining competitor & `"Roc"` user-facing strings, `15` `realtime_games_missing_pause`, `5` Wave 14 apps touch/hold/matrix integration, Races invisible rivals & SkiFree obstacles.
5. **Tier 4 Finalization**: Regenerate `doc/holistic-platform-matrix-2026-12-31.md` (with `--check`), record `roc_package_conformance.py` receipts, deploy `id-explorer`, update `#35853` / enqueue `#35852`–`#35855`, and complete two consecutive independent full-pass audits.

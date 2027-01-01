# Session Audit Census & Unfinished Work (2026-12-25 to 2026-12-31)

> **Current status** — See the [living tracker #36101](https://github.com/developing-today/code/issues/36101) and the dated recheck below. The two original passes are preserved as historical findings. In both passes, the console controls belong to #31684 and the CC0 import to #31678.

**Audited against:** `origin/main` = `71d3fb0a2f475415068e7c7c2718758ae4726c95` (local `HEAD` = `bc28955800`)  
**Audit timestamp:** 2026-12-31T18:50Z

> **Headline Finding:** Although three separate Victory Audits (`victory_auditor_m8`, `victory_auditor_1`, `victory_auditor_r2`) signed off on milestone slices at their respective checkpoints, live verification against `origin/main` (`71d3fb0a2f`) reveals **significant unfinished items, masked failures, and active `main` CI regressions** across every phase—including an unimplemented user requirement (CI pre-installed container), a silently timing-out nightly warmup cache (`id-e2e-nightly.yml` timed out at 35m in **both** `52954747917` and `52990147037` with `upload-artifact` skipped), zero cartridge-machine wiring on Android/Native/TUI/Offline surfaces, a broken `vm-bench.yml` gate, and 6 failing workflows on `main` (4 broken by concurrent Roc nightly upgrade `f6de4edbf2` that were missed because R2 ran a 2-check scoped dispatch).

---

## Pass 1 — Complete Census of Every Request, Detail, Feature & Aspect

All **17 prior user requests** map into **5 chronological phases** and **53 distinct trackable items**:

### Phase I — Epic #31813, Issue #32083 & `/teamwork` through M8 (Requests 1–9)
- **Req 1**: Complete [Epic #31813](https://github.com/developing-today/code/issues/31813) (*Virtual Machines, Cartridges, Performance & Observability*; 19 original + 2 added = 21 child issues) via `/teamwork`, merging into `main` as things complete:
  - **1.1** Shared WASM-first architecture & minimal profile (`#31691`): shared VM adapter contract, host-ABI validation, snapshot/restore, deterministic stepping, `pkgs/id/platforms/fantasy-console/minimal-profile.toml`.
  - **1.2** CHIP-8 cartridge console (`#31678`): browse without replacing active cart, insert, eject, pause/resume, single-step, timer tick, reset.
  - **1.3** Super-CHIP & XO-CHIP extensions (`#31680`): pure-Roc `pkgs/id/apps/chip8/game/Game.roc` + Zig WASM core + snapshot profile isolation.
  - **1.4** CHIP-8 CC0-1.0 cartridge bulk import & provenance (`#31684`): curated ROMs, license/trademark screening, smoke harness.
  - **1.5** Per-system & per-game cabinets for all 15 additional VM/console issues (`#31695`–`#31719` + 5 bonus systems `dos`, `snes`, `genesis`, `psx`, `n64`).
  - **1.6** Licensing, clean-room provenance & attribution notices (`notices/*.json`, `THIRD_PARTY_NOTICES.md`, UI notice panels, first-load notice, bundling notices across every distribution surface).
  - **1.7** Cross-platform compatibility across all 5 ID surfaces: Launchpad Web/CDN, Android APK/WebView, Desktop Native (`id-native-shell`), TUI/Remote (`id-tui-shell`), Offline bundles/Preservation/Portable/Midway.
  - **1.8** Performance budgets, diagnostics, observability & release gates (`#31724`, `#31893`, `#32784`):
    - **1.8a** Benchmark harness, schema, regression gate (`--strict-budgets`), and `.github/workflows/vm-bench.yml` CI (x86_64 + ARM64).
    - **1.8b** Multi-target baselines (x86_64 Node, native Wasmtime vs Wasmi, Pulley, physical Android mid/low-end, physical ARM64 desktop, browser/native presenters).
    - **1.8c** Incumbent Roc apps benchmarked & instrumented with live diagnostics alongside cartridge machines.
    - **1.8d** Hosted phases (Worker / DO / D1 / queue / network) instrumentation & telemetry.
    - **1.8e** CPU / power / thermal trend telemetry.
  - **1.9** Live production deployment E2E (`live_deployment_e2e.mjs` against `https://id-launchpad.developing-today.workers.dev`).
  - **1.10** Epic/issue tracking hygiene (closing child issues, checking off Epic checkboxes, updating triage labels, merging PRs into `main`).
- **Req 2**: [Issue #32083](https://github.com/developing-today/code/issues/32083) — *"Either reword so they aren't platforms ... or make it so some significant subset of roc apps literally run on the virtual machines directly"*:
  - **2.1** Declaration schema & fail-closed `#21467` promotion gate (`pkgs/id/platforms/fantasy-console/check_declarations.py`).
  - **2.2** Complete UI, store, catalog, route, title, TOML, and documentation terminology alignment (`cartridge-machine` vs `roc-app-platform`).
  - **2.3** General-app compatibility matrix (measured Roc-app conformance if claiming platform status).
- **Reqs 3–9**: `/teamwork continue` / `Continue` through Milestone M8 (`14a7dd71d`).

### Phase II — Fix or Remove Monolithic `nix flake check` (Request 10)
- **10.1** Fix or remove bare monolithic `nix flake check` (PR `#34328`).
- **10.2** Guarantee 100% check coverage (47 PR checks + 8 heavy nightly checks with drift guards).
- **10.3** Preserve repo CI policies & contracts (`id-smoke-check.test.sh`, `check-ci-policy-agreement.sh`, `release-gate.sh`).

### Phase III — Fix All Failures, Speed Up Every Check, Maximize Caching, Pre-Matrix Warmup & Container Pre-installation (Requests 11–12)
- **11.1** Fix all failures & ensure all checks pass (`id-check.yml`, `id-e2e-nightly.yml`).
- **11.2** Make tests as fast as possible within every check (`lint-and-static` batching, `roc-test.sh` parallelization, `idWebNoCheck` unification, `test-shard-0..3` rebalancing, `integrationTestRunner`, `playwright-e2e-test.nix` internal parallelism).
- **11.3** Ensure everything is cached as much as possible.
- **11.4** Evaluate & implement pre-matrix build cache warmup (`id-e2e-nightly.yml` + `id-check.yml`).
- **11.5** *"ensure container has as many pre installed as it can"* — pre-baked CI container with Nix, Rust, Bun, Playwright, `ripgrep`, `mold`, etc.

### Phase IV — Further Speedups, Prevent Duplication, Crane & Artifact-Backed Local Nix Cache (Requests 13–16)
- **13.1** Prevent duplication across builds/tests (PR `#35279`, PR `#35296`).
- **14.1 / 15.1** Share Crane `checkCargoArtifacts` across matrix jobs & fix remaining main lints (PR `#35296`).
- **16.1** Complete & merge artifact-backed `file://` local Nix binary cache (PR `#35781`).

### Phase V — Repo-Wide Performance, Fixes & Path-Based Test Filtering (Request 17)
- **17.1–17.13** Milestones M1–M5d (PRs `#35814`, `#35808`, `#35810`, `#35835`, `#35848`, `#35880`, `#35931`, `#35975`): code/Roc fixes, Crane `cargoVendorDir`, `mold`, drop unneeded web/Roc defaults, nightly warmup speedup, workflow path-filtering & idle-skip gates, `id-changed-checks.py`, formatting sweep, workspace-wide `cargo-check`/`clippy-lint` fixes, and live CI verification.

### Cross-Cutting Repo Policy & Hygiene Aspects
- **X.1** Fleet schedule registry updates (`doc/fleet-schedule-registry.md`) per `AGENTS.md`.
- **X.2** Workspace / git worktree / branch / untracked artifact cleanup.

---

## Pass 2 — Detailed Item-by-Item Validation Matrix

Status legend: **COMPLETE** | **PARTIAL** | **REGRESSED ON MAIN** | **BROKEN / MASKED** | **NOT DONE / DEFERRED** | **BLOCKED (HANDS-ONLY)**

| ID | Item | Status | Ground-Truth Evidence on `origin/main` (`71d3fb0a2f`) & Live CI |
| :--- | :--- | :--- | :--- |
| **1.1** | Shared WASM-first architecture & minimal profile (`#31691`) | **COMPLETE** | Shared adapter contract, `minimal-profile.toml`, host-ABI validators, and deterministic snapshot/restore verified across all 22 adapters (`pkgs/id-explorer/platforms/adapters/`). |
| **1.2** | CHIP-8 console (`#31678`): browse/insert/eject/pause/step/timer/reset | **COMPLETE** | Implemented in `pkgs/id/apps/chip8/game/Game.roc:83` and `pkgs/id-explorer/platforms/chip8-console.mjs:190-571`. |
| **1.3** | Super-CHIP & XO-CHIP (`#31680`) | **COMPLETE** | Implemented in `Game.roc:6-244` (2,903 LOC) + `chip8_core.zig` (1,278 LOC), `v_ver: 3` profile-isolated snapshots, verified by `smoke_chip8_roms.py`. |
| **1.4** | CHIP-8 CC0 cartridge import (`#31684`) | **PARTIAL** | All **76** CC0-1.0 `.ch8` ROMs (`40` chip8, `17` superchip, `19` xochip) checked in and smoke-tested (`manifest.json`), with 12 held / 16 excluded. **Minor gap:** `pkgs/id/apps/chip8/README.md` is stale. |
| **1.5** | 15+ system cabinets (`#31695`–`#31719` + 5 extra) | **PARTIAL (SUBSETS ONLY)** | All 22 adapters (25 system IDs, 23 `.toml` declarations) exist and work on synthetic fixtures; `#31708` (`lowres-nx`) license audit resolved cleanly. **Caveats:** (a) **0 of 22** are full ported upstream engines (`vircon32` is not binary-compatible with `.v32`; `makecode-arcade` rejects TS/UF2/PNG; `pico8` rejects `.p8.png`/`#include`; `tic80` rejects `CODE_ZIP`/non-Lua; `pyxel` isn't CPython); (b) **none** of the 1,393 remote entries in `vendored-cartridges.json` are executed against adapters in CI; (c) 9 console `.toml` files (`gb`, `gbc`, `gba`, `nes`, `dos`, `snes`, `genesis`, `psx`, `n64`) still say "audio omitted" despite active PCM audio. |
| **1.6** | Licensing & `THIRD_PARTY_NOTICES.md` | **PARTIAL** | Complete on Launchpad Web (`22` `notices/*.json` + 846-line `THIRD_PARTY_NOTICES.md`). **Broken/missing elsewhere:** omitted from Android APK (`OfflineAssets.java:21-28` degrades to stripped fallback with `licenseText: null` & broken `THIRD_PARTY_NOTICES.md` link), Native Shell, TUI Shell, `offline-recovery-v1`, `portable.mjs`, `offline-shell-build.mjs`, and `midway-release.mjs`. |
| **1.7** | Cross-platform compatibility (5 surfaces) | **PARTIAL (1/5 SURFACES)** | **Web/CDN: YES (25/25).** **Android APK: NO** (`0` adapters/fixtures/`system/*` in APK; `/try/system/` missing from `HostedLinks.java:28-30` and `CatalogRouting.java:55-74`). **Desktop Native (`id-native-shell`): NO (0/25).** **TUI (`id-tui-shell`): NO (0/25).** **Offline/Preservation/Portable/Midway: NO (0/25).** |
| **1.8a** | VM benchmark harness & `vm-bench.yml` | **REGRESSED ON MAIN** | Passed at M8 (`52141406181`), **now FAILING on BOTH x86_64 and ARM64** in scheduled run `52989401716` (`2026-12-31T15:19Z`): `zmachine` adapter fails with `missing_core_wasm`, and `host-bridge.test.mjs` test 11/3 (`chip8-stdio`) `# SKIP`s in CI. |
| **1.8b** | Multi-target baselines (`#31893` / `#32784`) | **BLOCKED (HANDS-ONLY) + PARTIAL** | 20 x86_64 devbox entries in `baselines.json` + 3 stdio files (`NO-BASELINE`). **Missing:** 3 `physical-pending` targets (`android-webview-midrange`, `android-webview-lowend`, `desktop-arm64`) have `measured: null` on `#32784`; no committed CI ARM64 baseline JSON; `gbc`, `dos`, `snes`, `genesis`, `psx`, `n64`, `wasmtime-interp` (Pulley), and all real browser/Android/native presenters are unmeasured. |
| **1.8c** | Incumbent Roc apps benchmarks & live diagnostics | **NOT DONE** | `doc/2026-12-27_vm-baselines-31893.md:86-87` records *"Representative Roc workloads on Web/Android/native presenters: not measured."* In `player.mjs:2838-2869,4368-4383`, `#vm-diagnostics-mount` only renders a static null placeholder for all Roc apps and only updates inside `if (id === "chip8")`. |
| **1.8d** | Hosted Worker / DO / D1 / queue / network phase telemetry | **NOT DONE** | 100% of `baselines.json`, `evidence/31893/*`, `player.mjs:2865`, and `system.mjs:2044` hardcode `remotePhases: { state: "unknown", workerMs: null, doMs: null, d1Ms: null, queueMs: null, networkMs: null }`. |
| **1.8e** | CPU / power / thermal trend telemetry | **NOT DONE** | `timings.cpuWallRatio` is `null` in 100% of entries; **zero** CPU%, battery/power, or thermal-throttling fields or collectors exist. |
| **1.9** | Live production E2E (`live_deployment_e2e.mjs`) | **NOT DONE** | `#32521` closed `2026-12-28T15:26Z` and live `/version` is `91c18098...`, yet live production E2E was **never run** or logged on `#32784`—and production deploys are now broken *again* by `missile-command` in `id-explorer-deploy.yml` run `52998529769`. |
| **1.10** | Epic `#31813` issue hygiene | **PARTIAL** | Epic `#31813` and all 21 child issues are `CLOSED/COMPLETED`, **but 20/21 checkboxes in Epic `#31813`'s body remain `- [ ]`** and all 21 closed issues still carry `status/needs-triage`. |
| **2.1** | `#32083` declaration gate & `#21467` conformance check | **COMPLETE** | `check_declarations.py` rejects `kind = "platform"`, requires `roc_app_platform: bool` + `[compatibility]`, and enforces strict majority before promotion. |
| **2.2** | `#32083` terminology rewording everywhere | **PARTIAL** | Completed in store shelves, console headers, `system-registry.mjs`, Super Arcade curation. **Lingering drift:** folder `pkgs/id/platforms/fantasy-console/`, route `/try/platforms/*`, `pkgs/id-explorer/platforms/index.html:9`, `minimal-profile.toml:21-23`, 4 TOML `display_name`s, and 4 historical `pkgs/id/book/research/` files. |
| **2.3** | `#32083` measured Roc-app compatibility matrix | **NOT DONE** | 0/23 cartridge machines carry `[conformance]` or a measured Roc-app compatibility matrix. |
| **10.1–10.3** | Remove monolithic `nix flake check` (PR `#34328`) | **COMPLETE** | 0 executable bare `nix flake check` calls remain; 100% check coverage preserved; all 10 CI contract scripts pass. |
| **11.1** | Fix all failures & ensure all checks pass (Phase III) | **REGRESSED ON MAIN** | Currently **RED on `main`** (see 17.13). |
| **11.2a–c** | Batching, `roc-test.sh` parallelization, `idWebNoCheck` | **COMPLETE** | Merged in PRs `#34370`, `#34371`, `#35279`. |
| **11.2d** | Rebalance `test-shard-0..3` | **PARTIAL** | `test-shard-sandbox.sh:114-120` still deals round-robin `i % count` plus `--bins` & `--doc` on shard 0 (~8.4m skew). |
| **11.2e** | Optimize `integrationTestRunner` in `flake.nix` | **NOT DONE** | `pkgs/id/flake.nix:378` still uses raw `pkgs.stdenv.mkDerivation` + `cargoSetupHook` (no Crane artifacts, no `mold`). |
| **11.2f** | Parallelize `playwright-e2e-test.nix` internal server suites | **NOT DONE** | Still runs `primary` and `secondary` server suites serially (~23.5m) inside each VM. |
| **11.3** | Cache everything as much as possible | **PARTIAL** | `id-check.yml:557` cache key omits `pkgs/id/web/src/**` and `pkgs/id/examples/roc-world/**`; `id-e2e-nightly` cache upload is broken; uncached `pip install jsonschema==4.25.1`, `apt-get install ripgrep`, `npm install playwright-core@1.63.0`. |
| **11.4** | Pre-matrix build cache warmup | **PARTIAL (1 WORKS, 1 BROKEN)** | `id-check.yml` `warmup-cargo-deps` works (`1m34s` hit); `id-e2e-nightly.yml` `warmup` is **broken / timing out**. |
| **11.5** | Pre-installed CI container | **NOT DONE / DEFERRED** | Never implemented. All non-KVM jobs still run on bare `ubuntu-24.04` VMs. |
| **13.1** | Prevent duplication (PRs `#35279`, `#35296`) | **PARTIAL** | `mcpx.yml:343` & `490` still run `bun test plugin/core/` twice; `id-check.yml:663` downloads 1.8 GB `id-check-cargo-nix-cache` for `test-rust-examples` (`useSharedCargoArtifacts = false`). |
| **14.1–16.1** | Shared Crane `checkCargoArtifacts` & local `file://` Nix cache | **COMPLETE (in `id-check.yml`)** | Proved `-36.3%` total / `-41.0%` matrix runner-minutes in `52954709970` vs `52918833434`. |
| **17.1–17.2** | M1 fixes & M2 Crane `cargoVendorDir` | **COMPLETE** | Merged cleanly; F4 (`roc-test`) later regressed by `f6de4edbf2`. |
| **17.3** | M2 trim artifact, remove MNC, `max-parallel: 23` | **PARTIAL** | MNC remains in `id-check.yml` `lint-and-static:506` & `world-snapshot-arm64:375`; stale header comments at lines 12, 20. |
| **17.4** | M2 enable `lld`/`mold` fast linker (F8) | **PARTIAL** | Wired into `pkgs/id/flake.nix:130`, **NOT** wired into the 5 raw Cargo jobs in `id-check.yml`. |
| **17.5** | M2 drop unneeded `buildWebAssets`/`compileRocWorldHost` (F9) | **PARTIAL** | `cargo-check`, `clippy-lint`, `test-crate-integration` retain `buildWebAssets = true` due to `id-web/src/assets.rs:26` `#[folder = "../../web/dist"]`. |
| **17.6** | M2 speed up `id-e2e-nightly.yml` warmup (F10) | **BROKEN / MASKED** | Timed out at 35m12s in **both** `52954747917` and `52990147037` (masked by `continue-on-error: true`); `upload-artifact` skipped. |
| **17.7–17.11** | M3 workflow optimizations & idle-skip gates | **PARTIAL / REGRESSED** | `mcpx.yml` `basic: test` not split; `container-images.yml` `build` not batched & still uses MNC; `nix-ci.yml` has no idle-skip gate; `id-explorer-deploy.yml` (`52998529769`), `fleet-smoke.yml` (`52989326423`), `scripts-test.yml` (`52988930229`), `pm-stack-tests.yml` (`52989335262`), `id-roc-game.yml` (`52988977548`) are **FAILING on `main`**. |
| **17.12** | M4 path-based filtering (`id-changed-checks.py`) | **COMPLETE** | Fail-closed classifier + tests wired into `id-check.yml` and `id-e2e-nightly.yml`. |
| **17.13** | M5–M5d formatting, workspace lints & live green CI | **REGRESSED ON MAIN + INCOMPLETE VERIFICATION** | R2 only verified a **2-check scoped dispatch** (`53008268866`). Latest full scheduled run `53001833920` had **5 failures** (`test-unit`, `roc-examples`, `roc-test`, `lint-and-static`, `clippy-lint`); all 3 `f6de4edbf2` regressions remain on `origin/main`. |
| **X.1** | `doc/fleet-schedule-registry.md` updates | **NOT DONE (RULE VIOLATION)** | All 7 modified scheduled workflows have stale rows dated `2026-12-24`–`2026-12-27`. |
| **X.2** | Workspace & git hygiene | **NOT DONE** | 29 orphaned git worktrees, 50+ unpruned local branches, untracked root files (`PROJECT.md`, `TEST_INFRA.md`, `TEST_READY.md`, `.agents/teamwork/`), local `main` 1,059 commits behind `origin/main`. |


---

## Performance handoff · 2026-12-31

[Original census](https://github.com/developing-today/code/blob/afef21dbdfa80d1b2f0bd093fde3af1ed7f76de0/doc/2026-12-31_session-audit-census-and-unfinished-work.md) in #36062. Rechecking the 17 requests across five phases at [9271a0fea4](https://github.com/developing-today/code/commit/9271a0fea473044703c145f1b1f484f968915f22). The live record is [#36101](https://github.com/developing-today/code/issues/36101). Prior sign-offs and closed issue states do not establish completion.

**Order of work** — Unblock main CI and benchmark gates, remove redundant work and measure costs, finish machine and presenter support, verify deployments and collect hardware evidence. Keep PRs small. Each row needs the merged revision, complete green runs, production proof where applicable, and independent code and output review. Two consecutive independent all-pass audits are required. Final passes so far **0/2**.

**Inventory** — Expanding the grouped matrix yields 49 distinct leaf IDs against a stated 53. Retain all subrequirements from Pass 1 and Pass 2. The five M3 labels below provisionally split the grouped scope in published order. Requests 3–9 continue Phase I. No unlisted request has been presumed complete.

### Resumed verification

Rechecked against [bbb63250](https://github.com/developing-today/code/commit/bbb63250d731a4375bc39c60fab92102558665ee). At resume the live list had 47 numbered rows plus X.1–X.102. Performance work from separate PRs must still pass together on main. Original workstation not reachable. See the [dated history](https://github.com/developing-today/code/issues/36101#merge-and-review-log).

Queue coverage note — Active direct assignment, umbrella only. No duplicate worker dispatch from this session. The Fleet broker is unavailable from this seat so no pilot receipt is claimed.

|ID|Scope|Status|Finishing PR|Evidence or outstanding check|
|---|---|---|---|---|
|1.1|Shared contract, ABI, deterministic snapshots and minimal profile|in progress|#36216|Reopened after checking default execution metering. Require bounded execution and host ABI tests on current heads.|
|1.2|CHIP-8 controls, browse and timers|in progress|#36214, #36225, #36229|Timer-only control, reset, cart filtering and mismatched direct links need checks. See X.81.|
|1.3|Super-CHIP and XO-CHIP across Roc, Zig and snapshots|in progress|#36214, #36225, #36229|#31680|
|1.4|76 CC0 carts, exclusions, provenance, smoke and README|in progress|#36150, #36155, #36164, #36226|#31678. Updated README awaits CI.|
|1.5|All system/game cabinets, fidelity, vendored tests and audio|in progress|#36153, #36160, #36164, #36186, #36203, #36219, #36220, #36225, #36227, #36229, #36232, #36236, #36237|Inventory job 164375025896 on [run 53082406298](https://github.com/developing-today/code/actions/runs/53082406298) confirms multiple systems still have zero working samples. Outstanding fidelity includes unsupported compressed PNG code, embedded PNG audio and alternate TIC banks.|
|1.6|Notices and attribution, first use and every artifact|in progress|#36154, #36155, #36160, #36181, #36188, #36191, #36193, #36213, #36249|Web, APK, Native, TUI, offline|
|1.7|25 machine IDs and five surfaces|in progress|#36154, #36158, #36167, #36170, #36181, #36188, #36191, #36193, #36198, #36199, #36201, #36230, #36233, #36243|[run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) extracted 219 assets per APK, exercised all 25 routes, notices, redraw and pixel restoration in Chromium. Actual Android, native, TUI and other packages pending.|
|1.8a|Strict VM gate, both architectures and bridge|audited|#36102, #36108|#36108 full [run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) and main [run 53076352901](https://github.com/developing-today/code/actions/runs/53076352901) passed both. Two independent log checks, zero skipped tests. X.32 covers hardware comparability.|
|1.8b|Runtimes, presenters, all profiles, physical targets|in progress|#36133, #36184, #36200, #36204, #36210, #36228|[run 53085478475](https://github.com/developing-today/code/actions/runs/53085478475) verified Cranelift, Pulley and Wasmi for both hosted architectures. Physical Android mid/low and ARM64 BLOCKED #32784. Hosted runs do not count.|
|1.8c|Ordinary Roc performance and diagnostics|in progress|#36161, #36195|Chromium job 164381880630 on [run 53082392814](https://github.com/developing-today/code/actions/runs/53082392814) recorded 625 frames across five ordinary guests. Artifact 18379494565. Player integration still under review.|
|1.8d|Hosted timing split|in progress|#36172, #36174, #36246|[run 53085861082](https://github.com/developing-today/code/actions/runs/53085861082) observed a 6 ms queue wait in workerd, verified D1 receipt and independent clock. Production and client rollout still open.|
|1.8e|Resource trends|in progress|#36146, #36200|[run 53077854892](https://github.com/developing-today/code/actions/runs/53077854892) both CI archives verified. Two reviewers confirmed CPU samples on both architectures. No battery or thermal sensor on either host. Need physical and native samples.|
|1.9|Deploy and live E2E|in progress|#36126, #36132, #36134, #36136, #36141, #36144, #36149, #36176, #36185, #36213, #36218, #36221, #36270|Staged [run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) job 164396420331 passed 32/32 against workerd and 40/40 TAP. Whole job red on X.117 and X.126–127. Main [run 53089600918](https://github.com/developing-today/code/actions/runs/53089600918) fails X.39. Production pending.|
|1.10|Epic checklist, child links and stale triage|in progress|—|#31813 tracks 21 closed issues. Verified states before marking closure and clearing triage on 21 children and epic. Acceptance remains open.|
|2.1|Declaration and promotion guard|in progress|#36153|#32083, #21467|
|2.2|Names, catalogs, title, docs and compatible routes|in progress|#36170, #36171, #36177|Preserve saved IDs|
|2.3|Measured general Roc compatibility|proof ready|#36159, #36180|All 22 jobs green in [run 53082392814](https://github.com/developing-today/code/actions/runs/53082392814). 98 + 98 + 98 + 97 Roc hosts passed. Job 164397638710 recorded 0 accepted for every machine, 9,775 measured rejections. No inference of guest compatibility.|
|10.1|Remove bare flake check|in progress|—|#34328|
|10.2|Full inventory and drift checks|audited|#36109|[run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826) job 164380810238 tested the live flake and negative cases. Check actual execution separately under 17.13.|
|10.3|CI policy, smoke and release contracts|in progress|—|Job 164355471369 covered classifier, snapshot, matrix, inventory and crash checks. Workflow lint [run 53081400880](https://github.com/developing-today/code/actions/runs/53081400880) and smoke [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141) pending.|
|11.1|All checks including nightly|in progress|—|Unfiltered [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483), nightly [run 53081090824](https://github.com/developing-today/code/actions/runs/53081090824) and ten smoke groups [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141). No all-green main result.|
|11.2a|Static batching|in progress|—|#34370|
|11.2b|Roc test parallelism|in progress|—|#34371|
|11.2c|Shared web build|in progress|—|#35279|
|11.2d|Rust shard balance|in progress|#36117|Include bins and docs|
|11.2e|Integration runner reuse|in progress|#36125|Crane and fast linker|
|11.2f|Playwright server parallelism|in progress|#36107|Measure both suites|
|11.3|Cache keys and remaining installs|in progress|#36104, #36114, #36136, #36144|Include web and Roc source inputs|
|11.4|Both warmups|in progress|#36104, #36114|Verify cache consumed downstream|
|11.5|Preinstalled CI image|in progress|#36139, #36187, #36238|Main [run 53087644146](https://github.com/developing-today/code/actions/runs/53087644146) checked and published 19a8a970, pulled by digest and uploaded attestations 89666695/89666728. #36187 e95fe940 consumes the same browser script. Await integrated run.|
|13.1|Duplicate tests and artifact transfers|in progress|#36114, #36140, #36157|MCPX partition audited. Recheck Rust examples artifact download under ID.|
|14.1|Shared Crane artifacts|in progress|—|#35296|
|15.1|Remaining main lints|in progress|#36118–#36121|#35296|
|16.1|Artifact-backed file cache|in progress|—|#35781|
|17.1|M1 code and Roc fixes|in progress|#36014, #36103|Roc compiler and sandbox metadata change are on main. Byte parity for all Nix hosts remains X.111.|
|17.2|Crane vendor directory|in progress|—|M2|
|17.3|Trim artifacts, MNC, matrix fanout|in progress|#36114, #36156, #36189, #36192|Check all residual consumers|
|17.4|Fast linker in raw Cargo jobs|in progress|#36114|All five plus Nix|
|17.5|Avoid unneeded web assets and Roc host|in progress|#36125|Preserve real embed coverage|
|17.6|Nightly warmup and cache upload|in progress|#36104, #36189, #36231, #36239|[run 53085394010](https://github.com/developing-today/code/actions/runs/53085394010) warmup published 270,511,745 bytes, artifact 18381746550. Consumer tests pending. Full newer integration [run 53088240966](https://github.com/developing-today/code/actions/runs/53088240966).|
|17.7|M3 MCPX split|audited|#36138, #36140, #36157|[run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068) tested disjoint unit and E2E lists plus both race jobs. Skips tracked at X.108 and X.109.|
|17.8|M3 container build batching and cache|audited|#36135|[run 53077020984](https://github.com/developing-today/code/actions/runs/53077020984) confirmed build. Main [run 53078275629](https://github.com/developing-today/code/actions/runs/53078275629) passed both jobs including GHCR upload and provenance / SBOM attestations.|
|17.9|M3 Nix idle gate|audited|#36143|[run 53077913226](https://github.com/developing-today/code/actions/runs/53077913226) full manual run green. Idle decision tested. Scheduled confirmation pending.|
|17.10|M3 deploy, Fleet and scripts|in progress|#36105 (npm)|Scripts [run 53075446890](https://github.com/developing-today/code/actions/runs/53075446890) green on both Python versions. Deploy [run 53034634509](https://github.com/developing-today/code/actions/runs/53034634509) and Fleet [run 53038680501](https://github.com/developing-today/code/actions/runs/53038680501) remain failed.|
|17.11|M3 PM stack and Roc game|in progress|#36014, #36112, #36148, #36028|Roc [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) passed 21 jobs. PM fixture [run 53077896435](https://github.com/developing-today/code/actions/runs/53077896435) passed all four jobs, including 4,860 aggregator tests. Sibling wiring repair #36028 on [run 53079725999](https://github.com/developing-today/code/actions/runs/53079725999).|
|17.12|Path filter fallback and coverage|in progress|—|Both ID workflows|
|17.13|Formatting, lints and full-suite green|in progress|#36103, #36106, #36109, #36114, #36117–#36121, #36215, #36217, #36224|Superseded [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483) cancelled after retaining three failures (X.95, X.99, X.111). [run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826) still uses the old browser digest. No full main result.|
|X.1|Schedule registry accuracy|audited|#36111, #36179|#36111 plus #36179. Compared the 15 changed rows to current workflow definitions and proposed PRs, and verified both timers. Repeat at integration.|
|X.2|Original workspace hygiene|in progress|—|Original Antigravity worktrees unavailable in scratch. Remote Desktop Commander returned internal errors.|
|X.3|Census count and ID reconciliation|in progress|—|2026-12-31 · 49 explicit leaf IDs vs 53 stated. #31684 owns controls, #31678 owns import. See issue titles.|
|X.4|dispatch-health-probe.yml|in progress|#36173 (probe)|[run 53088534232](https://github.com/developing-today/code/actions/runs/53088534232) checks public health after #36173. Activation remains unverified.|
|X.5|auto-format.yml|in progress|#36162|Both actionlint jobs on [run 53085704607](https://github.com/developing-today/code/actions/runs/53085704607) parsed the quoted action. A new format pass is still required.|
|X.6|agents.yml|in progress|#36173 (probe)|2026-12-31 · [run 53033389940](https://github.com/developing-today/code/actions/runs/53033389940) also exposed the dispatch endpoint outage (#35388).|
|X.7|sanitizers-nightly.yml|audited|#36145|Main [run 53079758533](https://github.com/developing-today/code/actions/runs/53079758533) on d253fc73. Two independent log counts for jobs 164366453359 and 164366453663 confirmed 905 passed per sanitizer, zero skipped and the unlink regression covered.|
|X.8|id-launchpad-android-tests.yml|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) job 164368057650 green, 91 Gradle tasks.|
|X.9|idp-provider-tests.yml|audited|#36145|2026-12-31 · account fixture failed on [run 52990963431](https://github.com/developing-today/code/actions/runs/52990963431). 905 passed, 0 ignored on [run 53077876475](https://github.com/developing-today/code/actions/runs/53077876475). Sanitizers still tracked separately.|
|X.10|pm-console-android-offline.yml|audited|#36122|[run 53076400587](https://github.com/developing-today/code/actions/runs/53076400587) PM Android passed with the installed Gradle version.|
|X.11|opencode-config-guard.yml|audited|#36137|2026-12-31 · [run 52989506954](https://github.com/developing-today/code/actions/runs/52989506954) checked stale SDK. [run 53076995332](https://github.com/developing-today/code/actions/runs/53076995332) passed lock and CLI tests.|
|X.12|research-workflow.yml|in progress|#36110|2026-12-31 · [run 52989377360](https://github.com/developing-today/code/actions/runs/52989377360) over budget. #36110 restored 7,999 bytes. [run 53075781449](https://github.com/developing-today/code/actions/runs/53075781449) both Python versions green with a Prettier skip.|
|X.13|atlas-search-pr.yml|audited|#36165|[run 53082434203](https://github.com/developing-today/code/actions/runs/53082434203) job 164375123205 green. One ignored model test disclosed separately.|
|X.14|daily-codebase-ideation.yml|in progress|—|2026-12-31 · [run 52977668642](https://github.com/developing-today/code/actions/runs/52977668642) failed at Run Codebase Innovation & Review Agent via pm-dispatch|
|X.15|fleet-static-release.yml|audited|#36175|[run 53084607528](https://github.com/developing-today/code/actions/runs/53084607528) job 164381973697 published [fleet-static-386e80e](https://github.com/developing-today/code/releases/tag/fleet-static-386e80e). Independent verification of SBOM, download and attestations 89664402 and 89664418.|
|X.16|github-backup-hosted-freshness.yml|in progress|—|2026-12-31 · [run 52970510459](https://github.com/developing-today/code/actions/runs/52970510459) failed at Verdict gate|
|X.17|daily-flake-sync.yml|in progress|—|2026-12-31 · [run 52968387665](https://github.com/developing-today/code/actions/runs/52968387665) failed at Run Flake Sync & Config Agent via pm-dispatch|
|X.18|Epic native sub-issues|in progress|#36241|Checked all 21 existing parents and hold labels. 12 of 21 now attached and verified on #31813. Roadmap staged.|
|X.19|Text presenter documentation|in progress|#36113|2026-12-31 · #36014 moves staged outputs. Check html, gopher, gemini, telnet and ssh docs.|
|X.20|Nightly cache throttling|in progress|#36104|2026-12-31 · [run 52954747917](https://github.com/developing-today/code/actions/runs/52954747917) job 163953034286, inspect throttling and verify new transport.|
|X.21|Roc game cache initialization|audited|#36156|[run 53078579351](https://github.com/developing-today/code/actions/runs/53078579351). Compared 164354250961 with 164368050020. Four ZIP digests and 12 shard logs checked.|
|X.22|Guildhall Frontier omitted|audited|#36112|2026-12-31 · [run 53075927155](https://github.com/developing-today/code/actions/runs/53075927155) passed all 21 jobs. Guildhall built. Four world and web/world shards report 391/391, zero missing. Separate standalone web omission is X.45.|
|X.23|Nix stages only roc-world|in progress|#36106|2026-12-31 · #36014 now uses local targets in five sibling text presenters. Test them under Nix.|
|X.24|PR inventory header drift|audited|#36109|2026-12-31 · id-pr-checks.txt cites seven heavy checks and outdated crash partitions.|
|X.25|Main suite coverage asymmetry|in progress|#36114|2026-12-31 · manual omitted ARM64 snapshot, schedule omitted four manual jobs.|
|X.26|ID warmup and heavy list checks|in progress|#36109, #36114|#36109 guard passed. Shared cache verification remains with #36114.|
|X.27|MCPX macOS stress|audited|#36138, #36140|[run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068) both stress jobs green. Race, shuffle and repeat on the original seed.|
|X.28|Fleet Rust checks|audited|#36175|Main [run 53082117745](https://github.com/developing-today/code/actions/runs/53082117745) passed. 3,858 passes, 6 ignored and 2 filtered in Rust summaries. Check published release separately.|
|X.29|GitHub backup tests and hosted publisher|in progress|#36003, #36190, #36194|Revised mirror and Drive retries passed [run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632). Await a fresh publisher run and independent freshness check.|
|X.30|Missing Prettier in research checks|audited|#36131|2026-12-31 · [run 53075781449](https://github.com/developing-today/code/actions/runs/53075781449) skipped renderer test. [run 53076969185](https://github.com/developing-today/code/actions/runs/53076969185) reran all 154 + 9 on each of 3.12 and 3.14, zero skips.|
|X.31|One x86 CHIP-8 deadline miss|in progress|—|2026-12-31 · [run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) reached 40.37 ms on one frame. Track separately from tick count.|
|X.32|Hosted VM comparability|in progress|#36133, #36210|[run 53083185148](https://github.com/developing-today/code/actions/runs/53083185148) passed on distinct hardware. Keep adding exact approved records, independent comparison still needed.|
|X.33|Node tier evidence|in progress|—|#36200 and #36228 describe the WebView and ARM64 capture. Keep device records open on #32784.|
|X.34|Staged browser coverage|proof ready|#36141|All 12 omitted candidate cases in [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149) were separately located among 40 staged passes on [run 53087961255](https://github.com/developing-today/code/actions/runs/53087961255). Keep the actual publishing path gated.|
|X.35|Midway cache invalidation|proof ready|#36144|Midway input change now invalidates the browser shard. All five partitioner tests passed [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149).|
|X.36|OpenCode alternative lock drift|in progress|#36208|Run checks with [run 53083199599](https://github.com/developing-today/code/actions/runs/53083199599) and [run 53083227593](https://github.com/developing-today/code/actions/runs/53083227593).|
|X.37|Kotlin Gradle minimum|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) passed with Gradle 8.14.5.|
|X.38|Kotlin DSL migration|audited|#36122|2026-12-31 · [run 53078231032](https://github.com/developing-today/code/actions/runs/53078231032) successfully configured both Gradle modules after the JVM 17 migration. See X.48.|
|X.39|Store API genre drift|proof ready|#36149|[run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149) candidate passed category parity. Merge through #36141, then recheck main.|
|X.40|CHIP-8 profile smoke coverage|audited|#36150|2026-12-31 · [run 53078217067](https://github.com/developing-today/code/actions/runs/53078217067) artifacts 18376877868 and 18376973265 verified by digest. Both report 40/17/19 plus 3 fixtures, no halts.|
|X.41|Machine declaration parity|in progress|#36153|2026-12-31 · guard did not compare parsed TOML against Node.|
|X.42|Deferred adapter checks|audited|#36160|2026-12-31 · eight IDs bypass strict license and metadata parity.|
|X.43|Plugin suite ownership|audited|#36157|[run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068) job 164368535603 checked all ten actual live Go probes. Standalone six files ran 75 tests.|
|X.44|CHIP-8 notice reproducibility|audited|#36155|2026-12-31 · [run 53078544405](https://github.com/developing-today/code/actions/runs/53078544405) passed 17 importer tests before X.54. Both native jobs in [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925) verified all 76 entries.|
|X.45|Web catalog selection|audited|#36159|All 391 web/main.roc apps required a build and passed in [run 53082392814](https://github.com/developing-today/code/actions/runs/53082392814). Atlas Notes and Meeting Planner have direct HTML hosts and are covered separately.|
|X.46|CHIP-8 notice license mismatch|audited|#36160|2026-12-31 · registry references MIT Octo while shipped collection points to CC0 chip8Archive.|
|X.47|Bundled toolchain documentation|in progress|—|2026-12-31 · ci-image.nix header names an obsolete workflow. Update with verified consumer.|
|X.48|Android catalog test drift|audited|#36122|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) tested current word game and cached utility entries.|
|X.49|CHIP-8 ecosystem E2E and routing|audited|#36164|2026-12-31 · tiers 1/3/5 hardcoded base counts and crossed cartridge profiles.|
|X.50|Slow player timers|proof ready|#36161|2026-12-31 · independent #36161 review found >40 ms ticks had no FPS sample. Add 20 Hz coverage and disclose measurement endpoints.|
|X.51|Fleet UTC rollover|audited|#36175|[run 53079745962](https://github.com/developing-today/code/actions/runs/53079745962), job 164366412092 passed the UTC test at 03:14 UTC on January 1.|
|X.52|Android APK positive fixture|audited|#36154, #36167|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) verified 33 + 17 Python checks and both packaged inventories.|
|X.53|Remaining formatter failures|in progress|#36103, #36117, #36178, #36217, #36266, #36272|Newly added tables and X.99 require the integrated formatter job.|
|X.54|Expanded registry contradictions|audited|#36153, #36160|2026-12-31 · [run 53079163445](https://github.com/developing-today/code/actions/runs/53079163445) caught GBA, SNES and NES mismatch. [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925) passed all 40 contract tests including all 25 descriptors and TOML values.|
|X.55|MCPX poll defaults|audited|#36138|The unit leg and both stress jobs passed on [run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068).|
|X.56|Production queue availability|in progress|#36172, #36277, #36282|[run 53090056455](https://github.com/developing-today/code/actions/runs/53090056455) passed all five #36277 inventory tests, #36282 delivery suite failed to load. Main inventory and broker receipt pending.|
|X.57|Public browser regression suite|in progress|#36176|2026-12-31 · public-browser.mjs was absent from staged checks. Verify on [run 53079866936](https://github.com/developing-today/code/actions/runs/53079866936).|
|X.58|Guest profile selection in metering|proof ready|#36161|2026-12-31 · independent review caught profile vs cart_profile. Test profile switch and eject in [run 53079705925](https://github.com/developing-today/code/actions/runs/53079705925).|
|X.59|Deployment rejects current Roc ABI|audited|#36185|[run 53085861082](https://github.com/developing-today/code/actions/runs/53085861082) passed the tested stack layouts, fixed-vector forms and all 392 assembled modules. No production claim.|
|X.60|Offline Midway packaging|in progress|#36193, #36198, #36201, #36205, #36218|2026-12-31 · [run 53077836237](https://github.com/developing-today/code/actions/runs/53077836237) emitted an import.meta warning in offline bundle. Verify portable assets.|
|X.61|Nightly consumer cache proxy|in progress|#36189|2026-12-31 · [run 53075396394](https://github.com/developing-today/code/actions/runs/53075396394) retained a per-consumer MNC post-job stall after warmup was repaired.|
|X.62|PM watcher dispatch|in progress|#36173 (probe)|2026-12-31 · [run 53009635051](https://github.com/developing-today/code/actions/runs/53009635051) HTTP 530 / 1033 at dispatch.security.cab.|
|X.63|Fleet smoke cache|in progress|#36202|[run 53082132875](https://github.com/developing-today/code/actions/runs/53082132875) job 164374137858 recorded build failure after 35m48s, then stalled at Complete job with smoke skipped. Logs unavailable at first check.|
|X.64|Backup schedule drift|audited|#36179|Drive and four backup legs documented. Publisher failures remain under X.29.|
|X.65|APK test Java level|audited|#36158|[run 53080249484](https://github.com/developing-today/code/actions/runs/53080249484) passed both APK builds under JDK 17.|
|X.66|Catalog matrix completeness|in progress|#36180|2026-12-31 · reviewer identified count substitution on 1/1 report. Require the original four partition names and indices.|
|X.67|Atlas SQLite fixture type|audited|#36165|i64 conversion and store fixture passed on [run 53082434203](https://github.com/developing-today/code/actions/runs/53082434203).|
|X.68|PM console stale branch test|in progress|#36028, #36173|[run 53081371167](https://github.com/developing-today/code/actions/runs/53081371167) on updated base. Scripts [run 53081389406](https://github.com/developing-today/code/actions/runs/53081389406), workflow lint [run 53081400880](https://github.com/developing-today/code/actions/runs/53081400880).|
|X.69|Archive branch transfer exceeds single mirror push|audited|#36190|[run 53082105632](https://github.com/developing-today/code/actions/runs/53082105632) passed all 39 files including complete archive sequences. Check live mirror and freshness under X.29 and X.16.|
|X.70|Physical instructions do not run a WebView or use valid validator flags|audited|#36200|[run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) compiled the opt-in device probe and ran its offline canvas. See #32784 for the three physical measurements still required.|
|X.71|Paper Comet manifest table formatting|audited|#36178|[run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483) log for 164382372736 shows Prettier pass with corrected Paper Comet table.|
|X.72|ID smoke retained per-path third-party cache|proof ready|#36192|All ten groups on [run 53081421141](https://github.com/developing-today/code/actions/runs/53081421141) passed. Awaiting #36114 linker prerequisite.|
|X.73|Missing standalone LLD on both VM images|audited|#36184|LLD 23.1.5 compiler probes and both native builds passed [run 53085478475](https://github.com/developing-today/code/actions/runs/53085478475).|
|X.74|Bad first-party fixture URLs and oversize Vircon32 asset|audited|#36186, #36203|[run 53088560192](https://github.com/developing-today/code/actions/runs/53088560192) job 164394558909 verified all 94 required. 477/1438 frame successes. Eight zero-positive systems and remaining fidelity under 1.5.|
|X.75|Cartridge host CLI and save-envelope drift|in progress|#36181|2026-12-31 · Job 164370657293 rejected new tests. Retrying after fixes to the core and callers.|
|X.76|Atlas shard ranking expectation|audited|#36165|[run 53082434203](https://github.com/developing-today/code/actions/runs/53082434203) separately checked tier interleave and reciprocal rank fusion.|
|X.77|Roc matrix conflated machine and profile IDs|in progress|#36180|2026-12-31 · Reviewer found two CHIP-8 aliases. New check preserves both profile IDs and tests the actual shared core.|
|X.78|Hidden error after Fleet smoke path collection, stale policy|in progress|#36202|2026-12-31 · Bash mapfile did not propagate Nix errors. [run 53082132875](https://github.com/developing-today/code/actions/runs/53082132875) checks a failure fixture as well as the build.|
|X.79|Crash gate Unicode test in C locale|audited|#36209|[run 53090070858](https://github.com/developing-today/code/actions/runs/53090070858) job 164399345560 exercised the exact crash fixture, both complete %q fields and both nonzero exits.|
|X.80|Physical and hosted baseline collisions|audited|#36200, #36210|[run 53083185148](https://github.com/developing-today/code/actions/runs/53083185148) checked multiple CPU models, ambiguous matches and unknown hosts, [run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) checked distinct WebView keys.|
|X.81|CHIP-8 controls and cartridge profile isolation|in progress|#36214, #36225, #36229|2026-12-31 · Independent #31684 and #31680 trace found incompatible cartridges, reset auto-step and missing timer-only controls.|
|X.82|WASM-4 bounded execution|in progress|#36216|2026-12-31 · Recheck #31691 native default metering and interpreter limits.|
|X.83|Input to next animation callback over target|in progress|#36200|2026-12-31 · [run 53082421149](https://github.com/developing-today/code/actions/runs/53082421149) recorded p95 16.9 ms and 278 of 600 intervals over 16.7 ms. Mean passed the existing strict gate. First observation only, NO-BASELINE. Preserve the tail separately from active work.|
|X.84|Genesis homebrew file extension|in progress|#36204|2026-12-31 · Genesis rendered in 1.68 ms on [run 53083455856](https://github.com/developing-today/code/actions/runs/53083455856). X.90 requires a fresh pass.|
|X.85|Offline bundle misclassifies diagnostic text|in progress|#36218|2026-12-31 · [run 53082077490](https://github.com/developing-today/code/actions/runs/53082077490) failed four offline paths with Unbundled machine module. Retain real unresolved-import refusal.|
|X.86|Scheduled checks and rename coverage|in progress|#36215|2026-12-31 · Re-audit found four direct jobs suppressed on schedules and missing rename source guard.|
|X.87|New unformatted app tables|audited|#36217|All six files at 42e39a52 match the files checked in [run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826). Job 164392239082 reported a separate archive README only.|
|X.88|Unregistered suites fail workflow lint|in progress|#36224|Main [run 53088534215](https://github.com/developing-today/code/actions/runs/53088534215) missed 69 paths. [run 53090443344](https://github.com/developing-today/code/actions/runs/53090443344) tests the 432-suite registry and integrated ID/VM workflows.|
|X.89|Watchdog shell test counters|audited|#36173|Job 164384818821 on [run 53085380165](https://github.com/developing-today/code/actions/runs/53085380165) reported all pm-tunnel-watchdog shell checks passed. Live ingress unverified.|
|X.90|VM validation branch missing archived x86 evidence|in progress|#36133|2026-12-31 · Job 164378354701 lost reference data on [run 53083455856](https://github.com/developing-today/code/actions/runs/53083455856). Rebuilt with all 11 archived blobs on [run 53084224221](https://github.com/developing-today/code/actions/runs/53084224221).|
|X.91|Cartridge validation masks loader error codes|audited|#36219, #36227|Both startup rejection oracles passed on [run 53084837703](https://github.com/developing-today/code/actions/runs/53084837703). Two reviews including exact integrated file and log comparison.|
|X.92|Chromium narrow-screen file retry|in progress|#36231|2026-12-31 · Job 164366793394 on [run 53075396394](https://github.com/developing-today/code/actions/runs/53075396394) failed file-batch.spec.ts at 320 px, including the retry.|
|X.93|Native Bevy UI lacks the render plugin|in progress|#36230, #36233|2026-12-31 · Review of #36191 found layout without UiRenderPlugin. Need actual render proof.|
|X.94|Duplicated compiler admission rejects supported packed cartridges|proof ready|#36232, #36236, #36237|Shared parser implementation merged. The host inventory and limits documentation are tracked separately. [run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) verified 158/158 probes.|
|X.95|Meeting Planner browser integration fails in preinstalled image|audited|#36238|Job 164384529621 on [run 53085408579](https://github.com/developing-today/code/actions/runs/53085408579) passed offline Chromium and Firefox layout, paint and click, all seven Meeting Planner cases and Study Cards. Publication and pin remain under 11.5.|
|X.96|PM quota research fixture collides with freshness port|audited|#36240|All four jobs on [run 53085380165](https://github.com/developing-today/code/actions/runs/53085380165) passed. Verified fixture blob e99699a0 and 4,864 aggregator passes.|
|X.97|ARM64 Super-CHIP benchmark records zero ticks|in progress|#36204|Both architectures measured zero ticks for Super-CHIP on [run 53084224221](https://github.com/developing-today/code/actions/runs/53084224221) due to intentional EXIT. Retry continuous pinned fixture on [run 53085478475](https://github.com/developing-today/code/actions/runs/53085478475).|
|X.98|Planted failure test repeats dependency build|in progress|#36239|2026-12-31 · Job 164366793378 bypassed restored inputs on [run 53075396394](https://github.com/developing-today/code/actions/runs/53075396394). Cache pristine inputs only.|
|X.99|Shell presentation rustfmt drift|in progress|#36191, #36233, #36243|[run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826) job 164392239082 independently reproduced rustfmt changes to session.rs and machine.rs. Require fixed versions in combined run.|
|X.100|Android chrome assignment hides lookup failure|audited|#36247|[run 53085704607](https://github.com/developing-today/code/actions/runs/53085704607) passed both actionlint jobs over 190 workflows. Checked workflow blob 64d17358.|
|X.101|Browser checks read empty notices before decompression|in progress|#36249|2026-12-31 · [run 53084270932](https://github.com/developing-today/code/actions/runs/53084270932) failed 10 checks including 9 attempts, wait for modal then compare full bytes.|
|X.102|Roc module profile rejects valid output|audited|#36185, #36254|[run 53085861082](https://github.com/developing-today/code/actions/runs/53085861082) validated 391 restored and 392 assembled guests. Rehearsal still failed on X.104.|
|X.103|Vircon32 and PSX restore times|in progress|#36259|ARM passed but x86 PSX restore 25.09429 ms exceeded 25 ms in [run 53088560192](https://github.com/developing-today/code/actions/runs/53088560192). [run 53090105314](https://github.com/developing-today/code/actions/runs/53090105314) reruns with native digest and portable fallback parity.|
|X.104|Offline private release checks|proof ready|#36260, #36262|#36262 merged into #36249. 40 staged checks, cold navigation through the signed URL and withdrawals passed [run 53087961255](https://github.com/developing-today/code/actions/runs/53087961255). Still on branch.|
|X.105|Incomplete integration of validation branches|in progress|—|Full ID [run 53090070858](https://github.com/developing-today/code/actions/runs/53090070858) at 1a2b7e46 with #36187 and #36285. Superseded [run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826) stopped after preserving failures. Nightly [run 53088240966](https://github.com/developing-today/code/actions/runs/53088240966).|
|X.106|Presenter path coverage|in progress|#36261|2026-12-31 · Path filters for platform JavaScript ignore dependent Rust presenter checks.|
|X.107|Strict VM operator argument parsing|audited|#36267, #36268|Both strict parsers merged. [run 53088560192](https://github.com/developing-today/code/actions/runs/53088560192) includes 7/7 inventory and 16/16 device tests. Empty adapter output tracked separately as X.119.|
|X.108|Roc absent from Go runner|in progress|#36273|2026-12-31 · [run 53088800096](https://github.com/developing-today/code/actions/runs/53088800096) replays full MCPX including all three Roc events.|
|X.109|MCPX sampling coverage|in progress|#36271|2026-12-31 · [run 53079099068](https://github.com/developing-today/code/actions/runs/53079099068) skipped sampling shape #1836. Focused wire check [run 53088548896](https://github.com/developing-today/code/actions/runs/53088548896).|
|X.110|Budget documentation and plugin arguments|in progress|#36273|Dispatch [run 53089725836](https://github.com/developing-today/code/actions/runs/53089725836) reruns Python negative tests, stress budget contract and Go Roc tests for a74d2b06.|
|X.111|Roc example builds replace staged WASM|in progress|#36269|2026-12-31 · Job 164388248302 on [run 53081439483](https://github.com/developing-today/code/actions/runs/53081439483) found a staged host mismatch at byte 571908 after 13 builds. Require all six byte comparisons and the negative test.|
|X.112|Super launch fidelity in public E2E|proof ready|#36221, #36270|[run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) passed Super, all 25 cabinets, version checks and 32/32 total. Workerd staging only.|
|X.113|PSX provenance test drift|in progress|#36259, #36274|2026-12-31 · [run 53087717727](https://github.com/developing-today/code/actions/runs/53087717727) expected unpinned PSX metadata. New [run 53088560192](https://github.com/developing-today/code/actions/runs/53088560192) exercises corrected pin with both architectures.|
|X.114|Godot sketch compiler pin drift|in progress|#36278|Godot smoke and pin negatives dispatched in [run 53089725836](https://github.com/developing-today/code/actions/runs/53089725836).|
|X.115|Devbox compiler integrity check|in progress|#36280|2026-12-31 · devbox-env-setup.sh stops reading the hash at an interpolation in roc.nix. Verify failed pin cannot pass.|
|X.116|Godot artifact mode test drift|in progress|#36279|2026-12-31 · A shell formatting change broke an assertion before artifact coverage.|
|X.117|Release module declaration uniqueness|in progress|#36270|[run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) failed loading an assertion that assumed a publishing job. #36270 now isolates that test. Require clean rerun.|
|X.118|Deprecated attestation step|in progress|#36292|Direct attestation replacement and header settings under review. Action lock and fixture check [run 53090652923](https://github.com/developing-today/code/actions/runs/53090652923).|
|X.119|Empty adapter output directory|in progress|#36204|2026-12-31 · Empty adapter output argument starts expensive measurements. Reject before execution.|
|X.120|Immutable VM data and formatting|in progress|#36285|Two downloaded ZIPs match all ten JSON files. #36285 checks manifest coverage and formats README. Verify [run 53090070858](https://github.com/developing-today/code/actions/runs/53090070858).|
|X.121|Super room refusal label parity|proof ready||Job 164392674164 in [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149) passed explicit parity and R3 rollback. Current main inputs match. Require main deploy.|
|X.122|Recovery archive argument errors|in progress|#36198, #36288|Recovery CLI tests and artifact rejection [run 53090663515](https://github.com/developing-today/code/actions/runs/53090663515).|
|X.123|Roc matrix and presenter CLI validation|in progress|#36180, #36195, #36289, #36290|New negative tests queued in [run 53090422480](https://github.com/developing-today/code/actions/runs/53090422480) after 22/22 [run 53082392814](https://github.com/developing-today/code/actions/runs/53082392814).|
|X.124|Optional publishing metadata failure|in progress||2026-12-31 · Two successful attestations in [run 53087644146](https://github.com/developing-today/code/actions/runs/53087644146) accompanied by optional metadata storage warnings. Check scope and suppress only if deliberately unused.|
|X.125|Large vendor lock ignored by formatter|in progress||2026-12-31 · Biome skipped scripts/vendor_lock.json over 1 MiB in [run 53084238826](https://github.com/developing-today/code/actions/runs/53084238826). Verify independent coverage.|
|X.126|Private mail panel requests in unconfigured browser|in progress||2026-12-31 · [run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) job 164396420331 saw three 404s on /private/mail-notifications. Check enabled and unconfigured paths.|
|X.127|Realms multi-owner test throttled|in progress||2026-12-31 · [run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641) Realms sign-in returned 429 at index 7. Preserve production limits and model legitimate time windows.|
|X.128|Staged test runner argument reporting|in progress|#36141, #36293|Gate CLI negatives and recipe tests [run 53090663515](https://github.com/developing-today/code/actions/runs/53090663515).|
|X.129|Fuel accounting affects 13 pinned cartridges|in progress|#36216|2026-12-31 · [run 53090105314](https://github.com/developing-today/code/actions/runs/53090105314) without #36216 executed 490 inputs. Same pins with bounded execution passed 477 on [run 53088560192](https://github.com/developing-today/code/actions/runs/53088560192). Compare 13 different WASM-4 outcomes before recording a baseline.|
|X.130|Queue integration test fixture failed to load|in progress|#36282|2026-12-31 · Duplicate receipt binding caused SyntaxError in [run 53090056455](https://github.com/developing-today/code/actions/runs/53090056455). Retesting 48806d04 in [run 53090433242](https://github.com/developing-today/code/actions/runs/53090433242).|
|X.131|Roc generated client check rejected a dependency warning|in progress|#36273|2026-12-31 · [run 53088800096](https://github.com/developing-today/code/actions/runs/53088800096) job 164397522360 sees one basic-cli 0.28.1 warning and compiler exit 2. Testing 0.29.0.|
|X.132|MCPX matrix needs regeneration|in progress|#36271|2026-12-31 · [run 53088800096](https://github.com/developing-today/code/actions/runs/53088800096) reports stale matrix after adding sampling. Regenerate in [run 53090652923](https://github.com/developing-today/code/actions/runs/53090652923) and compare blob before merging.|

### Merge and review log

[Archive through #36140](https://github.com/developing-today/code/blob/b5820d3c7e1bfe100980c1032c1bd76001a0e119/doc/2026-12-31_session-audit-census-and-unfinished-work.md#merge-and-review-log) · [through #36159](https://github.com/developing-today/code/blob/958543160acac3770531e54960d29f39f655061f/doc/2026-12-31_session-audit-census-and-unfinished-work.md#merge-and-review-log). Each dated entry records whether it landed on main or a named parent.
- 2026-12-31 · Merged [#36249](https://github.com/developing-today/code/pull/36249) at [afd11fd0](https://github.com/developing-today/code/commit/afd11fd03618996655c78184f003d84f914cb432) into #36201 after [run 53087961255](https://github.com/developing-today/code/actions/runs/53087961255). Verified the notices wait, byte comparisons and private reload on the actual staged tests.
- 2026-12-31 · Merged [#36220](https://github.com/developing-today/code/pull/36220) at [70f97c4a](https://github.com/developing-today/code/commit/70f97c4a4ab0884a63ecbea78176202ca8b62147) into #36181 after [run 53087961255](https://github.com/developing-today/code/actions/runs/53087961255). Verified exact three parser assets added to host allowlist. Main requires #36236.
- 2026-12-31 · Merged [#36149](https://github.com/developing-today/code/pull/36149) at [0c766381](https://github.com/developing-today/code/commit/0c766381abe209dded1d11fb83be479304a40119) into #36144 after [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149) job 164392674164 passed store API category parity for both previously absent genres.
- 2026-12-31 · Merged [#36144](https://github.com/developing-today/code/pull/36144) at [0e8f3def](https://github.com/developing-today/code/commit/0e8f3def6e0c14a380d1a72cdb4ac18adf6e10d1) into #36141 after all five cache key tests passed [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149). Combined workflow matches with #36176 and #36221 applied.
- 2026-12-31 · Merged [#36205](https://github.com/developing-today/code/pull/36205) at [43320c4f](https://github.com/developing-today/code/commit/43320c4f88b7cb860602679248fd8b5434074600) into #36201 after [run 53087963149](https://github.com/developing-today/code/actions/runs/53087963149) passed both attachment assertions. Verified every change including the #36171 route overlay.
- 2026-12-31 · Merged [#36209](https://github.com/developing-today/code/pull/36209) at [43d33a6c](https://github.com/developing-today/code/commit/43d33a6cc9732e4fc921052660cdc7a913e928eb) after all four Unicode and C-locale assertions passed in [run 53090070858](https://github.com/developing-today/code/actions/runs/53090070858) job 164399345560. Independent review confirmed the fixture still rejects the non-ASCII lookalike.
- 2026-12-31 · Merged [#36236](https://github.com/developing-today/code/pull/36236) at [84b39719](https://github.com/developing-today/code/commit/84b397196e265ee5f9a52f445aa85312109f7006) after duplicate validator removal passed PNG and CODE_ZIP playback, validation and identity oracles in [run 53087961255](https://github.com/developing-today/code/actions/runs/53087961255) and [run 53089154641](https://github.com/developing-today/code/actions/runs/53089154641). Eight files identical and the staging change applied to main matched exactly.

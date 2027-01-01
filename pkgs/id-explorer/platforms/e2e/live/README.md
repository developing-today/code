# Live-Deployment Browser E2E Suite

Real headless Chromium end-to-end verification against the live deployed
ID Explorer / Launchpad Worker (`https://id-launchpad.developing-today.workers.dev`
by default). Zero mocked network responses, zero skipped checks.

## Usage

```bash
# Run against the default live deployment (https://id-launchpad.developing-today.workers.dev)
node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs

# Override target origin via environment variable or CLI flag
LIVE_BASE_URL=https://id-launchpad.developing-today.workers.dev \
  node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs

node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs \
  --base-url https://id-launchpad.developing-today.workers.dev \
  --expected-sha "$(git rev-parse HEAD)" \
  --json /tmp/live-e2e-report.json

# Run offline #3352 CLI contract unit tests
node --test pkgs/id-explorer/platforms/e2e/live/test_live_deployment_e2e_cli.test.mjs
```

## What It Verifies

1. **`GET /version`** returns the complete 40-character deployment SHA before and after the browser checks. Pass `--expected-sha` to require that specific revision.
2. **`/try/store/`** renders distinct `Platforms` and `Cartridge machines` tabs with honest `#32083` classification and zero uncaught page errors, console errors, or HTTP >= 400 responses.
3. **`/try/super/`** renders `canvas#world`, `header#hud`, and menu links to `/try/system/wasm4/` and `/try/store/` with zero errors and no generic platform labels.
4. **`/try/runtimes/v1/`** and the saved-link alias **`/try/platforms/`** (bare, `?id=chip-8`, `?id=wasm-4`, and `?id=roc-world` negative control) enforce the `#32083` separation between `cartridge-machine` runtimes and genuine `id-roc-platform` entries. Each non-bare preview must complete its source revision GET and match the expected release before the next navigation; all network monitors remain strict.
5. **System cabinets** open all 25 registered profiles independently. The heading, profile, selected item and current link must match. Each cabinet must present its first-use notice, license text, real catalog choices, supported status, runtime classification and diagnostics while the test pauses, saves, observes one redraw on Step and verifies that Restore redraws the same pixels. Hosted diagnostics must identify this release.
6. **Full notices** must match the complete checked-in third-party notices file byte for byte. Every profile must show the correct family attribution, SPDX identifier and the complete embedded CC0 license.
7. **Anonymous timing probes** read the catalog actor and the D1 run list without cookies. The browser must receive the release ID and fresh Worker, actor, catalog round-trip and D1 timings. Time to first byte minus Worker duration estimates the transport overhead. A negative residual is unknown. These phases can overlap. Queue timing belongs to the asynchronous consumer.

The full report contains 32 checks. A successful run requires all 32, no skipped checks and one consistent revision throughout.

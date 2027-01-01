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
  --json /tmp/live-e2e-report.json

# Run offline #3352 CLI contract unit tests
node --test pkgs/id-explorer/platforms/e2e/live/test_live_deployment_e2e_cli.test.mjs
```

## What It Verifies

1. **`GET /version`** returns HTTP 200 JSON with a fresh deployed git commit SHA (rejects stale `7d4ac7130`).
2. **`/try/store/`** renders distinct `Platforms` and `Cartridge machines` tabs with honest `#32083` classification and zero uncaught page errors, console errors, or HTTP >= 400 responses.
3. **`/try/super/`** renders `canvas#world`, `header#hud`, and menu links to `/try/system/wasm4/` and `/try/store/` with zero errors and no generic platform labels.
4. **`/try/runtimes/v1/`** and the saved-link alias **`/try/platforms/`** (bare, `?id=chip-8`, `?id=wasm-4`, and `?id=roc-world` negative control) enforce the `#32083` separation between `cartridge-machine` runtimes and genuine `id-roc-platform` entries.
5. **System cabinets** (`/try/system/chip8/`, `/try/system/wasm4/`, `/try/system/nes/`, `/try/system/gba/`, `/try/system/pico8/`) return HTTP 200, boot to `data-state="ready"`, render all 20 switcher entries and execution controls, exercise `#btn-step`, display honest `#32083` cartridge-machine classification, and mount the privacy-safe `VM Performance Diagnostics` panel with zero JS/WASM/CSP or HTTP >= 400 errors.

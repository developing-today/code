# Driftline (`driftline`)

> Canonical per-game specification for `#28437` and `#28315`.

## Metadata

| Field                  | Value                                                                                                                                                        |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Slug**               | `driftline`                                                                                                                                                  |
| **Title**              | Driftline                                                                                                                                                    |
| **Status**             | `prototype`                                                                                                                                                  |
| **Type**               | `platform-demo`                                                                                                                                              |
| **Genre / Tags / Era** | Real-time arcade steering / live-room demo; lockstep, WebAssembly, multiplayer; modern-arcade                                                                |
| **Catalog Issue(s)**   | #28437, #28450 (Set 5), #28444 (latency targets)                                                                                                             |
| **Program Issue(s)**   | #28315, #27657, #27692                                                                                                                                       |
| **Code Location**      | `pkgs/id-explorer/ (built artifact `built/try/live/driftline.wasm`; tests `test/live-room.test.mjs`, `test/live-session.test.mjs`)`                          |
| **Drive Provenance**   | Baseline Super/warehouse spec (`1BaVg2Q7_RGFIbxw2ObwsYUhuToUq86xcZM6MLc_u6mM`); `pkgs/id-explorer/README.md:63` (`LIVE_WASM=built/try/live/driftline.wasm`). |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                                                                                 |

## Core Concept

Compact real-time Wasm live-room game/demo used to verify the browser live-room session stack, lockstep input transport, and multi-client state convergence inside `pkgs/id-explorer`. Serves as the smoke target for live WebSocket room latency and Wasm sandbox execution.

## Mechanics

- **Live Input Loop:** Clients connect to a shared room, submit discrete directional/drift inputs, and receive authoritative tick broadcasts.
- **Prediction & Reconciliation:** Clients beyond 10 ms RTT apply local input prediction and reconcile smoothly on authoritative room deltas.
- **Session Lifecycle:** Join, ready, active play, disconnect handling, and deterministic catch-up from room state.

## Features

- **CI Verification Harness:** Exercised on every `id-explorer-deploy.yml` run via `LIVE_WASM=built/try/live/driftline.wasm node --test test/live-room.test.mjs test/live-session.test.mjs`.
- **Gap Note:** Source `.roc` path is not under `pkgs/id/apps/driftline/`; document and consolidate source linkage under `#28315`.

## Tech & Protocol Contracts

- **`app.toml` Targets:** host-native (see Code Location)
- **Default Surface / Line Mode:** `canvas/web` / `n/a`
- **Web Route / Wasm Bundle:** `n/a` / `built/try/live/driftline.wasm`
- **Purity & Permissions:** `host-managed` · permissions: `see source`
- **Graph Schema:** `id.driftline/v1` (live room tick frames & session transcript; no standalone `pkgs/id/apps/driftline/app.toml` on `main`)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field            | Value / Target                                                         |
| ---------------- | ---------------------------------------------------------------------- |
| Transport        | WebSocket deltas batched per tick                                      |
| Latency target   | `10 ms` same-metro room DO; `< 1 ms` local prediction apply (`#28444`) |
| Current CI smoke | `test/live-room.test.mjs` + `test/live-session.test.mjs`               |

## UX & Accessibility Rules

- Graceful visual freeze + offline asterisk indicator when WebSocket drops.
- Smooth interpolation between batched ticks (avoid teleporting peers).
- Reconnect revalidation before re-entering ranked/shared state.

## Code, Tests & Assets Links

- Source: `pkgs/id-explorer/ (built artifact `built/try/live/driftline.wasm`; tests `test/live-room.test.mjs`, `test/live-session.test.mjs`)`
- Manifest: no standalone `pkgs/id/apps/<slug>/app.toml` on `main` (see code path above)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)

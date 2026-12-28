# ID Docs Drift Audit — Slice 31: `shell-contract.v1.json` (rev 29) & `world-openapi.v1.json`

- **Snapshot commit**: `5f5ee18475e1238597a786d404ac844640f93028`
- **Generated (UTC)**: `2026-12-19T12:41:00Z`
- **Tracking**: Refs #27633 (parent epic #27623), Refs #20785, Refs #20792
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`92c41d8f`, 2026-12-28 UTC):** Re-verified against `origin/main` (`92c41d8f`). `pkgs/id/contract/shell-contract.v1.json` advanced from revision `29` to revision `30` (adding optional `retryable` boolean on `error` frames; transport/phase/class/frame/feature/reserved counts remain unchanged: 4 transports, 4 phases, 7 classes, 56 client + 47 server = 103 frames, 6 features, 4 reserved). `SC29-01` (`pkgs/id/book/reference/websockets.md:226,269-271`) is now **resolved** and documents revisions 28–30; `world-openapi.v1.json` (`SC29-05`) remains 12 paths / 16 HTTP operations, with `/ws/world` registered at `pkgs/id/crates/id-web/src/world_ws.rs:202` (line `3675` is now inside a test assertion).

## Coverage Statement

- **Contracts audited**:
  - `pkgs/id/contract/shell-contract.v1.json` (`version: 1`, `revision: 30`, `max_frame_bytes: 1048576`, 4 transports, 4 phases, 7 classes, 56 client frames, 47 server frames, 6 features, 4 reserved)
  - `pkgs/id/contract/world-openapi.v1.json` (OpenAPI `3.1.0`, `info.version: "1"`, 12 paths, 16 HTTP operations)
- **Docs audited**: `pkgs/id/book/reference/websockets.md`, `pkgs/id/book/research/research-transports.md`, `pkgs/id/book/research/surface-coverage.md`, `pkgs/id/book/research/clients.md`, `pkgs/id/contract/**/*.md` (2 READMEs under `examples/public-shell/`)
- **Verdicts**: `2` holds | `3` drifted | `0` unverifiable

## Claim Verification Matrix

| ID        | Doc `file:line`                                      | Claim summary                                                                                                                                                     | Contract / Code `file:line`                                                                                                                                                                                                                                                   | Verdict                            | Disposition / Notes                                                                                                                               |
| --------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SC29-01` | `pkgs/id/book/reference/websockets.md:226,269-271`   | Documents shell contract milestones through rev 30 (`blob_put`, `preflight_query`, `error.retryable`)                                                              | `pkgs/id/contract/shell-contract.v1.json:4` (`"revision": 30`)                                                                                                                                                                                                                 | **holds**                          | Resolved: milestone bullets and server-frame table now cover revisions 28–30 cleanly.                                                             |
| `SC29-02` | `pkgs/id/book/research/research-transports.md:31,38` | States `shell-contract.v1.json` is "revision 17, frames up to 1 MiB" and "declares three transports"; marks HTTPS fallback "not in the contract's transport list" | `pkgs/id/contract/shell-contract.v1.json:4` (`"revision": 30`, `max_frame_bytes: 1048576`, `transports`: `['iroh', 'websocket', 'ssh-exec', 'https']` — 4 transports)                                                                                                         | **drifted**                        | Historical Pass snapshot is now behind by 13 revisions; `https` is now declared in `transports`. Mark snapshot date or update table.              |
| `SC29-03` | `pkgs/id/book/research/surface-coverage.md:14,20`    | Reports 78 shell frames (43 client, 35 server) and 3 shell transports at `id-shell` v1 revision 15 (superseding prior Slice 30 check against rev 25)              | `pkgs/id/contract/shell-contract.v1.json:4` (`revision: 30`, `client_frames: 56`, `server_frames: 47` = 103 total, `transports: 4`)                                                                                                                                           | **drifted**                        | Update snapshot from rev 15 (78 frames, 3 transports) to rev 30 (103 frames, 4 transports), or label explicitly as historical rev 15 measurement. |
| `SC29-04` | `pkgs/id/book/research/clients.md:18`                | Describes shell contract as "Version 1 revision 15"                                                                                                               | `pkgs/id/contract/shell-contract.v1.json:4` (`"revision": 30`)                                                                                                                                                                                                                | **drifted**                        | Historical snapshot rev 15; current contract is rev 30.                                                                                           |
| `SC29-05` | `pkgs/id/contract/world-openapi.v1.json`             | 12 paths / 16 operations covering `/api/world/*` and `/id/session/*` (`world_ws.rs` drift-tested)                                                                 | `pkgs/id/contract/world-openapi.v1.json` (`paths`: 12, HTTP ops: 16; `openapi: 3.1.0`; excludes `/ws/world` at `pkgs/id/crates/id-web/src/world_ws.rs:202`)                                                                                                                  | **holds**                          | Scope statement explicitly separates HTTP envelope (`world-openapi.v1.json`) from WebSocket frame protocol (`shell-contract.v1.json`).            |

## Live `shell-contract.v1.json` Rev 30 Summary

- `revision`: `30` (`version`: `1`, `max_frame_bytes`: `1048576`)
- `transports` (4): `iroh`, `websocket`, `ssh-exec`, `https`
- `phases` (4): `opening`, `query`, `install`, `joined`
- `classes` (7): `event`, `blob`, `ephemeral`, `query`, `control`, `admin`, `delegation`
- `client_frames`: `56` | `server_frames`: `47` | total: `103`
- `features` (6): `blob_put`, `screen_msgpack`, `screen_compress`, `agent_profile`, `surface`, `input_events`
- `reserved` (4): `presentation_tiers`, `focus`, `kitty_keyboard`, `client_providers`

## Re-runnable Verification Method

- `python3 -c 'import json; s=json.load(open("pkgs/id/contract/shell-contract.v1.json")); print(s["revision"], len(s["transports"]), len(s["classes"]), len(s["client_frames"]), len(s["server_frames"]))'`
- `python3 -c 'import json; w=json.load(open("pkgs/id/contract/world-openapi.v1.json")); print(len(w["paths"]), sum(len([m for m in v if m in ("get","post","put","delete","patch")]) for v in w["paths"].values()))'`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`

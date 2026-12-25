# ID Docs Drift Audit — Reference: Web UI & WebSockets (Slice 11)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T03:58:47Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/web-ui.md`, `pkgs/id/book/reference/websockets.md`
- **Total checkable behavioural/structural claims extracted**: 7
- **Verdicts**: `7` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                | Claim summary                                                                                                        | Code `file:line` (symbol)                                                                           | Verdict   | Disposition / Notes                                                                                                   |
| -------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------- |
| `WEB-01` | `pkgs/id/book/reference/web-ui.md:52,58`       | Editor and view routes take a wildcard name (`/edit/{*name}`, `/view/{*name}`), not `/edit/{hash}` or `/file/{name}` | `pkgs/id/crates/id-web/src/routes.rs:597,599 (`create_router_for_app`)`                             | **holds** | Exact match: `.route("/edit/{*name}", ...)` and `.route("/view/{*name}", ...)`.                                       |
| `WEB-02` | `pkgs/id/book/reference/web-ui.md:156-157`     | WebSocket routes include `/ws/collab/{doc_id}` (binary MessagePack) and `/ws/tags` (JSON text, server-to-client)     | `pkgs/id/crates/id-web/src/routes.rs:669,671 (`ws_collab_handler`, `ws_tags_handler`)`              | **holds** | Exact match on both registered WebSocket paths.                                                                       |
| `WEB-03` | `pkgs/id/book/reference/web-ui.md:163,168`     | `create_program_router` registers 14 paths (3 base routes + 10 world bridge HTTP routes + 1 world WebSocket)         | `pkgs/id/crates/id-web/src/routes.rs:550,571-573; `world_ws.rs:92,107-134``                         | **holds** | Exact match: 3 base routes (`/`, `/sw.js`, `/assets/{*path}`) + 10 `world_http_routes()` + 1 world socket = 14 paths. |
| `WEB-04` | `pkgs/id/book/reference/websockets.md:9-12`    | Four WebSocket endpoints exist: `/ws/collab/{doc_id}`, `/ws/tags`, `/ws/world`, and `/ws/stream`                     | `pkgs/id/crates/id-web/src/routes.rs:669,671; `world_ws.rs:92`; `default_home/stream_ui.rs:2234``   | **holds** | Exact match across all four WebSocket routes.                                                                         |
| `WEB-05` | `pkgs/id/book/reference/websockets.md:51,53`   | Collab keepalive uses `PONG_TIMEOUT = 30 min` and `DOCUMENT_CLEANUP = 1 h`                                           | `pkgs/id/crates/id-web/src/collab.rs:218-228 (`PING_INTERVAL`, `PONG_TIMEOUT`, `DOCUMENT_CLEANUP`)` | **holds** | Exact match: `Duration::from_mins(30)` and `Duration::from_hours(1)`.                                                 |
| `WEB-06` | `pkgs/id/book/reference/websockets.md:116-117` | World WebSocket frames are bounded by `MAX_FRAME_BYTES` and `SessionConfig::default` sets a 10 s join timeout        | `pkgs/id/crates/id-worlds/src/world_session/types.rs:53-61,112-144 (`SessionConfig`)`               | **holds** | Exact match: `join_timeout: Duration::from_secs(10)`.                                                                 |
| `WEB-07` | `pkgs/id/book/reference/websockets.md:233`     | Shell contract reaches revision 25 (`test_world_lock` / `world_lock_test`, #21488)                                   | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`)`                                      | **holds** | Exact match: `websockets.md` is synced to revision 25 (unlike `architecture.md:61` and `add-a-provider.md:41`).       |

## Re-runnable Verification Method

```bash
grep -nE '/edit/|/view/|/ws/collab|/ws/tags' pkgs/id/crates/id-web/src/routes.rs
sed -n '218,229p' pkgs/id/crates/id-web/src/collab.rs
grep -n 'join_timeout' pkgs/id/crates/id-worlds/src/world_session/types.rs
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
```

## Notes

- All 7 verified claims across `web-ui.md` and `websockets.md` hold verbatim against `id-web`, `id-worlds`, and `shell-contract.v1.json` (rev 25).
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `WEB-01` | `pkgs/id/book/reference/web-ui.md:52,58` | Editor and view routes take a wildcard name (`/edit/{*name}`, `/view/{*name}`), not `/edit/{hash}` or `/file/{name}` | `pkgs/id/crates/id-web/src/routes.rs:597,599 (`create_router_for_app`)` | **holds** | Exact match: `.route("/edit/{*name}", ...)` and `.route("/view/{*name}", ...)`. |
  | `WEB-02` | `pkgs/id/book/reference/web-ui.md:156-157` | WebSocket routes include `/ws/collab/{doc_id}` (binary MessagePack) and `/ws/tags` (JSON text, server-to-client) | `pkgs/id/crates/id-web/src/routes.rs:669,671 (`ws_collab_handler`, `ws_tags_handler`)` | **holds** | Exact match on both registered WebSocket paths. |
  | `WEB-03` | `pkgs/id/book/reference/web-ui.md:163,168` | `create_program_router` registers 14 paths (3 base routes + 10 world bridge HTTP routes + 1 world WebSocket) | `pkgs/id/crates/id-web/src/routes.rs:550,571-573; `world_ws.rs:92,107-134`` | **holds** | Exact match: 3 base routes (`/`, `/sw.js`, `/assets/{*path}`) + 10 `world_http_routes()` + 1 world socket = 14 paths. |
| `WEB-04` | `pkgs/id/book/reference/websockets.md:9-12` | Four WebSocket endpoints exist: `/ws/collab/{doc_id}`, `/ws/tags`, `/ws/world`, and `/ws/stream` | `pkgs/id/crates/id-web/src/routes.rs:669,671; `world_ws.rs:92`; `default_home/stream_ui.rs:2234`` | **holds** | Exact match across all four WebSocket routes. |
  | `WEB-05` | `pkgs/id/book/reference/websockets.md:51,53` | Collab keepalive uses `PONG_TIMEOUT = 30 min` and `DOCUMENT_CLEANUP = 1 h` | `pkgs/id/crates/id-web/src/collab.rs:218-228 (`PING_INTERVAL`, `PONG_TIMEOUT`, `DOCUMENT_CLEANUP`)` | **holds** | Exact match: `Duration::from_mins(30)` and `Duration::from_hours(1)`. |
  | `WEB-06` | `pkgs/id/book/reference/websockets.md:116-117` | World WebSocket frames are bounded by `MAX_FRAME_BYTES` and `SessionConfig::default` sets a 10 s join timeout | `pkgs/id/crates/id-worlds/src/world_session/types.rs:53-61,112-144 (`SessionConfig`)` | **holds** | Exact match: `join_timeout: Duration::from_secs(10)`. |
  | `WEB-07` | `pkgs/id/book/reference/websockets.md:233` | Shell contract reaches revision 25 (`test_world_lock` / `world_lock_test`, #21488) | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`)` | **holds** | Exact match: `websockets.md` is synced to revision 25 (unlike `architecture.md:61` and `add-a-provider.md:41`). |

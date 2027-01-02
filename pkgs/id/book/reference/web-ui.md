# The web UI: pages and HTTP API

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/routes.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/security.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/assets.rs, https://github.com/developing-today/code/blob/main/pkgs/id/web/package.json

The web UI is served by `id serve --web`. It lives in the `id-web` crate (`crates/id-web`) with a Bun + TypeScript frontend in `pkgs/id/web`. Across the core Explorer, world bridge, gallery, registry, and runs surfaces, the main router registers **85 distinct paths (95 method bindings)** — or **76 paths (86 bindings)** without the runs surface — before merging the Default `id` Layout View sub-router (`default_home_routes()`, 206 additional route registrations: 43 under `crates/id-web/src/default_home/` plus 163 under `crates/id-web/src/default_home_routes/`). A second, program-only router (`create_program_router`) has **21 paths (25 method bindings)**. Both are constructed in `crates/id-web/src/lib.rs` and `routes.rs`:

| Constructor             | Surface                                                                                                                                                                               |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `create_router`         | The main Explorer router below.                                                                                                                                                       |
| `create_router_for_app` | The Explorer router parameterised for one app.                                                                                                                                        |
| `create_program_router` | The program-only router: one listener pinned to one world.                                                                                                                            |
| Publication mounts      | A dynamic mount that rewrites a mounted path prefix into the program router inside the listener's security layer. Publications are covered in [serve and publications](cli-serve.md). |

Serving defaults, from the CLI: `--web` is off by default, `--port` defaults to `3000`, `--bind` defaults to `127.0.0.1`. The repeatable `--web-listen <IP:PORT>` flag replaces the `web_bindings` list from the embedded `defaults.json`; see [Configuration and environment](configuration.md). Multiple listeners can each be an Explorer listener, a program listener (`program:<world>`), or a document target.

## Authentication and the security layer

Every router is wrapped by `security::protect` in `crates/id-web/src/security.rs`. Four controls apply to every route, in this order:

1. **Bind.** Loopback by default: the CLI `--bind` default is `127.0.0.1`.
2. **Host allow-list.** On loopback binds, the request `Host` must be `localhost`, `127.0.0.1` or `::1`, plus any operator-configured extras. Other hosts are refused.
3. **Origin check.** Any request carrying an `Origin` header must be same-origin: scheme, host and port must match, with no default-port expansion. The scheme counts as `https` only when the operator declared a TLS-terminating proxy via `--web-cookie-secure`.
4. **Token gate.** When a token is configured (`--web-token`, or the environment variable `ID_WEB_TOKEN`), it is accepted in three forms: the cookie `id_token`, an `Authorization: Bearer` header, or a `?token=` query parameter. The query form sets the cookie and then redirects to the clean path with the parameter removed. When no token is configured, this gate is open; `id serve` prints a warning at startup when a web listener is bound without `--web-token`.

`WEB.md` now documents this security layer (`security.rs`: Host allow-list, Origin check, and token gate), resolving former disagreement WEB-15.

Body limits: a router-wide default body limit applies. `/api/talk/discussions` caps request bodies at 16 KiB (`DefaultBodyLimit::max(16 * 1024)`), `/api/upload` overrides the default with a route-scoped limit sized so that a file of exactly the maximum image size plus its multipart envelope fits, and `POST /api/blobs/upload` disables the router body limit (`DefaultBodyLimit::disable()`) so raw or `multipart/form-data` payloads stream into the store in bounded memory.

## Pages

Full HTML pages in the main router:

| Method    | Path                                      | Purpose                                                                                                                                                                                                                                                                                                                                                            |
| --------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| GET       | `/`                                       | Index / home: world list, globally-tagged documents, and a global-chat iframe.                                                                                                                                                                                                                                                                                     |
| GET       | `/.well-known/id-transport-advertisement` | The transport advertisement document.                                                                                                                                                                                                                                                                                                                              |
| GET       | `/files`                                  | File browser page.                                                                                                                                                                                                                                                                                                                                                 |
| GET       | `/world`                                  | World page: the adapter surface for the hosted world. The path is the default; `AppState.web_route` parameterises it per app.                                                                                                                                                                                                                                      |
| GET       | `/settings`                               | Settings page.                                                                                                                                                                                                                                                                                                                                                     |
| GET       | `/peers`                                  | Discovered peers page.                                                                                                                                                                                                                                                                                                                                             |
| GET       | `/blocks`                                 | Operator block-list page.                                                                                                                                                                                                                                                                                                                                          |
| GET, POST | `/talk/threads`                           | A group's thread resolutions and change proposals, and a form that sends a step (#7849). With `?object=<hex>` (the object as 64 hex characters), opens the talk page of the conversation canonically bound to that object instead: two claimants are listed with neither opened, and an unbound or withdrawn binding shows the group form with the reason (#7849). |
| POST      | `/talk/threads/accept`                    | The threads page's accept form: revises the proposal's note with the typed content, citing the proposal (#7849).                                                                                                                                                                                                                                                   |
| GET       | `/groups`                                 | Groups page.                                                                                                                                                                                                                                                                                                                                                       |
| GET       | `/edit/{*name}`                           | Editor/viewer for a file **by name** (wildcard).                                                                                                                                                                                                                                                                                                                   |
| GET       | `/hash/{hash}`                            | Redirect from a content hash to its named file.                                                                                                                                                                                                                                                                                                                    |
| GET       | `/view/{*name}`                           | Read-only view of a file by name.                                                                                                                                                                                                                                                                                                                                  |
| GET, HEAD | `/blob/{hash}`                            | Streaming blob bytes with safe `Content-Type`, `ETag`, `If-None-Match` (`304`), `If-Range`, and single/multi-part RFC 9110 `Range: bytes=...` (`206 Partial Content`, `multipart/byteranges`, `416 Range Not Satisfiable`; `HEAD` omits the body).                                                                                                                 |

### Route spellings

The editor and view routes take a **name**, not a hash, and the name is a wildcard segment:

- Edit: `/edit/{*name}`
- View: `/view/{*name}`
- Hash entry point: `/hash/{hash}`

`WEB.md` now matches these `routes.rs` spellings (resolving former disagreement WEB-1, when `WEB.md` listed `GET /edit/{hash}` and `GET /file/{name}`).

## HTTP API and partials

| Method            | Path                       | Purpose                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ----------------- | -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET               | `/api/files`               | File list, as an HTML partial for SPA navigation.                                                                                                                                                                                                                                                                                                                                                                                                     |
| GET               | `/api/home/feed`           | Home feed partial.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| GET               | `/api/peers`               | Peers partial.                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| GET, POST         | `/api/blocks`              | List blocks / create a block.                                                                                                                                                                                                                                                                                                                                                                                                                         |
| POST              | `/api/blocks/remove`       | Remove a block.                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| GET, POST         | `/api/talk/threads`        | A group's thread lines as `id talk threads` prints them; POST `{group, line}` signs the step the line names. 403 when this node is not a member (#7849).                                                                                                                                                                                                                                                                                              |
| POST              | `/api/talk/threads/accept` | Accept a proposal: `{group, proposal, media_type?, content}` revises its note on the proposal's base, citing it, as `id talk accept` does. 403 for a non-member, 404 for a proposal this node cannot see (#7849).                                                                                                                                                                                                                                     |
| GET               | `/api/talk/object`         | An object's talk-conversation lookup as JSON: `?object=<hex>` (the object as 64 hex characters) answers the same lookup as the `/talk/threads?object=` page form. 404 for an object this node cannot see, so the answer never confirms the object exists (#7849).                                                                                                                                                                                     |
| GET, POST         | `/api/talk/discussions`    | Same-origin JSON API for signed group discussions (`routes/discussions.rs`, full protected node router only — never on the single-world bridge — with a route-scoped 16 KiB body limit `DefaultBodyLimit::max(16 * 1024)`): GET lists paged discussions; POST either executes a read-only graph query (`"action": "graph"`) or signs and creates a new discussion post (`group`, `target`, `text`, optional `category`, `replyTo`, `quote`, `image`). |
| POST              | `/api/save`                | Save editor content to the blob store.                                                                                                                                                                                                                                                                                                                                                                                                                |
| POST              | `/api/new`                 | Create a new named file.                                                                                                                                                                                                                                                                                                                                                                                                                              |
| POST              | `/api/rename`              | Rename, with optional archive of the original or replaced file.                                                                                                                                                                                                                                                                                                                                                                                       |
| POST              | `/api/copy`                | Copy a name to a new name.                                                                                                                                                                                                                                                                                                                                                                                                                            |
| POST              | `/api/files/send`          | Server-side send of file references to another server.                                                                                                                                                                                                                                                                                                                                                                                                |
| POST              | `/api/download`            | Download file content.                                                                                                                                                                                                                                                                                                                                                                                                                                |
| POST              | `/api/delete`              | Soft-delete a file.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| POST              | `/api/restore`             | Restore a soft-deleted file. Returns `404` when the file is missing and `409` when it is not deleted.                                                                                                                                                                                                                                                                                                                                                 |
| POST              | `/api/hard-delete`         | Permanently delete a file.                                                                                                                                                                                                                                                                                                                                                                                                                            |
| POST              | `/api/upload`              | Image upload, multipart, with the route-scoped body limit.                                                                                                                                                                                                                                                                                                                                                                                            |
| POST              | `/api/blobs/upload`        | Generic streaming blob upload (raw or `multipart/form-data`, `DefaultBodyLimit::disable()`, O(1)-RAM ingest).                                                                                                                                                                                                                                                                                                                                         |
| GET               | `/api/images`              | Image listing, paged, with a cursor clamped to the result set.                                                                                                                                                                                                                                                                                                                                                                                        |
| GET, POST, DELETE | `/api/tags`                | Get, set or delete tags. DELETE modes: exact match, `all: true`, and `all_values: true`. Binary values travel as `value_b64`. GET entries carry `timestamp` and `author`. The tag wire protocol is in [WebSocket protocols](websockets.md).                                                                                                                                                                                                           |
| GET               | `/api/tags/search`         | Structured tag search: `q` and `ns` parameters; `key:`, `:value`, `key:value`, quoted and bare terms, ANDed.                                                                                                                                                                                                                                                                                                                                          |
| POST              | `/api/identity/register`   | Register a web client identity. Bounded by `ID_WEB_MAX_IDENTITIES`; see [Configuration and environment](configuration.md).                                                                                                                                                                                                                                                                                                                            |
| GET               | `/api/identity/me`         | The current identity.                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| POST              | `/api/identity/name`       | Update the identity display name.                                                                                                                                                                                                                                                                                                                                                                                                                     |
| POST              | `/api/seitan/invite`       | Seitan admission: create an invite.                                                                                                                                                                                                                                                                                                                                                                                                                   |
| POST              | `/api/seitan/admit`        | Seitan admission: admit with an invite.                                                                                                                                                                                                                                                                                                                                                                                                               |
| GET               | `/sw.js`                   | The offline-shell service worker (#13918), served at root scope.                                                                                                                                                                                                                                                                                                                                                                                      |
| GET               | `/assets/{*path}`          | Embedded static assets; see "Assets" below.                                                                                                                                                                                                                                                                                                                                                                                                           |

The delete pair is a web-layer construction: `/api/delete` and `/api/restore` implement soft delete on top of the FileOps hard delete described in [Data stores and schemas](data-stores.md).

## Offline drafts in the editor

A failed save no longer loses the edited document. The frontend's draft store (`pkgs/id/web/src/draft-store.ts`, #14774 slice 4, wired as the production store by #16808) keeps one draft per document name in the browser's IndexedDB — database `id-web`, namespace `drafts` — through the request-batch adapter in `pkgs/id/browser` (port contract v2, #10213/#9082), which was prototype-only until this wiring landed. A draft is a JSON record: the document name, the hash of the server version it was written against, the ProseMirror document, and the last local write time. Every write is a single batch commit under a fresh operation ID, so a retried write dedupes by ID rather than duplicating.

The store layer owns sync: at editor open, a draft may be pushed through the normal `/api/save` path only when the server version it was written against is still the current version; otherwise the draft conflicts — it is kept and logged, never silently overwritten over a newer server document. A push that meets the save path's rate limit (429) is retried (#14774). Drafts are fire-and-forget by contract: a draft failure (the adapter can be unavailable, for example in private mode or when the open is blocked) never fails or blocks a real save. The service worker stays a cache and never sees a draft (#13918 §7).

## World bridge HTTP routes

The world HTTP routes below (`world_http_routes()`, 17 distinct HTTP paths and 21 method bindings across `world_ws.rs`, `explore.rs`, and `world_locks.rs`) are registered in the main router. The WebSocket socket path comes from `[interfaces.web]` in the app's `app.toml` and defaults to `/ws/world`; the socket itself is merged only when the app declares one — an app that declares no live channel still serves all 17 HTTP paths. See [Configuration and environment](configuration.md).

| Method      | Path                                             | Purpose                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ----------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| POST        | `/api/world/grant-page`                          | Map a caller-supplied client-side `baseline_store` JSON payload to the fixed-text grant-page listing model (`{"worlds": [...]}`), returning `Cache-Control: no-store` without storing or mutating server state.                                                                                                                                                                                                                                                                                   |
| POST        | `/api/world/invite`                              | Mint a world guest invite. Fields: `display_name`, optional `world`, `expires_in_secs`, `uses`.                                                                                                                                                                                                                                                                                                                                                                                                   |
| GET         | `/api/world/current-release`                     | Read the active module hash and its release provenance before joining. Requires a bearer join capability, not the admin secret.                                                                                                                                                                                                                                                                                                                                                                   |
| GET         | `/api/world/current-release/module`              | Fetch the active Wasm for the required `module_hash` query value. Requires the same join capability; a changed hash returns `409`.                                                                                                                                                                                                                                                                                                                                                                |
| GET         | `/api/world/host-view`                           | Host view: snapshot, surface, and paged records. Paging uses an `after` cursor; the records revision is an FNV-1a 53-bit value.                                                                                                                                                                                                                                                                                                                                                                   |
| GET         | `/api/world/metrics`                             | World host metrics.                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| GET, POST   | `/api/world/directory`                           | Directory read / signed directory write action.                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| GET         | `/api/world/{world}/locks`                       | List the world's admission locks (#21488).                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| PUT, DELETE | `/api/world/{world}/locks/{verb}`                | Set (body: the lock expression as JSON) or clear the world's lock for one verb.                                                                                                                                                                                                                                                                                                                                                                                                                   |
| GET         | `/api/world/{world}/locks/{verb}/test/{subject}` | Dry-run the verb's lock against an account; optional `scopes=a,b` query. Changes nothing.                                                                                                                                                                                                                                                                                                                                                                                                         |
| PUT, DELETE | `/api/world/{world}/tags/{subject}/{tag}`        | Put a tag on an account, or take it off.                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| GET         | `/explore`                                       | Script-free HTML directory explorer: forms only, strict CSP `default-src 'none'`.                                                                                                                                                                                                                                                                                                                                                                                                                 |
| POST        | `/explore/login`                                 | Explorer login: an admin token is exchanged for the `id_explore` session cookie, scoped to path `/explore`.                                                                                                                                                                                                                                                                                                                                                                                       |
| POST        | `/explore/act`                                   | Explorer directory action.                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| GET         | `/invite`                                        | Invite landing page.                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| POST        | `/id/session/{id}`                               | HTTPS fallback carrier (#5811 §3.2, #8215, #18618): batched client-to-server session frames, the same frames as the WebSocket bridge. The body is length-prefixed frames, or JSON (one frame object, an array, or `{"frames": [...]}`) with an `application/json` content type. The session is held on the server under `{id}` — the first POST spawns it, later POSTs feed it — and the response is `{"frames": [...], "session": id, "ended": bool}` with the server frames the batch produced. |
| GET         | `/id/session/{id}/stream`                        | HTTPS fallback carrier (#18618): the held session's server-to-client frames as SSE, each event's `id` the frame's sequence in the session. A reconnect sends `Last-Event-ID` and resumes after that sequence; a keepalive comment goes out about every 15 seconds. Unknown or retired session IDs answer `404`.                                                                                                                                                                                   |
| DELETE      | `/id/session/{id}`                               | HTTPS fallback carrier (#18618): the leave — ends the held session the way closing a WebSocket does. Unknown session IDs answer `404`. A held session also ends on the session idle timeout or when the world ends it; a POST to an ended ID starts a fresh session under the same ID.                                                                                                                                                                                                            |
| WS          | `/ws/world` (default socket)                     | World session bridge; the frame protocol is in [WebSocket protocols](websockets.md).                                                                                                                                                                                                                                                                                                                                                                                                              |

The three admin routes — `POST /api/world/invite`, `GET /api/world/host-view`, and `GET /api/world/metrics` — take the world admin secret, and all three accept it the same way (#18622): in the `x-world-admin-token` header, or as `Authorization: Bearer <secret>`. The dedicated header is the original spelling and is kept as an alias; either form alone is sufficient on every admin route. The `/api/world/*` and `/id/session/*` routes also have a machine-readable description: the OpenAPI document at `contract/world-openapi.v1.json`, beside the shell contract, guarded by a drift test in `world_ws.rs` that fails when a route changes without the document changing.

The current-release requests are read-only and do not admit a participant. They return `Cache-Control: no-store` on success and accept an optional `world` query parameter. The browser verifies the signed release proof and the downloaded module bytes before joining; the join still checks the expected module hash at admission.

The lock and tag routes (#21488) are the web equivalents of `id world lock` and `id world tag`, and answer with the same server frames as the session carrier. Each takes the world admin secret, in either spelling, or a signed request in the `x-id-key`, `x-id-at`, `x-id-nonce` and `x-id-signature` headers. A signed request is signed over the admission frame's own method and target (`/world/<w>/locks/<verb>`, `/world/<w>/tags/<subject>/<tag>` and so on, as in [World commands: administering and verifying](cli-worlds-admin.md)), not the route path, so one signature works on either carrier, and the actor judges the key's world powers (`EDIT_LOCKS`, `SEE_LOCKS`, `TAG`, or `MUTE` for the `muted` tag). The routes never create a world: an unknown world answers `404`.

## Program gallery routes

These 8 paths are merged into the main router always. Every one of them answers `404` unless a gallery was wired in with `--gallery-dir` or `ID_GALLERY_DIR`. The operator commands behind them are in [Gallery, match-audit and walk](cli-gallery-walk.md).

| Method | Path                                         | Purpose                                                                                                                                                                                                                                                                                                                            |
| ------ | -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/api/gallery/records`                       | Signed bundle records list. Filters: `?author=` and `?name=`.                                                                                                                                                                                                                                                                      |
| GET    | `/api/gallery/bundles/{content_hash}`        | Bundle bytes as `attachment` with `nosniff`, immutable cache, and a safe ASCII filename derived from the content hash. Answers `410 Gone` with `Cache-Control: no-store` and `TombstonedAnswer { tombstone }` when a verified signed tombstone covers that author's bundle, or `410 Gone` with a transparency entry when unlisted. |
| GET    | `/api/gallery/search`                        | Search with `?q=`, `?category=`, `?limit=`. Result order: exact-name, then category, then most-recent-version.                                                                                                                                                                                                                     |
| GET    | `/api/gallery/authors/{author}`              | Author page by key.                                                                                                                                                                                                                                                                                                                |
| GET    | `/api/gallery/collections`                   | Operator-signed featured collections. Each entry annotates `tombstoned_hashes` without altering signed collection bytes.                                                                                                                                                                                                           |
| GET    | `/api/gallery/collections/{operator}/{name}` | One collection.                                                                                                                                                                                                                                                                                                                    |
| GET    | `/api/gallery/transparency`                  | Removals, refusals and reinstatements, plus the admission posture. Paging: `?after=` and `?limit=`.                                                                                                                                                                                                                                |
| GET    | `/api/gallery/tombstones`                    | Verified signed program tombstones. Paging: `?offset=` and `?limit=` (default and max `MAX_TOMBSTONES_PAGE = 128`), served with `Cache-Control: no-store`.                                                                                                                                                                         |

## Public registry and Default `id` Layout View sub-routers

Two additional sub-routers are merged into `create_router_inner` (`routes.rs`):

1. **Public registry read surface (`registry::registry_routes()`, #18467):** 4 routes merged unconditionally, answering `404` unless registry lists are wired in:
   - `GET /api/registry/worlds`
   - `GET /api/registry/worlds/{world}`
   - `GET /api/registry/lists`
   - `GET /api/registry/counters`
2. **Default `id` Layout View and unified multi-platform APIs (`default_home::default_home_routes()`):** 206 route registrations in total — 43 under `crates/id-web/src/default_home/` (`stream_ui`, `graph`, `surface`, `compute`, `protocols`) plus 163 under `crates/id-web/src/default_home_routes/` (`apps_*`, `caps_preflight`, `hosting_console`, `hosting_pool`, `layout_caps`, `persistence_backup`, `viewers_*`) — covering `GET /default-home`, the global stream, persistent host `SessionPool`, compatibility gateways (`/native`, `/embed`, `/compat/{gopher,gemini}`), capability preflight, backup/restore, and multi-app viewer/protocol helper endpoints.

### Default home and activity stream routes

The `stream_ui` sub-router (`crates/id-web/src/default_home/stream_ui.rs`) exposes 9 route paths (11 method bindings) for the Default `id` Layout View, quote-of-the-day, global activity stream, home sidebar, and recommendation graph:

| Method | Path                         | Purpose                                                                                                   |
| ------ | ---------------------------- | --------------------------------------------------------------------------------------------------------- |
| GET    | `/default-home`              | Render the Default `id` Layout View shell (same handler as non-partial `GET /`).                          |
| GET    | `/api/qotd`                  | Fetch the current quote-of-the-day payload.                                                               |
| POST   | `/api/qotd`                  | Update or submit a quote-of-the-day entry.                                                                |
| GET    | `/api/stream`                | List global activity stream entries.                                                                      |
| POST   | `/api/stream`                | Append a post to the global activity stream (`v2` JSON endpoint).                                         |
| POST   | `/api/stream/post`           | Submit a global activity stream post (used by the HTML compose form).                                     |
| POST   | `/api/stream/reply`          | Post a reply attached to an existing global activity stream entry.                                        |
| GET    | `/ws/stream`                 | Upgrade to the live global activity stream WebSocket (specified in [WebSocket protocols](websockets.md)). |
| GET    | `/api/home/sidebar`          | Fetch sidebar state and summary panels for the Default `id` Layout View.                                  |
| GET    | `/api/recommendations`       | Fetch ranked recommendation items for the home view.                                                      |
| POST   | `/api/recommendations/edges` | Record or update recommendation graph edges.                                                              |

### Hosting console and LAN/pool/custody routes

The `hosting_console` (`crates/id-web/src/default_home_routes/hosting_console.rs`) and `hosting_pool` (`crates/id-web/src/default_home_routes/hosting_pool/mod.rs`) sub-routers expose 12 route paths (12 method bindings) for the semantic HTML5 control panel and ACID-persisted LAN hosting, instance pool scaling, custody sync, and multi-node session APIs:

| Method | Path                               | Purpose                                                                                           |
| ------ | ---------------------------------- | ------------------------------------------------------------------------------------------------- |
| GET    | `/hosting-console`                 | Semantic HTML5 control panel for LAN hosting, pool scaling, custody sync, and persistence/backup. |
| GET    | `/api/hosting/lan/games`           | List registered LAN games and their live player/session counts.                                   |
| POST   | `/api/hosting/lan/host`            | Register or update a hosted LAN game descriptor.                                                  |
| POST   | `/api/hosting/lan/telemetry`       | Ingest LAN game host telemetry updates.                                                           |
| GET    | `/api/hosting/pool/instances`      | List managed instance-pool entries and status.                                                    |
| POST   | `/api/hosting/pool/route`          | Route a player or session request to a pool instance.                                             |
| POST   | `/api/hosting/pool/scale`          | Apply a manual or policy-driven instance pool scaling adjustment.                                 |
| POST   | `/api/hosting/pool/load`           | Report instance load and active-player metrics to the pool orchestrator.                          |
| GET    | `/api/hosting/sync/custody`        | Inspect local-first ↔ central hosted graph custody sync state.                                    |
| POST   | `/api/hosting/sync/trigger`        | Trigger or acknowledge a hosted graph custody sync transition.                                    |
| POST   | `/api/hosting/multi-node/attest`   | Submit a cross-host Ed25519 host attestation for multi-node trust.                                |
| GET    | `/api/hosting/multi-node/sessions` | List active cross-host multi-node sessions.                                                       |

### Instance persistence and `IDBUNDLE/2` backup routes

The `persistence_backup` sub-router (`crates/id-web/src/default_home_routes/persistence_backup/`) exposes 16 route paths (17 method bindings) backed by ACID-persisted `NS_PERSISTENCE_BACKUP` state in `DefaultHomeStore` (in-memory only under `--ephemeral`):

| Method | Path                                  | Purpose                                                                                                                                                                                                                                                                  |
| ------ | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| GET    | `/api/instances`                      | List registered game and utility instances; optional `?summary=1` adds autosave/replay counts and `latest_checkpoint_seq`.                                                                                                                                               |
| POST   | `/api/instances`                      | Register an instance (`instance_id`, `app_id`, optional `world_id`, `policy`, `pin_reason`, `keep_latest_checkpoints`, `write_lease_epoch`).                                                                                                                             |
| GET    | `/api/instances/{id}`                 | Fetch one instance's metadata and active persistence policy.                                                                                                                                                                                                             |
| POST   | `/api/instances/{id}/policy`          | Transition an instance's persistence policy (`policy`, mandatory `reason`, optional `allow_demotion`, `keep_latest_checkpoints`).                                                                                                                                        |
| POST   | `/api/instances/{id}/autosave`        | Store an epoch-fenced auto-save checkpoint (`tick`, `write_lease_epoch`, `state`, optional `seq`, `schema_version`, `milestone`; body limit `MAX_AUTOSAVE_PAYLOAD_BYTES + 256 KiB`).                                                                                     |
| GET    | `/api/instances/{id}/autosave/latest` | Fetch the latest verified auto-save checkpoint.                                                                                                                                                                                                                          |
| GET    | `/api/instances/{id}/autosaves`       | List retained auto-save checkpoints for the instance.                                                                                                                                                                                                                    |
| POST   | `/api/instances/{id}/replay/frame`    | Append a deterministic replay frame (`tick`, `actor`, `action`, optional `seq`, `post_state_blake3`, `keyframe_state`, `initial_state`, `initial_state_blake3`, `seal_segment`, `initial_seed`, `keyframe_interval`; body limit `MAX_AUTOSAVE_PAYLOAD_BYTES + 256 KiB`). |
| GET    | `/api/instances/{id}/replay`          | Fetch the instance's replay tape metadata and frames.                                                                                                                                                                                                                    |
| GET    | `/api/instances/{id}/replay/verify`   | Verify the full replay tape (header, frames, keyframes, and segment roots).                                                                                                                                                                                              |
| GET    | `/api/instances/{id}/replay/seek`     | Plan a deterministic seek using `?seq=N` or `?tick=T`.                                                                                                                                                                                                                   |
| POST   | `/api/backup/create`                  | Create an online `IDBUNDLE/2` backup archive (optional JSON body `backup_id`) and store it in the backup catalog.                                                                                                                                                        |
| GET    | `/api/backup/list`                    | List verified backups held in the online backup catalog.                                                                                                                                                                                                                 |
| GET    | `/api/backup/{backup_id}/download`    | Download raw verified archive bytes with `Content-Type: application/vnd.id.bundle.v2` (`IDBUNDLE_V2_MEDIA_TYPE`).                                                                                                                                                        |
| DELETE | `/api/backup/{backup_id}`             | Remove a backup archive from the online backup catalog.                                                                                                                                                                                                                  |
| POST   | `/api/backup/verify`                  | Verify a raw `IDBUNDLE/2` archive upload (`MAX_BACKUP_HTTP_BYTES = 16 MiB`); optional `?store=1` persists the verified archive in the catalog.                                                                                                                           |
| POST   | `/api/backup/restore`                 | Verify and restore a raw `IDBUNDLE/2` archive upload (`MAX_BACKUP_HTTP_BYTES = 16 MiB`); optional `?no_auto_pin=1` converts imported `PinnedPermanent` instances to `AutoSaved`.                                                                                         |

Limits enforced by `persistence_backup`: `MAX_AUTOSAVE_PAYLOAD_BYTES` (16 MiB), `MAX_BACKUP_HTTP_BYTES` (16 MiB), `MAX_STORED_BACKUPS` (32 archives), and `MAX_TOTAL_BACKUP_CATALOG_BYTES` (64 MiB total catalog footprint; returns `507 Insufficient Storage` when exceeded).

## Runs, sessions and app presentation

This surface is merged into the main router whenever the running executable can be found (`runs::RunsConfig::current_exe`), which is the case for a served binary. `POST /v1/runs` runs one subcommand of this binary with argv parity, for loopback clients by default (#10392 §6.1, #14224); the session and presentation routes are merged into the same sub-router (`runs.rs`, `sessions.rs`, `presentation.rs`). As a **library/config surface** (`crates/id-web/src/runs.rs`, `remote_access.rs`), `RunsConfig` also accepts optional fail-closed credentialed remote access via `remote_access: Option<Arc<RemoteAccessPolicy>>` (helper `with_remote_access`) and `remote_replay: Arc<ReplayCache>` using the dedicated `x-id-remote-proof` header (`id/remote-access/v1`, distinct from `Authorization: Bearer`); CLI flag wiring remains deferred on #21543. Because `v1` proofs are coarse-scope bearer credentials (not per-request HTTP-bound), non-loopback deployments must terminate TLS/mTLS in front of `id serve`.

| Method | Path                            | Purpose                                                             |
| ------ | ------------------------------- | ------------------------------------------------------------------- |
| POST   | `/v1/runs`                      | Run one subcommand of this binary with argv parity (loopback only). |
| GET    | `/v1/apps/{app}/manifest`       | The app's manifest (§4.5).                                          |
| POST   | `/v1/sessions`                  | Create a session.                                                   |
| POST   | `/v1/sessions/{id}/input`       | Send input to a session.                                            |
| GET    | `/v1/sessions/{id}/events`      | A session's events.                                                 |
| GET    | `/v1/sessions/{id}/socket`      | A session's socket.                                                 |
| GET    | `/v1/apps/{app}/assets/{*path}` | App presentation assets.                                            |
| GET    | `/v1/apps/{app}/bundle`         | The app's presentation bundle.                                      |
| GET    | `/v1/apps/{app}/bundle.html`    | The app's presentation bundle as HTML.                              |

## WebSocket routes

| Path                  | Protocol                                                                                      |
| --------------------- | --------------------------------------------------------------------------------------------- |
| `/ws/collab/{doc_id}` | Collaborative editing, binary MessagePack.                                                    |
| `/ws/tags`            | Tag-change broadcast, JSON text, server to client only.                                       |
| `/ws/world`           | World bridge session frames (default socket path; overridable via `[interfaces.web].socket`). |
| `/ws/stream`          | Global activity stream live broadcast and post submission, JSON text.                         |

All four `/ws/*` protocols are specified in full in [WebSocket protocols](websockets.md). Per-session app sockets are additionally served at `GET /v1/sessions/{id}/socket` (see the Runs, sessions and app presentation table above).

## The program-only router

`create_program_router` serves one listener pinned to one world. It has 21 paths (25 method bindings):

- `GET /` — the program page.
- `GET /sw.js` — the offline-shell service worker, root scope.
- `GET /assets/{*path}` — embedded static assets.
- The full world bridge surface above (17 HTTP paths plus the world socket), bound at that world's socket.

A publication mount serves exactly this router under a mounted prefix.

## Content modes and themes

A file's content mode is decided from its extension, and for text modes from its content:

| Mode                              | Selected for                                                                                  | Wire name  |
| --------------------------------- | --------------------------------------------------------------------------------------------- | ---------- |
| `Media(Image\|Video\|Audio\|Pdf)` | Media and PDF extensions                                                                      | `media`    |
| `Rich`                            | `.pm.json` ProseMirror JSON                                                                   | `rich`     |
| `Markdown`                        | `.md`, `.markdown`                                                                            | `markdown` |
| `Plain`                           | `.txt`                                                                                        | `plain`    |
| `Raw`                             | A long list of code and config extensions; also the default for unknown or missing extensions | `raw`      |
| `Binary`                          | Only when a text-mode file is not valid UTF-8                                                 | `binary`   |

Editable modes: Rich, Markdown, Plain, Raw. Toolbar modes: Rich, Markdown, Plain. `get_content_type` maps extensions to MIME types and defaults to `application/octet-stream`.

The Explorer web shell offers three DaisyUI themes, all with a black
(`#000000`) background: `sneak` (default, blue `#00aaff`), `arch` (green
`#00ff00`), and `mech` (orange `#ff6600`). This list describes the Explorer
shell, not the public Launchpad or themes offered by individual apps.

Alt+T cycles the theme this tab is actually displaying, even if another tab
has already changed the saved preference. The shell applies the choice via
`data-theme`, reflects it in the theme buttons, and emits a `theme:change`
event. When browser storage is available, `localStorage` key `id-theme`
saves the preference for a fresh load. If the browser or embedded WebView
blocks storage, the switch still works in the current tab; a fresh load
falls back to `sneak`.

## Assets: how they are built and served

Build, from `web/package.json`:

```text
bun build src/main.ts --outdir=dist --minify --sourcemap=external --entry-naming=[name].[hash].js
```

CSS is built with the Tailwind v4 CLI from `src/input.css` to `dist/styles.css`. A manifest script then renames the stylesheet to its hashed name and writes the manifest the templates consume (`AssetUrls`).

Serving: `web/dist` is embedded into the binary at compile time with `rust-embed` (`#[folder = "../../web/dist"]`, struct `Assets`) and served at `/assets/{*path}`. The checkout's `web/dist` contains only a tracked `.gitkeep`; the assets are a build product, not source.

### Asset naming and cache contract

The cache contract is derived from the emitted file name:

| File                                   | Cache header                          |
| -------------------------------------- | ------------------------------------- |
| `main.<8 base36>.js` and its `.js.map` | `public, max-age=31536000, immutable` |
| `styles.<8 lower-hex>.css`             | `public, max-age=31536000, immutable` |
| Everything else                        | `no-cache`                            |

`WEB.md` now matches these hashed `assets.rs` names (resolving former disagreement WEB-4, when `WEB.md` named `main.css` and `main.js`).

## Worked example

Toy data: a node serving on the default port, with a web token set, and a file named `shopping-list.txt`.

Start the server (flags are specified in [serve and publications](cli-serve.md)):

```text
$ id serve --web --port 3000 --web-token TOKEN
```

First visit with the token in the query string; the server sets the `id_token` cookie and redirects to the clean path:

```text
GET /?token=TOKEN        → 302 → GET /
GET /                    → 200  (index page, cookie now set)
```

Read and edit the file by name:

```text
GET  /view/shopping-list.txt   → 200  (read-only view)
GET  /edit/shopping-list.txt   → 200  (editor)
POST /api/save                 → 200  (editor content written to the blob store)
GET  /hash/0123abcd…           → 302  (redirect to the named file for that hash)
GET  /blob/0123abcd…           → 200  (raw bytes, Content-Type set)
```

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for declared capability wants and ceilings exposed over the web UI world bridge.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary backing worlds surfaced by `id serve --web` (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.

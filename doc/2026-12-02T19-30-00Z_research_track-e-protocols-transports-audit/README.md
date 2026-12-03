# Track E — Protocols and Transports: REST, WebSocket, GraphQL Audit, Asymmetric Paths & Quantitative Latency Budgets

- **Programme:** ID Project Research Fan-Out ([`developing-today/code#18437`](https://github.com/developing-today/code/issues/18437), `PROMPT.md` §Phase 1 Track E)
- **Target Repo Record Path:** `doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md` (`Refs #18437`)
- **Date:** `2026-12-02`
- **Audited `main` Baseline SHA:** `0625e277cef41951ba1d3726fc46472178cf781f` (verified read-only via GitHub Contents/Git Trees API on `2026-12-02T19:36Z`; `pkgs/id/` = `3,685` tree entries, `Cargo.lock` = workspace lockfile, `idea-inventory.toml` = `457` entries `IDEA-0001..IDEA-0457`).
  - *Baseline note:* Subsequent integration hardening commits on `feat/id-integrity-and-fanout` split `viewers_media.rs` and replace stubbed handlers for `/native/{app}`, `/api/recommendations`, and default home routes; none alter the REST/WebSocket/GraphQL protocol gaps, carrier contracts, or latency budgets audited below.
- **Builds On (No Duplication):**
  - ID Book Research Chapters on `main`: `pkgs/id/book/research/federation.md`, `research-messaging.md`, `clients.md`, `research-clients.md`, `research-measurement.md`, `scale.md`, `surface-coverage.md`, `research-idea-inventory.md` (`IDEA-0013`, `IDEA-0022`, `IDEA-0033`, `IDEA-0211`, `IDEA-0214`, `IDEA-0217`, `IDEA-0218`, `IDEA-0248`, `IDEA-0284`, `IDEA-0454`).
  - Landed Design Records on `main`: `doc/2026-11-16_decision_id5808_postcard_wire_schema_v1.md` (`#5808`), `doc/2026-11-08T09-45-00Z_design_id5811_wss_https_adapter.md` (`#5811`), `doc/2026-11-05T13-38-00Z_design_id5791_transport_negotiation.md` (`#5791`), `doc/2026-11-22_design_id1062-http-fetch-provider.md` (`#1062`), `doc/2026-11-24T01-04-53Z_design_multi-transport-reach/`, `doc/2026-11-24T01-40-00Z_design_transport-adapter-contract-s1/`, `doc/2026-11-30T10-55-00Z_design_id-rest-session-presentation/`, `doc/2026-11-09T05-00-00Z_feature_mqtt_device_bridge_id_device_v1/`, `doc/2026-11-25T19-20-00Z_research_id13787_atproto-read/`, `doc/2026-10-30T19-40-00Z_investigation_irc_first_chat_on_id/`, and `config/transport-adapters/{schema,registry}.json`.
  - Live Open Issues Verified on `2026-12-02`: `#5674`, `#13926`, `#13929`, `#6280`, `#14918`, `#5685`, `#6281`, `#13088`, `#10215`, `#10236`, `#10267`, `#7612`, `#14862`, `#15056`.
- **Epistemic Discipline:** Every repository fact carries its exact file path and line number at `0625e277`; every external protocol claim cites a primary RFC, W3C/OASIS/IETF specification, or repository verified on `2026-12-02`. Every unmeasured projection, internet-wide latency estimate, or capacity hypothesis is explicitly tagged **`[Speculation]`**.

---

## Executive Summary

1. **Protocol Audit Verdict (`IDEA-0454`):**
   - **REST (Server: Partial / Fragmented; Client: Severely Constrained):** `id-web` serves rich Axum `0.8.9` REST/HTML routes across `/v1/runs`, `/v1/sessions/*`, `/api/*`, `/id/session/*`, `/native/*`, `/compat/*`, and `/.well-known/id-transport-advertisement`, **but exhibits 7 verified gaps**: (1) `/v1/runs` and `/v1/sessions/*` are strictly loopback-only (`403` on remote/proxied requests, `runs.rs:53-58`, `sessions.rs:507-512`); (2) the HTTPS world fallback carrier `GET /id/session/{id}/stream` ignores `_session_id` and returns `futures::stream::empty()` while `POST /id/session/{id}` drops session state after every call (`world_ws.rs:723-790`); (3) zero OpenAPI/machine-readable REST discovery (`utoipa`/`aide`/`openapiv3` = `0` in `Cargo.lock`); (4) four incompatible error JSON shapes and zero RFC 9457 `application/problem+json`; (5) inconsistent pagination and zero RFC 8288 `Link` headers; (6) zero `Idempotency-Key` support across `/api/*` mutations; and (7) static single-secret bearer/cookie auth (`security.rs:42-304`) rather than attenuated capability tokens. On the **client** side, world apps have ONLY `http.fetch` (`catalog.rs:218-232, 581-595`; `world/http_fetch.rs:1-157`), which is **strictly `GET`-only, headerless, bodyless, capped at `32 KiB` and `10 req/min`, and spawns a blocking OS thread per call (`std::thread::spawn` + `handle.join()`)**; `net.connect` is registered (`catalog.rs:885`) but listed in `STAGED_NO_EXECUTOR` (`actor.rs:3550`) and fails closed with `unknown_cap`.
   - **WebSocket (Server: Fixed-Protocol Only & Inconsistent Bounds; Client: Internal-Only):** `id-web` exposes 5 WebSocket endpoints (`/ws/world`, `/ws/collab/{doc_id}`, `/ws/tags`, `/v1/sessions/{id}/socket`, `/ws/stream`), **but exhibits 5 verified gaps**: (1) zero arbitrary `Sec-WebSocket-Protocol` routing — only `/ws/world` negotiates a single hardcoded `"id.v1"` (`world_ws.rs:692`); (2) `/v1/sessions/{id}/socket` (`sessions.rs:880`) and `/ws/stream` (`default_home/stream_ui.rs:1302`) omit `.max_message_size(...)`, contradicting `id-core/src/frames.rs:20-24` and leaving Axum's `64 MiB` default open; (3) `/ws/world` rejects non-UTF-8 binary payloads as `Inbound::Unsupported` (`world_ws.rs:708-714`); (4) `/ws/stream` has no auth, allows self-declared `author`, has no Ping/Pong, and silently drops `broadcast::error::RecvError::Lagged` (`stream_ui.rs:1305-1365`); and (5) **zero outbound WebSocket client capability exists for Roc apps, agents, or external bridges** (`tokio-tungstenite@0.30.0` is wired strictly to internal `id-sync/src/bridge.rs` and `src/serve_proxy_leg.rs`).
   - **GraphQL (Server: Absent; Client: Absent):** Empirically verified `0` GraphQL crates (`async-graphql`, `juniper`, `cynic`, `graphql-parser`) in `pkgs/id/Cargo.lock`, and `0` runtime/protocol code anywhere in `pkgs/id/` (code search hits only editor syntax highlighting `web/src/highlight.ts`, `content_mode.rs:183`, and docs). Because `http.fetch` is `GET`-only and headerless, Roc apps cannot even invoke external GraphQL endpoints (`POST` + `Content-Type: application/json`). We specify a minimal, feature-gated, capability-safe `id-graphql` surface over Track C with mandatory static AST depth/alias/breadth/cost anti-DoS budgets.
2. **Asymmetric & Wire-Invariant Multi-Transport Architecture:** Extending `multi_transport.rs`, `config/transport-adapters/registry.json` (`#13929`), and `#5808` Postcard Wire Schema v1, we map all **19 long-tail carrier families** (iroh QUIC, relays/serve-proxy, Tor onion v3, Noise netlayers, Veilid, ActivityPub, ATProto XRPC/Firehose/Jetstream, Email SMTP/IMAP, MQTT v5, HTTP/REST+SSE, WebSocket, MCP, IRC/IRCv3, Chat Bot Proxies [Zulip/Slack/Discord/Matrix], Gopher, Gemini, Telnet, SSH, Physical Media `IDBUNDLE/1`/QR) and define the **Canonical Transport-Independent Envelope (`ID-ENV/1`)** proving that capabilities, attenuated delegations, world actions, and Track B journal entries carry identical cryptographic meaning, receipt-time revocation, replay protection, and causal ordering regardless of wire — including asymmetric send/receive paths with anti-reflection reply-route validation.
3. **Quantitative Latency Honesty & Scale-Invariant Transport Guidance:** Using verified baseline measurements (`scale.md`: Territory render `128–148 µs`, `1,101` worlds = `28.56 MiB`, `#16266` [closed] `1,024`-session cap; remaining hub ceiling `#15056` / `#13088`) and verified wire-byte math, we quantify setup RTTs, steady-state latency, and bandwidth amplification across all transport classes. For `1,000` REST-only agents: a turn-based Chess game (`0.5–1 Hz` poll) consumes only `500–1,000 req/s` (`0.55–1.10 MB/s`), whereas a `20 Hz` real-time Asteroids/Space Invaders game (`20 Hz GET + 10 Hz POST`) explodes to `30,000 req/s` and `37.50 MB/s` (`300 Mbps`, **68.0% pure HTTP/1.1 header tax**; `120,000 req/s` / `150 MB/s` at `60 Hz`!) and imposes a `110 ms` sequential p50 reaction floor at `40 ms` WAN RTT (`60 Hz` becomes physically impossible without concurrent overlapping GETs!). Upgrading to SSE+POST cuts bandwidth `3.5×` and eliminates poll wait; binary WebSocket (`id.v1`/postcard) cuts bandwidth `9.6×` (`3.92 MB/s`); Iroh QUIC datagrams add zero-HOL-blocking stability under loss — all while preserving **zero-central-infra local-first P2P** (`id serve` + iroh ticket, `IDEA-0455`) alongside **hundreds-to-thousands concurrent heavy-use hubs**.

---

## 1. Evidence-Backed Audit of ID's Current Protocol Support on `main` (`IDEA-0454`)

All repository evidence below was verified directly against `developing-today/code` `main` at SHA `0625e277cef41951ba1d3726fc46472178cf781f` (`2026-12-02T19:36Z`).

### 1.1 Workspace Protocol Dependency Ground Truth (`pkgs/id/Cargo.toml` & `pkgs/id/Cargo.lock`)

Inspecting the complete workspace `pkgs/id/Cargo.lock` and member manifests (`pkgs/id/Cargo.toml`, `id-web`, `id-worlds`, `id-sync`, `id-caps`, `id-cli`, `id-platform-{html,gopher,gemini}`) establishes the exact protocol libraries compiled into ID today:

| Protocol / Capability Area | Crate(s) Present in `pkgs/id/Cargo.lock` | Crates Explicitly Absent (`0` matches in `Cargo.lock`) | Audited Scope of Use on `main` |
|---|---|---|---|
| **HTTP / REST Server** | `axum@0.8.9`, `axum-core@0.5.6`, `hyper@1.12.0`, `hyper-util@0.1.21`, `tower@0.5`, `tower-http@0.7` (`fs`, `cors`, `compression-gzip`) | `axum-extra`, `utoipa`, `aide`, `openapiv3` | `id-web` (`routes.rs`, `runs.rs`, `sessions.rs`, `world_ws.rs`, `default_home*`), `id-platform-html`, `id-cli` (`feature = "web"`). |
| **HTTP / REST Client** | `reqwest@0.13.5`, `hyper-rustls@0.27.10` | `eventsource-client`, `reqwest-eventsource` | `id-sync/src/bridge_http.rs` (hosted bridge only), `id-worlds/src/world/http_fetch.rs` (`GET`-only blocking `http.fetch`). |
| **WebSocket (Server & Client)** | `axum` (`features = ["ws"]`), `tokio-tungstenite@0.29.0` & `0.30.0`, `tungstenite@0.29.0` & `0.30.0` | — | Server: 5 fixed endpoints in `id-web`. Client (prod): ONLY `id-sync/src/bridge.rs` and `src/serve_proxy_leg.rs` (+ `id-web` dev-deps tests). |
| **GraphQL (Server & Client)** | **NONE** | `async-graphql`, `juniper`, `graphql-parser`, `cynic`, `graphql_client` | **ZERO** protocol/runtime support (code search `graphql` hits only syntax highlighter `web/src/highlight.ts`, `content_mode.rs:183`, and docs). |
| **P2P / QUIC / Sync Wire** | `iroh@1.5.0`, `iroh-blobs@0.103.1`, `iroh-gossip@0.101.0`, `iroh-docs@0.101.0`, `iroh-relay@1.5.0`, `iroh-tickets@1.0.0`, `postcard@1.2.0`, `p2panda-{core,auth,store,sync,encryption}@0.7.1` | `willow-*`, `snow`, `noise-protocol`, `arti-client`, `tor-rtcompat`, `veilid-core` | 11 iroh ALPNs registered in `id-cli/src/commands/serve.rs:1633-1685` (meta, blobs, gossip, docs, event-sync, world, replication, envelope, artifact push/pull, ssh-tunnel, registry). |
| **Long-Tail Carriers** | `russh@0.65.4` (optional `ssh` feature), `rustls@0.23.46`, `tokio-rustls@0.26.6`, `tokio-rustls-acme@0.10.0` | `rumqttc`, `rumqttd`, `rmcp`, `lettre`, `async-imap`, `irc`, `matrix-sdk`, `serenity` | Native crates exist for `id-platform-{html,gopher,gemini}`, `world_telnet.rs`, `world_ssh.rs`, `id-core/src/idbundle.rs`; MQTT (`src/device_bridge.rs`) and MCP (`id-caps/src/mcp_bridge.rs`) have in-memory contract/translator libs with no wire transport daemon yet. |

### 1.2 Master Client × Server Audit Matrix (REST, WebSocket, GraphQL)

| Protocol | **Server Support on `main`** | **Client Support on `main`** | **Readiness Verdict for External Tool / Agent** |
|---|---|---|---|
| **REST (HTTP/1.1 + SSE)** | **Substantial but fragmented.** 36 core routes in `id-web/src/routes.rs:560-650`; 5 `/v1/*` run/session/manifest routes (`runs.rs:87`, `sessions.rs:499-505`, loopback-only); 7 `/api/gallery/*` (`gallery.rs:69-81`); 7 `/api/world/*` + `/id/session/{id}` (`world_ws.rs:99-118`, SSE stream stubbed empty!); 4 `/explore*`/`/invite` (`explore.rs:44-47`); `/.well-known/id-transport-advertisement` (`transport_ad.rs:25`); 45+ default-home `/api/*`, `/native/*`, `/compat/*`, `/scope/*` routes (`default_home.rs:353-416` + `default_home_routes/*`); standalone `id-platform-html` (`lib.rs:202-206`). **Missing:** OpenAPI, RFC 9457 problem+json, unified pagination/`Link`, `Idempotency-Key`, remote auth on `/v1/*`, functional `/id/session/{id}/stream` SSE, fine-grained cap tokens. | **Split & severely limited for apps/agents.** (1) `id-sync/src/bridge_http.rs:1-32` has a production `ReqwestHttp` client with Ed25519 challenge proofs (`x-id-nonce`, `x-id-proof`) exclusively for the Cloudflare hosted bridge (`/v1/bridge/*`). (2) World/Roc apps have ONLY `http.fetch` (`catalog.rs:218-232, 587-595`; `world/http_fetch.rs:45-148`) — strictly `GET`-only, no custom headers, no body, no response headers, `32 KiB` cap, `10 req/min`, blocking OS thread spawn. (3) `net.connect` (`catalog.rs:885`) fails closed (`unknown_cap`, `actor.rs:3550`). (4) Browser JS (`web/src/world-http.ts`) validates only `/api/world/host-view` & `/api/world/invite`. | **Server: Yellow** (local agent works on `/v1/runs` + `/api/*`, but remote REST-only agent is blocked on `/v1/*` and broken on `/id/session/{id}/stream`). **Client: Red** (Roc apps cannot POST/PUT/DELETE, send auth headers, or read SSE). |
| **Arbitrary WebSocket** | **5 fixed endpoints; zero arbitrary subprotocol hosting.** `/ws/world` (`world_ws.rs:683-703`), `/ws/collab/{doc_id}` (`collab.rs:1693-1710`), `/ws/tags` (`tags_ws.rs:206-270`), `/v1/sessions/{id}/socket` (`sessions.rs:856-942`), `/ws/stream` (`default_home/stream_ui.rs:1298-1365`). Only `/ws/world` negotiates a subprotocol — hardcoded single `"id.v1"` (`world_ws.rs:692`). No app-declared custom `Sec-WebSocket-Protocol` routing; `/ws/world` rejects non-UTF-8 binary payloads (`world_ws.rs:708-714`); `/ws/stream` & `/v1/sessions/{id}/socket` omit `.max_message_size(...)`, Ping/Pong, and lag handling. | **Internal-only; zero app/agent WS client capability.** `tokio-tungstenite@0.30.0` is used in production ONLY inside `id-sync/src/bridge.rs:40-41` (hosted bridge range sync) and `src/serve_proxy_leg.rs:50-51` (serve-proxy fallback leg), plus `id-web` dev-dependency tests. `catalog.rs` has **0** `ws.*` capabilities; `net.connect` has no executor (`actor.rs:3550`). Neither Roc apps nor CLI tools can dial arbitrary third-party WebSocket servers (e.g., ATProto Jetstream, Discord Gateway, Slack Socket Mode, `graphql-ws`). | **Server: Yellow-Red** (fixed `id.v1` works for ID worlds; arbitrary subprotocols unsupported; 2 WS endpoints unhardened). **Client: Red** (impossible for Roc apps or bridges outside Rust core). |
| **GraphQL** | **Completely absent (`0%`).** `Cargo.lock` contains `0` GraphQL server crates (`async-graphql`, `juniper`, `graphql-parser`). GitHub code search for `graphql` across `pkgs/id` returns `10` hits exclusively in editor syntax highlighting (`web/src/highlight.ts`), file-mode classifier (`id-web/src/content_mode.rs:183`), formatting config, and roadmap/inventory docs (`IDEA-0454`). Zero schema, zero introspection, zero HTTP/SSE/`graphql-transport-ws` endpoints. | **Completely absent (`0%`).** `Cargo.lock` contains `0` GraphQL client crates (`cynic`, `graphql_client`). Moreover, a Roc app **cannot even build a user-space GraphQL client** on `http.fetch`, because GraphQL over HTTP ([`graphql/graphql-over-http`](https://github.com/graphql/graphql-over-http)) requires `POST` + `Content-Type: application/json` + JSON body + `Authorization` headers, all rejected by `GET`-only `http.fetch` (`catalog.rs:218-225`). | **Server: Red (0%)**. **Client: Red (0%)**. A GraphQL-only agent or frontend cannot speak to ID at all today. |

### 1.3 Deep REST Audit (Server & Client — Concrete Gaps with Code Evidence)

ID's HTTP/REST surface has evolved organically across four waves: (a) core file/collab/tag/identity endpoints (`routes.rs:560-650`, `tags_ws.rs`, `gallery.rs`), (b) the `#10392` CLI-parity REST run/session API (`runs.rs`, `sessions.rs`), (c) `#5811` world HTTP/HTTPS fallback endpoints (`world_ws.rs:99-118`, `transport_ad.rs`), and (d) the `#18429` multi-platform default-home & native/compat routes (`default_home.rs:353-416`, `default_home_routes/*`, `id-platform-html/src/lib.rs:202-206`). While functional for browser SPA and local CLI parity, auditing against RFC 9110 ([rfc9110](https://www.rfc-editor.org/rfc/rfc9110.html)), RFC 9111 ([rfc9111](https://www.rfc-editor.org/rfc/rfc9111.html)), RFC 9457 ([rfc9457](https://www.rfc-editor.org/rfc/rfc9457.html)), and the IETF `Idempotency-Key` draft ([draft-ietf-httpapi-idempotency-key-header](https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/)) uncovers **7 concrete Server gaps** and **2 concrete Client gaps**:

1. **Gap REST-S1 — `/v1/runs` and `/v1/sessions/*` Are Strictly Loopback-Only (`runs.rs:53-58`, `sessions.rs:507-512, 523-525`):**
   - `runs.rs:53-58` and `sessions.rs:507-512` refuse any request from a non-loopback peer OR carrying `Forwarded`/`X-Forwarded-*` headers with `403 Forbidden` (`"sessions are served to loopback clients only (#10392 §4.7)"`).
   - *Impact:* A remote REST-only agent (or any client behind TLS-terminating Nginx/Caddy/Cloudflare) cannot invoke `POST /v1/runs`, `POST /v1/sessions`, `POST /v1/sessions/{id}/input`, or `GET /v1/sessions/{id}/events`, even when holding a valid Ed25519 identity proof or capability token!
2. **Gap REST-S2 — HTTPS World Fallback Carrier (`/id/session/{id}` + `/id/session/{id}/stream`) Is Stubbed (`world_ws.rs:723-790`):**
   - `GET /id/session/{id}/stream` (`world_ws.rs:781-790`) ignores `Path(_session_id)` and immediately returns `Sse::new(futures::stream::empty::<Result<Event, axum::Error>>())` — closing the SSE stream with zero events!
   - `POST /id/session/{id}` (`world_ws.rs:723-775`) likewise ignores `Path(_session_id)`, spawns an ephemeral `run_session(&hub, &mut io)` for the single POST batch, and drops the session when `inbound_tx` closes — violating `#5811 §4.1`'s own doc-comment (*"The session outlives the carrier: the client resumes with the same session ID and last-seen sequence"*).
   - *Impact:* Any REST/SSE-only agent or corporate-proxy client where WebSocket `Upgrade` is blocked cannot maintain a live world session over HTTPS!
3. **Gap REST-S3 — Zero Machine-Readable OpenAPI / Schema Discovery (`Cargo.lock`, `id-pg/src/refusal.rs:55`):**
   - `utoipa`, `aide`, and `openapiv3` are `ABSENT (0)` in `pkgs/id/Cargo.lock`. GitHub code search for `openapi` across `pkgs/id/` matches ONLY `pkgs/id/crates/id-pg/src/refusal.rs:55` (which *refuses* PostgREST OpenAPI discovery!).
   - While `GET /.well-known/id-transport-advertisement` (`transport_ad.rs:25-51`) serves signed transport endpoints and `GET /v1/apps/{app}/manifest` (`runs.rs:43`) serves one app's manifest, there is no `GET /v1/openapi.json` (or `/.well-known/id-api-capabilities`) allowing external REST agents, MCP generators, or SDK codegens to discover routes, auth schemes, and schemas programmatically.
4. **Gap REST-S4 — Four Incompatible Error Envelopes & Zero RFC 9457 `application/problem+json`:**
   - Empirical scan across `id-web` reveals four divergent error formats:
     - `routes.rs` & `world_ws.rs:677`: `{"error": "<string>"}`
     - `tags_ws.rs:76-80`: `{"ok": false, "message": "<string>", "count": null}`
     - `default_home/transport.rs:135` & `stream_ui.rs:1342`: `{"ok": false, "error": "<code_or_string>"}`
     - `sessions.rs:749-769`: `{"seq": u64, "status": "refused", "kind": "...", "expected": ..., "error": "..."}`
   - Zero routes emit RFC 9457 `application/problem+json` (`type`, `title`, `status`, `detail`, `instance` + structured `capability_shortfall` / `retry_after_ms` extensions).
5. **Gap REST-S5 — Fragmented Pagination & Missing RFC 8288 `Link` / Bounded Cursors:**
   - `gallery.rs:17, 135, 331` uses `after` + `limit` (good); `world_ws.rs:123` uses `after` returning `next_after` (verified in `web/src/world-http.ts:31, 105-122`); `sessions.rs:19, 635` uses `since`/`after`/`before`/`all=1` + `Last-Event-ID`; **but** `/api/files` (`routes.rs:592`), `/api/tags` (`tags_ws.rs:121-131`), and `/api/stream` (`default_home.rs:359`) have no uniform opaque cursor pagination or RFC 8288 `Link: <...>; rel="next"` headers, creating unbounded response payloads under heavy-use scale.
6. **Gap REST-S6 — Zero `Idempotency-Key` Support Across `/api/*` Mutations:**
   - Only `POST /v1/sessions/{id}/input` (`sessions.rs:788-793`) implements retry-safe idempotency (via monotonic `seq`, returning `202 Accepted` first time, `200 OK` `"repeated"` on exact retry, `409 Conflict` on content mismatch). None of `/api/save`, `/api/new`, `/api/files/send`, `/api/stream/post`, `/api/world/invite`, or `/api/transport/dispatch` honor an `Idempotency-Key` header (IETF HTTPAPI draft), risking duplicate writes when REST clients retry over flaky WAN/mobile links.
7. **Gap REST-S7 — Coarse Static Bearer Auth & Sparse Content Negotiation (`security.rs:42-304`):**
   - `WebSecurity` (`security.rs:42-304`) enforces one static listener-wide bearer token (`Authorization: Bearer <secret>` or `id_token` cookie) plus Origin/Host matching — NOT per-principal Ed25519 challenge proofs (`bridge_http.rs:16-24` has those ONLY for `/v1/bridge/*`) and NOT attenuated capability tokens (delegated read-only or world-scoped HTTP grants).
   - `Accept` header content negotiation is only inspected in `runs.rs` (`text/event-stream` vs `application/json`, `406` on mismatch) and `default_home/stream_ui.rs`; `routes.rs` and `id-platform-html` do not negotiate `application/json` vs `text/html` vs `application/cbor`/`application/vnd.id.postcard` cleanly via `Accept` + `Vary: Accept`.
8. **Gap REST-C1 — Outbound `http.fetch` Is Strictly `GET`-Only, Headerless, Small (`32 KiB`), Slow (`10 req/min`), and Blocks an OS Thread (`world/http_fetch.rs:45-148`, `catalog.rs:218-232`, `world_caps.rs:532-562`):**
   - Exact verified constants in `pkgs/id/crates/id-caps/src/world_caps.rs:532-562`: `MAX_HTTP_FETCH_URL_BYTES = 2048`, `MAX_HTTP_FETCH_RESPONSE_BYTES = 32 * 1024` (32 KiB!), `MAX_HTTP_FETCH_REDIRECTS = 3`, `MAX_HTTP_FETCH_TIMEOUT_MS = 10_000`, `MAX_HTTP_FETCH_BURST = 10`, `HTTP_FETCH_RATE_WINDOW_MS = 60_000`.
   - `catalog.rs:218-225`: `HTTP_FETCH_ARGUMENTS` accepts ONLY `url: String` — *"A fetch names no method and sends no body — GET only — so the URL is the whole request."* No `method` (`POST`/`PUT`/`PATCH`/`DELETE`), no allowlisted request headers (`Authorization`, `Content-Type`, `Accept`, `If-None-Match`, `Idempotency-Key`), no request body, no response headers (`ETag`, `Content-Type`, `Link`, `Retry-After`) in `HttpFetchOutcome` (`http_fetch.rs:32-39`).
   - `http_fetch.rs:72-83` spawns a fresh OS thread (`std::thread::spawn`) and blocks the caller via `handle.join()` on `reqwest::blocking::Client` — risking thread-exhaustion under heavy concurrent world execution!
   - *Design Note (Security Preserved):* `http_fetch_url.rs:25-84` gets SSRF/allowlist defense right (exact `host[:port]` allowlist, no credentials in URL, every redirect hop re-validated against allowlist, `.no_proxy()`). An upgraded `http.request` (v2) capability MUST preserve that exact per-hop allowlist + private-IP/DNS-rebinding block (`#1062`) while adding explicit allowlisted HTTP methods, safe header allowlist (with host-injected secret bindings so raw API keys never enter guest memory!), bounded request bodies, response headers, and async non-blocking execution!
9. **Gap REST-C2 — `net.connect` Capability Is Declared but Unimplemented (`catalog.rs:885-893`, `actor.rs:3542-3560`):**
   - `net.connect` is registered in `catalog.rs:885` under `CLASS_NET_OUT` (excluded from default ceiling), **but** `actor.rs:3542-3560` explicitly places `"net.connect"` in `STAGED_NO_EXECUTOR`, failing closed with `unknown_cap` on every invocation. Protocol viewer apps (`gopher-viewer`, `gemini-viewer`, `telnet-viewer`, `ssh-viewer`) declaring `net.connect` in `app.toml` therefore rely on host-side `id-web` proxy routes rather than a real capability-scoped guest socket executor.

### 1.4 Deep WebSocket Audit (Server & Client — Concrete Gaps with Code Evidence)

Auditing ALL **5** WebSocket server endpoints in `id-web` against RFC 6455 ([rfc6455](https://www.rfc-editor.org/rfc/rfc6455.html)) and ID's own `#5811` / `id-core/src/frames.rs` invariants reveals severe inconsistency across endpoints:

| Endpoint (`id-web`) | Exact Source Location | `Sec-WebSocket-Protocol` (`.protocols()`) | `.max_message_size()` | Text vs Binary Framing | Ping / Pong Keepalive | Backpressure & Lag Behavior | Auth / Capability Handshake |
|---|---|---|---|---|---|---|---|
| `/ws/world` & `/prog/ws/world` | `world_ws.rs:84, 683-855` | Hardcoded **single** `["id.v1"]` (`L692`) | `MAX_WS_MESSAGE_BYTES` (`1 MiB + 4`, `L693`) — **OK** | Text (JSON) + Binary (`4B BE len + payload`, **UTF-8 JSON only**, rejects raw binary `L708-714`) | Replies `Pong` to `Ping` (`L830-835`); no server-initiated idle ping timer | Bounded per-session queues; drops/closes on send error | In-band `{"type":"join","capability":"..."}` (`L1694`) + optional `WebSecurity` bearer |
| `/ws/collab/{doc_id}` | `routes.rs:644`, `collab.rs:1693-1710` | **None** | `MAX_FRAME_BYTES` (`1 MiB`, `L1699`) — **OK** | Binary MessagePack (`rmp_serde`) + empty text `""` keepalive (`L17, 33-38`) | App-level empty text `""` every 60s (`L230-232`) | `broadcast::channel(256)` (`L297`); slow readers recover via doc version resync | In-band MessagePack `[8, token]` `Auth` + `[9, ...]` refreshed token (`L1440-1447`) |
| `/ws/tags` | `routes.rs:646`, `tags_ws.rs:206-275` | **None** | `MAX_FRAME_BYTES` (`1 MiB`, `L210`) — **OK** | Outbound JSON text only; inbound messages drained/ignored (`L239-247`) | Implicit tungstenite auto-pong while drain task polls | `RecvError::Lagged(skipped)` explicitly matched (`L223, 271`) | Global `WebSecurity` only; no per-namespace cap handshake |
| `/v1/sessions/{id}/socket` | `sessions.rs:504, 856-942` | **None** | **MISSING!** (Axum/tungstenite default `64 MiB`!) (`L880`) | Text JSON only; `Message::Binary` silently ignored (`L928`) | **None** (`L928` ignores non-Text) | Bounded `mpsc::channel(EVENT_BUFFER)` (`L902`) + `truncated` notice (`L910-913`) | Loopback-only `403` (`L864-866`); no remote credential auth |
| `/ws/stream` | `default_home.rs:362`, `default_home/stream_ui.rs:1298-1365` | **None** | **MISSING!** (Axum/tungstenite default `64 MiB`!) (`L1302`) | Text JSON only; `Message::Binary` silently ignored (`L1352`) | **None** | **Silently swallows `RecvError::Lagged`!** (`L1356` `if let Ok(entry)`) | **NONE!** Any client can post with self-declared `"author"` (`L1320`) |

**5 Concrete Verified WebSocket Gaps:**
1. **Gap WS-S1 — Zero Arbitrary `Sec-WebSocket-Protocol` Negotiation & App Subprotocol Hosting:** `world_ws.rs:692` hardcodes `ws.protocols([WSS_SUBPROTOCOL])` (`"id.v1"`), and the other 4 endpoints call no `.protocols(...)` at all. GitHub code search for `Sec-WebSocket-Protocol` across `pkgs/id/` returns **`0`**. ID cannot host third-party or app-defined WS subprotocols (such as `graphql-transport-ws`, `mqtt` over WS, `matrix`, custom binary game protocols, or `capnp-rpc`).
2. **Gap WS-S2 — Missing `max_message_size` Caps Contradicting `id-core/src/frames.rs:20-24`:** `id-core/src/frames.rs:20-24` explicitly claims *"every WebSocket endpoint sets `max_message_size(MAX_WS_MESSAGE_BYTES)`"*, yet BOTH `/v1/sessions/{id}/socket` (`sessions.rs:880`) and `/ws/stream` (`default_home/stream_ui.rs:1302`) omit `.max_message_size(...)`, exposing Axum/tungstenite's `64 MiB` default to memory-exhaustion DoS!
3. **Gap WS-S3 — No Arbitrary Binary Frame Pass-Through on `/ws/world` (`world_ws.rs:708-714`):** `carrier_payload_to_inbound` runs `String::from_utf8(payload)` and returns `Inbound::Unsupported` for any non-UTF-8 bytes, preventing `#5808` binary postcard envelopes or custom binary game deltas from riding `/ws/world` even inside `Message::Binary` frames!
4. **Gap WS-S4 — Silent Lag Drops, Missing Keepalives, and Missing Auth on `/ws/stream` & `/v1/sessions/{id}/socket`:** `/ws/stream` (`stream_ui.rs:1305-1365`) silently drops missed messages on `RecvError::Lagged`, has no Ping/Pong dead-peer reaper (leaking idle sockets behind NATs), and accepts unauthenticated writes with arbitrary `"author"` spoofing (`L1320`). `/v1/sessions/{id}/socket` (`sessions.rs:896-942`) similarly lacks dead-peer Ping/Pong and rejects remote authenticated agents.
5. **Gap WS-C1 — Zero Outbound WebSocket Client Capability for Roc Apps, Agents, and External Bridges:** Production `tokio-tungstenite@0.30.0` is locked exclusively inside `id-sync/src/bridge.rs` (hosted bridge sync) and `src/serve_proxy_leg.rs` (serve-proxy fallback). `id-caps/src/world_caps/catalog.rs` registers ZERO `ws.connect` / `ws.send` / `ws.recv` capabilities, and `net.connect` fails closed (`actor.rs:3550`). Consequently, neither Roc apps nor ID-hosted bridge workers can connect outbound to ATProto Jetstream/Firehose, Slack Socket Mode, Discord Gateway, external `graphql-ws` subscriptions, or remote ID worlds over WSS.

### 1.5 Deep GraphQL Audit (Server & Client) + Minimal Capability-Safe Design

**Empirical Verification of Absence:**
- `pkgs/id/Cargo.lock`: `async-graphql = 0`, `juniper = 0`, `graphql-parser = 0`, `cynic = 0`, `graphql_client = 0`.
- GitHub code search `graphql repo:developing-today/code path:pkgs/id`: `10` total files — ONLY CodeMirror/highlight syntax coloring (`web/src/highlight.ts`, `highlight.test.ts`), file-type extension classifier (`crates/id-web/src/content_mode.rs:183`), Nix/treefmt config, and planning/research docs (`book/design/high-level-roadmap.md`, `book/research/{current-issue-map,research-idea-inventory}.md`, `idea-inventory.toml` `IDEA-0454`).
- **Client side:** Even a pure-Roc GraphQL client library cannot work today because `http.fetch` (`catalog.rs:218-225`) prohibits `POST`, request bodies, `Content-Type: application/json`, and `Authorization` headers.

**Minimal Capability-Safe GraphQL Surface Over ID's Graph Layer (Track C Integration):**
GraphQL should NEVER replace ID's primary P2P wire (`#5808` postcard / `/id-sync/1`) or lock the core graph to one query language (`#10236` / `IDEA-0229`), nor should it force any dependency onto local-first zero-central-infra nodes. Instead, ship an **optional, feature-gated `id-graphql` adapter crate** (`--features graphql` on `id-web`) adhering to three verified external specifications:
1. **Standard Wire Bindings:**
   - **Queries & Mutations:** [GraphQL over HTTP](https://github.com/graphql/graphql-over-http) (`POST /v1/graphql` and `GET /v1/graphql` for persisted queries only; negotiates `application/graphql-response+json` with proper `4xx`/`5xx` transport status codes alongside legacy `application/json` compatibility).
   - **Subscriptions (Proxy-Safe):** [GraphQL over SSE](https://github.com/enisdenjo/graphql-sse) (`text/event-stream`, distinct-connection and single-connection modes) so corporate-proxy and REST/SSE agents receive live Track C graph deltas (`IDEA-0003`, `IDEA-0015`) without WebSocket upgrades.
   - **Subscriptions (Full-Duplex):** [`graphql-transport-ws`](https://github.com/enisdenjo/graphql-ws/blob/master/PROTOCOL.md) (`Sec-WebSocket-Protocol: graphql-transport-ws`, implementing `connection_init` with capability token -> `connection_ack`, `subscribe` -> `next`/`complete`, and `ping`/`pong`), built on top of Track E's proposed arbitrary WebSocket subprotocol router (Gap WS-S1).
2. **Capability-Safe Resolver Boundary (Zero Information Leakage):**
   - Every GraphQL execution context is instantiated from a verified **ID capability principal** (attenuated Ed25519 capability token or signed session).
   - Every field resolver delegates strictly to Track C's capability-filtered graph read/query API (`IDEA-0003`, `#13583` reader-profile visibility). Unreadable nodes/edges MUST behave identically to non-existent nodes (zero existence oracle via distinct error codes, aggregate `totalCount`, or node-ID enumeration; aligned with `IDEA-0206` existence privacy).
   - Mutations map 1:1 to signed Track B/C write operations (requiring explicit write capability + optional `Idempotency-Key`, emitting an auditable journal/event receipt rather than bypassing admission).
3. **Mandatory Anti-DoS Complexity, Depth, Alias, and Cost Guards (Static AST Pre-Execution):**
   GraphQL's nested graph traversal is a textbook asymmetric DoS vector (a 200-byte cyclic query can trigger $O(d^k)$ resolver calls). Before executing ANY parsed AST, `id-graphql` MUST enforce deterministic static limits wired into `#5685` adversarial CI tests and `id-caps` quotas:
   - **Max Query Depth:** `<= 8` (configurable lower per-world/public tier; cyclic fragments rejected statically).
   - **Max Aliases & Directives:** `<= 16` aliases per document (prevents alias-amplification DoS where one query repeats an expensive field 500× under `a1: ... a500:`).
   - **Max List Breadth / Fan-Out:** Every connection/list field MUST specify bounded cursor pagination (`first`/`last <= 100`; unbounded list arguments rejected with `400`).
   - **Static Weighted Cost Budget:** Compute upper-bound query cost $C(Q) = \sum_{\text{node}} w(\text{field}) \times \prod_{\text{ancestors}} \text{limit}(\text{ancestor})$; reject before resolver execution if $C(Q) > C_{\max}$ (default `1,000` units for anonymous/public, `10,000` for authenticated agents), and charge actual visited graph edges against the principal's `id-caps` quota (`#1067` / `IDEA-0046`).
   - **Introspection & Batching Controls:** Disable `__schema`/`__type` introspection by default on public untrusted listeners unless `graph.introspect` capability is held; cap HTTP query batching to `<= 5` operations and enforce a `64 KiB` max query document size; support **Persisted Query Allowlists** (SHA-256 hash-addressed queries) for hardened public deployments.
4. **Outbound GraphQL Client Strategy:**
   - Do **not** embed a monolithic GraphQL client crate in `id-worlds`. Once Gap REST-C1 (`http.request` with `POST`, headers, body) and Gap WS-C1 (`ws.connect` with `Sec-WebSocket-Protocol: graphql-transport-ws`) land, ANY Roc app or agent bridge can speak full GraphQL (queries, mutations, SSE/WS subscriptions) via a tiny pure-Roc library package (`pkgs/id/packages/id-graphql-client/`) with zero additional host attack surface!

---

## 2. Asymmetric & Mixed Transport Paths: Long-Tail Matrix & Wire-Invariant Semantics

ID's multi-transport design (`#13926`, `#13929`, `doc/2026-11-24T01-04-53Z_design_multi-transport-reach/`, `config/transport-adapters/registry.json`, `id-worlds/src/multi_transport.rs`) establishes two foundational distinctions:
1. **Transport vs Proxy (`#13929` S1):** A `transport` carries signed ID envelopes end-to-end; a `proxy` terminates at a third-party system (Zulip, Slack, Discord, Matrix bridge, mcpx upstream) where identity is a proxy-held mapping and custody/translation loss MUST be explicitly declared with `writes_enabled_by_default = false`.
2. **Independent Per-Direction Levels:** Every adapter declares `levels.send` and `levels.receive` independently from `{none, read, bidirectional, write-capable, sync-equivalent}`, and routes compose independent send and receive adapters (*"send over carrier pigeon, receive over fax"*).

### 2.1 Comprehensive 19-Carrier Long-Tail Transport Matrix

Every limit below is verified from its primary specification or `developing-today/code` `main` (`0625e277`):

| # | Carrier Family | Primary Spec / Source | Shape | Payload / Frame / MTU Limit | Reliability & Ordering | Interactivity Class | Identity Binding | Default Levels (`send` / `recv`) | Store-and-Forward & Revocation Constraint | Status on `main` (`0625e277`) |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | **Iroh / QUIC Direct** | [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000.html); [`n0-computer/iroh`](https://github.com/n0-computer/iroh) (`iroh@1.5.0`) | `transport` | Streams: `1 MiB` ID frame (`frames.rs:25`); Datagrams: ~`1,200 B` path MTU | Streams: reliable, ordered per-stream (no cross-stream HOL); Datagrams: unreliable, unordered | Real-time (60 Hz+) | Cryptographic (Ed25519 TLS/QUIC EndpointId) | `sync-equivalent` / `sync-equivalent` | Online P2P; immediate revocation check | **Shipped** (11 ALPNs in `serve.rs:1633-1685`) |
| 2 | **Iroh Relay / Serve-Proxy** | `iroh-relay@1.5.0`; `#14918` (`src/serve_proxy*.rs`) | `transport` | Serve-proxy DATA cap `16 KiB` (`serve_proxy.rs:23`); TLS 1.3 CONNECT or WS binary fallback | Ordered per-stream with mux credit & 5-min in-memory resume tail (`#14918`) | Interactive / Real-time (20–60 Hz) | Cryptographic (E2E ciphertext; broker sees no plaintext) | `sync-equivalent` / `sync-equivalent` | Transient relay/5-min buffer; receipt-time revocation | **Partial** (`iroh-relay` shipped; serve-proxy slices 1–6 landed, slice 7 RESUME/E2E in progress `#14918`) |
| 3 | **Tor Onion Services v3** | [Tor Rend-Spec v3](https://spec.torproject.org/rend-spec/index.html); [encoding](https://spec.torproject.org/rend-spec/encoding-onion-addresses.html) | `transport` | Stream over TCP; underlying fixed Tor cells (`514 B` link v4 / `498 B` relay payload); ID `1 MiB` frame chunks cleanly | Reliable, ordered TCP stream over 6-hop rendezvous circuit (3 client + 3 service) | Interactive-slow (turn-based / async sync) | Cryptographic (56-char base32 Ed25519 `.onion` pubkey + inner ID sig) | `sync-equivalent` / `sync-equivalent` | Online circuit (high churn); reconnect resumes via journal seq | **Design only** (`arti-client` absent in `Cargo.lock`; `#13926`) |
| 4 | **Noise Protocol Netlayers** | [Noise Spec Rev 34](https://noiseprotocol.org/noise.html) | `transport` | Hard spec ceiling **`65,535 B`** per Noise transport message (incl. 16 B AEAD tag) -> `#5810` chunking required for `> 65,519 B` | Depends on underlay (TCP/UDS/Bluetooth/LoRa/UDP); AEAD nonce requires monotonic counter or explicit nonce | Real-time (over TCP/UDP) to async (over radio/mesh) | Cryptographic (Static Curve25519/Ed25519 binding in `XX`/`IK`/`NK`) | `sync-equivalent` / `sync-equivalent` | Stateful ratchet if interactive; one-shot `N`/`X` pattern for store-and-forward | **Design only** (`snow`/`noise-protocol` absent in `Cargo.lock`) |
| 5 | **Veilid** | [Veilid](https://veilid.com/); [`veilid.capnp`](https://gitlab.com/veilid/veilid/-/raw/main/veilid-core/proto/veilid.capnp) | `transport` | **`32,768 B`** (`maxAppMessageMessageLen`, `maxAppCallQ/AMessageLen`) -> `#5810` chunking required for larger envelopes | `AppMessage`: unordered best-effort; `AppCall`: request/reply over private onion-like routes | Interactive-slow / Async sync | Cryptographic (DHT/route keys + inner ID Ed25519 sig) | `bidirectional` / `bidirectional` (sync via chunked DHT/AppCall) | Private routes expire & rotate; receipt-time revocation + DHT TTL | **Design only** (`veilid-core` absent in `Cargo.lock`) |
| 6 | **ActivityPub** | [W3C ActivityPub](https://www.w3.org/TR/activitypub/) | `proxy` or `transport` (when carrying signed `ID-ENV/1` attachment) | Server-defined JSON-LD HTTP POST body (typically `64 KiB`–`5 MiB`); media via URL | At-least-once HTTP delivery with exponential retries; unordered across servers | Store-and-forward / Async social | Mapped (HTTP Signatures / domain actor) unless carrying inner `ID-ENV/1` Ed25519 sig | `read` / `write-capable` (opt-in) | Delayed inbox delivery (seconds to days); strict receipt-time revocation + dedup by `envelope_id` | **Design only** (`#13926`) |
| 7 | **ATProto (XRPC + Firehose + Jetstream)** | [`bluesky-social/atproto`](https://github.com/bluesky-social/atproto); [`jetstream`](https://github.com/bluesky-social/jetstream) | `proxy` / `transport` (signed MST repo records) | XRPC JSON/CBOR over HTTPS; Firehose (`subscribeRepos`) CAR blocks over WS; Jetstream JSON WS with `cursor` replay | XRPC: request/response; Firehose/Jetstream: ordered sequence cursor with finite replay window | Near-real-time feed (1–10 Hz) / Async writes | Cryptographic DID (`did:plc` / `did:web` signing key) mapped to ID key | `read` / `bidirectional` (read-first per `#13787`) | Cursor-based catch-up; repo MST commits are self-authenticating signed DAGs | **Research + App UI** (`doc/2026-11-25T19-20-00Z_research_id13787_atproto-read/`; no live PDS/Jetstream Rust adapter yet) |
| 8 | **Email (SMTP / IMAP / PGP / Ed25519)** | [RFC 5321](https://www.rfc-editor.org/rfc/rfc5321.html); [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322.html); [RFC 9051](https://www.rfc-editor.org/rfc/rfc9051.html) | `transport` | Practical MTA ceiling `10–25 MiB` (base64 expands binary by `+33%`; RFC 5322 998-char line folding) | Best-effort / at-least-once store-and-forward; unordered; multi-hop MTA queuing | Store-and-forward (seconds to hours) | **Envelope-only cryptographic** (`From:` / DKIM are NOT ID identity; inner `ID-ENV/1` sig mandatory!) | `write-capable` / `bidirectional` (signed payload) | Extreme delay + MTA retries -> **mandatory** receipt-time revocation, expiry, and `envelope_id` replay cache | **Registry S1 only** (`email-bootstrap` in `config/transport-adapters/registry.json`; `lettre`/`async-imap` absent) |
| 9 | **MQTT v5.0** | [OASIS MQTT v5.0](https://docs.oasis-open.org/mqtt/mqtt/v5.0/mqtt-v5.0.html); `#2343` (`src/device_bridge.rs`) | `transport` (brokered) | Max packet `268,435,455 B` (256 MiB - 1); ID `id.device.v1` caps `wants`/`events` at `64 KiB`, `args` at `8 KiB` (`device_bridge.rs:16-17`) | QoS 0 (at-most-once), QoS 1 (at-least-once), QoS 2 (exactly-once); ordered per-topic per-client | Interactive / IoT (1–20 Hz; ESP32 `>= 1 Hz` `MIN_TIME_TICK_MS = 1000`) | Mapped (TLS + per-device token) or Cryptographic (`ID-ENV/1` payload) | `bidirectional` / `write-capable` | **Reject retained `wants` (`device_bridge.rs:14-15`)** to prevent stale replay! Native v5 `Response Topic` + `Correlation Data` supports asymmetric reply routing | **In-memory PoC** (`src/device_bridge.rs`; `rumqttc`/`rumqttd` absent in `Cargo.lock`) |
| 10 | **HTTP/REST + SSE** | [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html); [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111.html); [WHATWG SSE](https://html.spec.whatwg.org/multipage/server-sent-events.html) | `transport` | Request/response configurable (`id-web` stream cap `8 MiB` `runs.rs:109`, batch `16 × 1 MiB` `wss_https.rs:65-68`); SSE UTF-8 text lines (`data:` base64 for binary) | Reliable per-request TCP/TLS; SSE ordered unidirectional push with `Last-Event-ID` resume | Turn-based (REST) to 1–10 Hz push (SSE+POST) | Mapped (Bearer/cookie) or Cryptographic (`x-id-nonce`/`x-id-proof` `bridge_http.rs:20` or `ID-ENV/1`) | `bidirectional` / `write-capable` / `sync-equivalent` (bridge) | Idempotency keys needed for POST retries; SSE `Last-Event-ID` prevents gap loss | **Shipped (partial)** (`id-web`, `id-platform-html`, `bridge_http.rs`; gaps REST-S1..C2 audited in §1.3) |
| 11 | **WebSocket / WSS** | [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455.html); `#5811` (`wss_https.rs`, `world_ws.rs`) | `transport` | `MAX_WS_MESSAGE_BYTES = 1 MiB + 4` (`wss_https.rs:61`); binary or UTF-8 text frames | Reliable, strictly ordered over TCP/TLS (suffers TCP HOL blocking under packet loss) | Real-time (10–60 Hz on clean links) | Cryptographic (in-band join capability / Ed25519 challenge `bridge.rs:11-13`) | `sync-equivalent` / `sync-equivalent` | Online persistent socket; reconnect resumes via `seq` / `RESUME` token | **Shipped (partial)** (5 fixed endpoints in `id-web`, internal client only; gaps WS-S1..C1 in §1.4) |
| 12 | **MCP (Model Context Protocol)** | [`modelcontextprotocol`](https://github.com/modelcontextprotocol/modelcontextprotocol) (`stdio` + Streamable HTTP); `#6280` (`mcp_bridge.rs`) | `proxy` (outbound `mcpx-door`) or `transport` (inbound agent shell) | JSON-RPC 2.0 over newline-delimited `stdio` or HTTP POST + SSE (`Mcp-Session-Id`); bounded by world frame caps | Ordered per `stdio` stream; per-request RPC over Streamable HTTP | Interactive agent loop (0.2–10 Hz) | Mapped (`mcpx-door` custody) or Agent Key + Join Capability (`mcp_bridge.rs:9-11`) | `write-capable` / `bidirectional` (pinned 8 tools, 5 forbidden `mcp_bridge.rs:19-67`) | Session-pinned tool-definition SHA-256 hash rejects tool-poisoning drift (`mcp_bridge.rs:75-85`) | **Partial** (`mcp_bridge.rs` translator + E2E test shipped; live MCP JSON-RPC wire server/client daemon open `#6280`, `IDEA-0203`) |
| 13 | **IRC / IRCv3** | [RFC 2812](https://www.rfc-editor.org/rfc/rfc2812.html); [`ircv3-specifications`](https://github.com/ircv3/ircv3-specifications) (`message-tags.md`, `multiline.md`, `sasl-3.2.md`) | `proxy` (external IRCd) or `transport` (ID-native IRC listener) | RFC 2812 **`512 B`** max line incl. `\r\n`; IRCv3 adds **`4,096 B`** client tags / **`8,191 B`** server tags + `multiline` batching | Ordered per-TCP connection; no native delivery ACK; server flood-throttling (~1–2 lines/s) | Interactive text (0.5–2 Hz) | Mapped (nick/SASL) on external IRCd; Cryptographic via signed `ID-ENV/1` compact command or IRCv3 `+id/sig` client tag | `bidirectional` / `read` (proxy writes opt-in) | Strict flood-rate cap; chunking/URL-pointer pattern needed for payloads `> 400 B` | **Investigation + Roc App** (`doc/2026-10-30T19-40-00Z_investigation_irc_first_chat_on_id/`, `pkgs/id/apps/irc`; no live IRC wire listener/client yet) |
| 14 | **Chat Bots / Proxies (Zulip, Slack, Discord, Matrix)** | [`zulip/zulip`](https://github.com/zulip/zulip); [`matrix-org/matrix-spec`](https://github.com/matrix-org/matrix-spec); `multi_transport.rs:194-231` | **`proxy`** (mandatory custody block `#13929`) | Platform-capped: Discord `2,000 chars`, Slack `4,000–40,000 chars`, Zulip `10,000 chars`, Matrix `65,536 B` event JSON | Platform-managed HTTP/WS queues; rate-limited (1–50 req/s per bot/channel) | Interactive chat (0.5–5 Hz) | **Mapped** (platform user ID mapped by proxy; Matrix optionally adds Ed25519 cross-signing) | `read` / `bidirectional` (**`writes_enabled_by_default = false`** `transport.rs:59`) | Proxy holds bot token, NEVER user signing keys; mutating writes require out-of-band confirmation or signed `ID-ENV/1` attachment | **Trait contract only** (`ExternalChatProxyAdapter` in `multi_transport.rs:197-231`; zero live platform bot daemons yet) |
| 15 | **Gopher** | [RFC 1436](https://www.rfc-editor.org/rfc/rfc1436.txt); `id-platform-gopher/src/lib.rs` | `transport` (plaintext) | Selector line typically `<= 255 B` + `\r\n`; response unbounded dot-stuffed text/menu (`§3.6`) | Single TCP request-response; connection closed after response | Document browse / read-only | **`none`** (plaintext, zero auth) | **`none`** (read-only write refusal `multi_transport.rs:59-61`) / `read` | Stateless; **MUST refuse writes** (`TransportError::ReadOnlyCarrier`) and never downgrade encrypted sessions | **Shipped** (`id-platform-gopher` + `id serve --gopher-port` `serve/protocols.rs:793`) |
| 16 | **Gemini** | [Gemini Spec](https://geminiprotocol.net/docs/protocol-specification.gmi); `id-platform-gemini/src/lib.rs` | `transport` | Hard **`1,024 B`** max request URI & `<META>` header (`lib.rs:33`); response body unbounded `text/gemini` | Single TLS 1.2/1.3 request-response per connection (`10`/`11` query input, `20` body, `60` client cert) | Interactive document / turn-based forms | Cryptographic (TOFU server cert + optional `60`/`61` client TLS cert mapped to ID key) | `read` / `write-capable` (bounded `< 1 KiB` query inputs when cert-bound) | 1-request-per-TLS-conn (session resumption helps); `1,024 B` URL limit forbids large writes without chunking/asymmetric POST | **Shipped** (`id-platform-gemini` + `id serve --gemini-port` `serve/protocols.rs:818`) |
| 17 | **Telnet** | [RFC 854](https://www.rfc-editor.org/rfc/rfc854.txt), 857/858/1073/1091; `world_telnet.rs` | `transport` (plaintext!) | Byte stream with IAC (`0xFF`) escaping (`ECHO`, `SGA`, `NAWS`, `TTYPE`); line or char mode | Reliable, ordered TCP stream | Interactive terminal (1–30 Hz over LAN/overlay) | **`none`** (plaintext! Gated by `#13929 Q4`: loopback-only unless `--telnet-allow-encrypted-overlay` e.g. WireGuard/Tailscale, `serve/protocols.rs:720-731`) | `bidirectional` (only on loopback/encrypted overlay) | Must NEVER be used on untrusted WAN or as fallback for TLS/QUIC sessions (`CarrierDowngrade`) | **Shipped** (`world_telnet.rs` + `id serve --telnet-port`, `#13929 Q4` gate tested `protocols.rs:1123`) |
| 18 | **SSH** | [RFC 4251–4254](https://www.rfc-editor.org/rfc/rfc4251.html); `russh@0.65.4`; `world_ssh.rs` | `transport` | Multiplexed channels over encrypted TCP; exec-frame transport uses `id-core/src/frames.rs` `1 MiB` BE length-prefixed frames | Reliable, ordered per SSH channel; optional keepalive | Interactive terminal / real-time (10–30 Hz) + exec sync | Cryptographic (Ed25519 host key + user public key) | `sync-equivalent` / `sync-equivalent` | Online session; `#785` (`IDEA-0214`) fallback choice for UDP-denied port-22 access still pending owner selection | **Shipped** (`world_ssh.rs`, PTY + `line:` + SSH-over-iroh ALPN `serve.rs:1675`) |
| 19 | **Physical Media / Sneakernet (`IDBUNDLE/1`, QR, USB, Print/Fax)** | `id-core/src/idbundle.rs`; `id-core/src/qr.rs`; `#13889` | `transport` | `IDBUNDLE/1` (USB/SD/disk): multi-GB (BLAKE3 manifest + per-entry digests); ISO-18004 QR: max **`2,953 B`** binary (v40-L), practical camera scan **`~1,200 B`** (v20-M) -> animated fountain/chunked QR for larger payloads | At-least-once / offline batch; arbitrary reorder & duplication across physical hops | Batch / Store-and-forward (minutes to weeks) | Cryptographic (self-contained Ed25519 signatures + BLAKE3 digests) | `sync-equivalent` / `sync-equivalent` | **Extreme delay**: mandatory receipt-time revocation, clock-skew tolerance (`timestamp_ms = 0` permitted `#5808 D1`), and idempotent re-import | **Shipped (bundle + QR)** (`idbundle.rs`, `qr.rs`, `sneakernet-bundle` in `registry.json`; multi-QR fountain chunking not yet built) |

### 2.2 Concrete Asymmetric & Mixed-Path Scenarios

Asymmetric paths are NOT an edge case — they solve real connectivity, privacy, and UX constraints where forward and return media have fundamentally different properties:

```mermaid
sequenceDiagram
    participant Agent as Player / Agent (Sender)
    participant SendC as Send Carrier (Email / Tor / REST / IRC)
    participant Core as ID World / Graph Node (Admission Gate)
    participant RecvC as Receive Carrier (SSE / Gemini / Iroh / QR)

    Agent->>Agent: Build CanonicalEnvelopeV1 (action + cap_chain + reply_route + journal_ref) and sign Ed25519
    Agent->>SendC: Transmit wire-encoded envelope (ASCII-armored Email, Tor POST, REST, or IRC)
    SendC->>Core: Deliver untrusted carrier bytes after arbitrary delay Δt
    Core->>Core: Decode exact postcard bytes and verify Ed25519 sig + capability attenuation chain
    Core->>Core: Enforce receipt-time revocation, expiry, replay cache, min_carrier floor, and reply_route ownership
    Core->>Core: Apply world action and append linked Track B journal entry
    Core->>RecvC: Emit signed Receipt / State Delta to verified reply_route
    RecvC-->>Agent: Observe updated world state (Gemini capsule, SSE feed, or QR/Iroh sync)
```

**Three Concrete Worked Asymmetric Scenarios:**
1. **Email / Tor / REST Write → RSS / SSE / Gemini / Iroh-Relay / QR Read:**
   - A player in a high-censorship or intermittent-connectivity environment submits a signed chess move (`CanonicalEnvelopeV1`, ~280 bytes base64-armored) via SMTP Email or Tor v3 HTTP POST (`reply_route = { adapter: "gemini-capsule", address: "gemini://chess.example/game/42" }` or `{ adapter: "https-sse", address: "/id/session/42/stream" }`).
   - At receipt time, the world node ignores SMTP `From:` and Tor exit metadata entirely, verifies the inner Ed25519 signature and attenuated `world.move` capability against `revoked_set(t_receipt)`, checks `prev_entry_hash` against the game's Track B journal head, commits the move, and publishes the updated board view to Gemini (`20 text/gemini`), SSE, and the iroh gossip topic simultaneously.
2. **IRC / Zulip / Matrix Command → Rich HTML (`roc-html`) or Gemini (`roc-gemini`) Graph Inspection:**
   - A user in `#ops` on IRC or Zulip triggers a read/query command via a proxy bot (`shape: proxy`, `scope_ceiling: "read"` or explicitly signed out-of-band token for writes). Because IRC (`512 B` RFC 2812 limit) and chat windows cannot display a 200-node D5 Obsidian graph, the world emits a concise text summary plus a capability-scoped `id://` / `https://` / `gemini://` view link (carrying an attenuated, short-TTL read capability) back to the chat channel, letting the user inspect the full interactive graph in `roc-html` or `roc-gemini`.
3. **Offline USB / QR `IDBUNDLE/1` Forward Leg → Online Iroh QUIC / HTTPS Return Receipt:**
   - An air-gapped authoring station signs a batch of graph revisions and packs them into `IDBUNDLE/1` (BLAKE3 manifest + entries, `id-core/src/idbundle.rs`). A courier carries the USB stick or scans animated QR chunks into an online gateway. The gateway verifies every signature and receipt-time revocation list, ingests the entries idempotently into the graph, and publishes a signed `Receipt` (`IDEA-0016`) back onto the author's iroh relay mailbox (or prints a compact confirmation QR!).

**Critical Security Rule for Asymmetric Reply Routes (Anti-Reflection & Non-Downgrade):**
- **Reply-Route Ownership / Amplification Defense:** If an unauthenticated or untrusted envelope could specify an arbitrary third-party `reply_route` (e.g., an Email address or HTTP webhook URL), an attacker could abuse ID hubs as **reflection/amplification DDoS cannons**! Therefore:
  1. Unsolicited `reply_route` destinations on *push* carriers (Email, HTTP webhook, SMS, chat bot DM) MUST either be **pre-registered/verified** for `issuer_pubkey` (challenge-confirmed ownership) OR be **pull/passive** endpoints (Gemini URL, RSS/Atom feed, iroh topic, SSE session ID bound to the caller).
  2. **Non-Downgrade Floor (`multi_transport.rs:108-147`):** Both `send_carrier` AND `reply_route.adapter` MUST satisfy `carrier.security_tier() >= policy.min_carrier.security_tier()`. If a confidential world requires `security_tier >= 2` (TLS/TOFU or E2E), setting `reply_route` to plaintext Gopher (`tier 0`) or unencrypted Telnet (`tier 0`) MUST fail closed with `TransportError::CarrierDowngrade` — unless the payload itself is end-to-end encrypted (`#5808 D4` flag bit 1 `encrypted`) to `recipient`'s public key, in which case the effective confidentiality tier of the ciphertext envelope rises to `tier 3` while carrier metadata leakage remains honestly declared!

### 2.3 Proof of Wire-Invariant Semantics: The Canonical Transport-Independent Envelope (`ID-ENV/1`)

To guarantee that **a capability token, an attenuated delegation, a world action, and a Track B journal entry mean the exact same thing on every single wire**, ID must cleanly separate **Carrier Framing** (wire-specific) from **Semantic Envelope** (wire-invariant, deterministic postcard bytes building directly on `#5808` Postcard Wire Schema v1).

#### Layering Contract (`ID-ENV/1` over `#5808` Postcard Wire Schema v1)

- **Layer 1 — Carrier Framing (Per-Transport, Disposable):**
  - *Stream carriers* (iroh QUIC stream, TCP/TLS, SSH exec, Unix socket): `u32 BE length || frame_bytes` (`id-core/src/frames.rs:44-53`, `<= 1 MiB`).
  - *Message/Datagram carriers* (WSS binary, QUIC datagram, Noise `<= 65,519 B`, Veilid `<= 32,768 B`, MQTT v5 publish): 1 frame per carrier message, or `#5810` checked-chunk fragmentation (`chunk_id`, `index`, `total`, `blake3_whole`) reassembled *before* Layer 2 decode (`#5808 D4` bit 2 `fragmented` provenance flag).
  - *Text / Constrained / Document carriers* (Email MIME/ASCII armor, HTTP JSON/SSE, ActivityPub attachment, IRCv3 tag/chunk, QR code): standard Base64url (`RFC 4648 §5`, no padding) or `IDBUNDLE/1` entry wrapping the exact same Layer 2 bytes — **never re-serialized to JSON before signature verification!**
- **Layer 2 — `#5808` Outer Routing Frame (`doc/2026-11-16_decision_id5808_postcard_wire_schema_v1.md` D1–D5):**
  - Exact 11 positional postcard fields: `(major=1, minor, kind, flags, sender: [u8; 32], recipient: Option<[u8; 32]>, stream_id, sequence, timestamp_ms, extensions: Vec<(u16, Vec<u8>)>, payload: Vec<u8>)`.
  - Use `#5808 D1` assigned TLV extensions (`0x0001..0x7FFF`) for carrier-visible routing metadata that relays need without decrypting `payload`:
    - `0x0010`: `ReplyRouteV1` (adapter name, opaque target address, expected min security tier, optional response correlation token — maps natively to MQTT v5 `Response Topic` + `Correlation Data`!).
    - `0x0011`: `HopTraceV1` (bounded loop-prevention hop counter & relay attestation, aligned with `b22_loop_inform.rs`).
- **Layer 3 — Canonical Semantic Payload (`CanonicalEnvelopeV1`, inside `payload`, optionally E2E-encrypted when `flags & 0x02 != 0`):**

| Field | Wire Type (Deterministic Postcard) | Invariant Role |
|---|---|---|
| `env_version` | `u16` (`= 1`) | Semantic envelope major version; pinned by golden test vectors (`#5808 D6`). |
| `envelope_id` | `[u8; 16]` | CSPRNG unique ID (`id-sync/src/envelope.rs:102-109`); global deduplication & replay key. |
| `issuer_pubkey` | `[u8; 32]` | Ed25519 verifying key of originator; **MUST equal signer** (`envelope.rs:95-101`). |
| `audience` | `AudienceId` (`WorldId([u8;32]) \| NodeId([u8;32]) \| GraphNamespace(String)`) | Prevents cross-world / cross-node replay (`envelope.rs:35`). |
| `reply_route_hash` | `Option<[u8; 32]>` | BLAKE3 hash binding the outer TLV `0x0010` `ReplyRouteV1` into the signature so relays/proxies cannot tamper with or hijack the return path! |
| `capability_proof` | `CapabilityChainV1` | Root capability ID + ordered delegation links `[(delegator_pub, scope_subset, exp_ms, sig)]` (compatible with `id-caps`, UCAN/Willow/OCapN proofs from Track C). |
| `body_kind` | `enum { WorldAction, JournalAppend, CapDelegate, CapRevoke, SyncRange, ReceiptAck }` | Append-only semantic discriminator. |
| `journal_link` | `Option<JournalLinkV1 { start_id: [u8;32], prev_hash: [u8;32], seq: u64 }>` | Cryptographically chains Track B graph journals (`IDEA-0449`), eliminating predecessor-claim forgery across unordered carriers! |
| `not_before_ms` / `expires_at_ms` | `u64` / `u64` (`0` = unbounded only for immutable archive sync) | Bounds validity window for store-and-forward carriers. |
| `replay_nonce` | `u64` (monotonic per `(issuer, audience)` or `0` when `journal_link.seq` enforces strict order) | Deterministic replay rejection without requiring synchronized wall clocks. |
| `payload_bytes` | `Vec<u8>` (or `BlobRef { blake3: [u8;32], len: u64 }`) | Exact action/entry bytes (or content-addressed Track B blob hash `IDEA-0450` when payload exceeds carrier MTU!). |
| `signature` | `[u8; 64]` | Ed25519 signature over `BLAKE3(b"id.env.v1\0" || deterministic_postcard(fields 1..11))`. |

#### Formal Proof Sketch of the 5 Wire-Invariance Properties

1. **Theorem 1 — Wire-Independent Cryptographic Verification:** Because `verify(env)` consumes *strictly* the deterministic minimal-varint postcard bytes of Layer 3 (`#5808 D3`: exact decode, zero trailing bytes, canonical minimal varints) and verifies Ed25519 against `issuer_pubkey` and the delegation chain in `capability_proof`, **no transport metadata** (TLS SNI, client IP, HTTP `Host:`, SMTP `From:`, IRC nick, Slack user ID, Tor `.onion` circuit) can alter verification outcome. Any carrier that transports the bit-exact Layer 3 bytes (directly or via Base64url/`IDBUNDLE`) yields an identical `Ok(VerifiedEnvelope)` or `Err(VerifyFailure)`.
2. **Theorem 2 — Monotonic Capability Attenuation Across Heterogeneous Wires:** Each delegation link $L_i$ in `capability_proof` signs `scope_i` with `delegator_{i-1}`'s key and verifies `scope_i ⊆ scope_{i-1}` and `exp_i <= exp_{i-1}`. Neither an intermediate relay (`shape: transport`) nor a chat/HTTP proxy (`shape: proxy`) possesses the delegator's private key; therefore, attenuation is strictly monotonic across every hop and carrier translation boundary. Furthermore, binding `reply_route_hash` inside `signature` prevents a MitM relay or proxy from redirecting confidential responses to an attacker-controlled address.
3. **Theorem 3 — Store-and-Forward Receipt-Time Revocation Safety:** Let $t_{\text{send}}$ be emission time and $t_{\text{receipt}} = t_{\text{send}} + \Delta t$ be admission time (with $\Delta t \in [1\text{ ms}, \text{weeks}]$ for Email/QR/sneakernet). The admission gate evaluates `cap_id ∉ revoked_set(t_receipt)` for EVERY link in `capability_proof` AND `not_before_ms <= t_receipt <= expires_at_ms` (generalizing `multi_transport.rs:171-192`). Hence a capability revoked while an Email or USB bundle was in flight is deterministically rejected on arrival, identically to an online QUIC request.
4. **Theorem 4 — Idempotence Under At-Least-Once / Duplicated Carriers:** Carriers such as SMTP, MQTT QoS 1, ActivityPub retries, HTTP retries, and repeated USB/QR scans may deliver the identical `CanonicalEnvelopeV1` $k \ge 1$ times. Because `(issuer_pubkey, audience, envelope_id)` (and `(start_id, seq, prev_hash)` for journals) is uniquely committed in the admission replay/journal index, deliveries $2 \dots k$ deterministically return `AcceptedDuplicate` (or HTTP `200 OK` `"repeated"` per `sessions.rs:792`) with zero duplicate state transitions, while a conflicting payload reusing the same `(start_id, seq)` or `envelope_id` is rejected as an equivocation/conflict (`409 Conflict` + `#2036`/B07 conflict evidence).
5. **Theorem 5 — Causal & Journal Equivalence Across Unordered Carriers:** For any sequence of Track B journal entries $E_0, E_1, \dots, E_n$ arriving in any permutation over unordered carriers (UDP datagrams, multi-hop gossip, parallel Emails, split sneakernet bundles), each $E_k$ commits `journal_link.prev_hash = BLAKE3(E_{k-1})` and `seq = k` under an authorized writer capability. Unresolved predecessors buffer cleanly in a bounded waiting queue (`IDEA-0206` / `#3797`) until $E_{k-1}$ arrives; upon arrival, reconstruction yields the exact same hash chain and state projection (`IDEA-0006` *Reconstruction is admission*, `IDEA-0211` *Route-pair parity oracle*).

---

## 3. Quantitative Latency Honesty & Budgets (`IDEA-0454`)

Honest transport guidance requires separating **measured repo baselines**, **exact protocol/queuing calculations**, and **internet-wide projections (`[Speculation]`)**.

### 3.1 Verified Repo Baselines vs Calculated Budgets

**Measured Baselines on `main` (`pkgs/id/book/research/scale.md:11-32`, `research-measurement.md`):**
- Reference host: Ryzen 7 7840U (16 threads, 123 GB RAM, NixOS).
- Fixed-state Territory WASM guest render (`world_bench.rs:2537`): median view render **`128–145 µs`** (`958,616` fuel) and layout **`126–148 µs`** (`958,683` fuel) across `10k`–`1M` applied events — proving that **WASM frame rendering (~0.15 ms) is 100×–300× faster than WAN network RTTs (`20–80 ms`)**; for single/small worlds, the **transport wire and framing dominate latency**, not guest execution!
- Process memory scaling (`scale.md:23-30`): `1,101` worlds = `28.56 MiB` RSS (`11.35 KiB` idle / `93.59 KiB` active increment per world); `11,001` worlds = `197.90 MiB` RSS (`100k` events / `256` members hot world = `20.25 MiB` incremental RSS).
- Current hard hub ceilings tracked on GitHub: `#15056` (`256` open-worlds hub cap), `#16266` (closed `COMPLETED` `2026-11-30`; `1,024`-session cap already fixed in `world_bench`, with remaining scale work on `#15056` and `#13088`).

### 3.2 Master Quantitative Latency & Bandwidth Budget Table (Per Transport Class)

> **Methodology Note:** Connection-setup RTT counts and per-message wire framing bytes are exact values derived from RFCs (`RFC 9000`, `RFC 8446`, `RFC 9110`, `RFC 6455`, `RFC 4251–4254`, `#5808`). Steady-state WAN p50/p95/p99 latencies (assuming a baseline `40 ms` cross-region WAN RTT and `1 ms` LAN RTT) and single-hub concurrent user cliffs (assuming a 16-core `id serve` node after lifting `#16266`'s historical `1,024`-session soft cap (closed; remaining hub limits on `#15056` / `#13088`)) are explicitly tagged **`[Speculation]`** pending execution of the §3.5 benchmark harness.

| Transport Class | Conn Setup RTTs (Exact Protocol Math) | Steady-State Message Latency (LAN / WAN `40 ms` RTT) `[Speculation]` | Effective Update Ceiling (Hz) | Per-Message Wire Overhead (Exact Framing Bytes) | Push vs Polling Tax | Single-Hub Concurrent Users Before Cliff (`16c` Node) `[Speculation]` |
|---|---|---|---|---|---|---|
| **Iroh QUIC Direct (Datagrams)** | **1 RTT** (0-RTT on resume, RFC 9000 + TLS 1.3) | LAN: `0.5 / 1.5 / 3 ms` · WAN: `22 / 40 / 55 ms` (p50/p95/p99, immune to TCP HOL!) | **60–120 Hz** | `~28 B` QUIC short hdr + 16 B AEAD + `46 B` `#5808` env = **`~74 B`** | Native bidirectional push (0 polling) | `5,000–15,000` peers (UDP socket/crypto CPU cliff; historical `1,024` cap `#16266` closed; remaining hub limits `#15056`/`#13088`) |
| **Iroh QUIC Direct (Streams)** | **1 RTT** (0-RTT resume) | LAN: `0.6 / 2 / 4 ms` · WAN: `22 / 55 / 110 ms` (1% loss causes per-stream retransmit) | **30–60 Hz** | `~28 B` QUIC + `4 B` BE len + `46 B` `#5808` env = **`~78 B`** | Native bidirectional multiplexed streams | `5,000–15,000` peers (historical `1,024` cap `#16266` closed; remaining hub limits `#15056`/`#13088`) |
| **Iroh Relay / Serve-Proxy (`#14918`)** | **2–3 RTT** (TCP + TLS 1.3 [+ CONNECT/WS]) | WAN (via regional relay +15 ms): `35 / 80 / 160 ms` | **15–30 Hz** | `17 B` serve-proxy hdr (`4B len + 1B type + 4B sid + 8B seq`, `serve_proxy.rs:14`) + `#5808` env = **`~63 B`** (+ TLS/TCP) | Bidirectional multiplexed push | `3,000–10,000` per broker leg (bandwidth/TLS cliff; 5-min replay RAM = `~128 KiB–1 MiB/session`) |
| **WebSocket Binary (`id.v1` / Postcard)** | **3 RTT** (TCP 1 + TLS 1.3 1 + HTTP Upgrade 1) | LAN: `0.8 / 2 / 5 ms` · WAN: `22 / 60 / 140 ms` (TCP HOL stall under loss) | **20–60 Hz** (clean WAN) | `2–6 B` RFC 6455 hdr (+4 B client mask) + `4 B` len + `46 B` `#5808` env = **`52–60 B`** | Native bidirectional push (0 HTTP parse) | `5,000–20,000` idle/moderate; `~2,000–5,000` at `20 Hz` active fan-out |
| **WebSocket Text (JSON)** | **3 RTT** | LAN: `1.0 / 3 / 7 ms` · WAN: `23 / 65 / 150 ms` | **10–30 Hz** | `2–6 B` WS hdr + `~250–400 B` JSON envelope/keys (`~2.5–3.5×` larger than postcard) | Native bidirectional push | `1,500–4,000` at `20 Hz` (JSON serde CPU + `~3×` wire bytes vs binary) |
| **HTTP/2 SSE (Down) + POST (Up)** | **2 RTT** (TCP + TLS 1.3 + ALPN `h2`) | LAN: `1.2 / 4 / 8 ms` · WAN: `25 / 70 / 160 ms` | **5–20 Hz** (read-heavy) | Down: `~45 B` SSE (`id:` + `event:` + `data:`); Up: `~60 B` HPACK H2 headers | Server push down (0 GET poll tax); POST req/s tax up | `3,000–10,000` SSE listeners; uplink cliff ~`2,000–4,000` at `10 Hz` POSTs |
| **HTTP/1.1 REST Polling (Keep-Alive)** | **2 RTT** initial (+2 RTT every req if no keep-alive!) | WAN (20 Hz sequential poll): **`p50 = 110 ms`**, `p95 = 170 ms`, `p99 = 240 ms`! | **0.2–2 Hz** practical (`>= 20 Hz` breaks scale!) | **`~850 B`** HTTP/1.1 req+resp headers (`~500 B` req + `~350 B` resp) per poll/action | **Severe polling tax** (`20–120 req/s` per real-time agent!) | `5,000+` at `0.5 Hz` turn-based; **cliff at `~500–1,200` agents at `20 Hz`** (`30k–40k req/s`!) |
| **GraphQL over HTTP (`POST`)** | **2 RTT** (HTTP/2 keep-alive) | WAN: `45 / 95 / 180 ms` (incl. AST parse + depth/cost validation) | **0.5–5 Hz** (queries); use `graphql-sse`/`ws` for live | `~80 B` H2 headers + `~150–600 B` query text (or `~64 B` persisted hash) | Request/response (polling tax if abused; upgrade to SSE/WS) | `2,000–8,000` persisted queries; **DoS cliff without §1.5 AST cost caps!** |
| **SSH (`russh`, PTY / Exec Frames)** | **3–4 RTT** (TCP + SSH KEX + Ed25519 userauth) | LAN: `1 / 3 / 6 ms` · WAN: `25 / 70 / 150 ms` | **10–30 Hz** | `~36–52 B` SSH packet padding + MAC + `4 B` frame len | Native bidirectional multiplexed channels | `1,000–4,000` per node (per-session crypto + PTY/ANSI lowering CPU) |
| **MQTT v5.0 (TLS Brokered)** | **3 RTT** (TCP + TLS 1.3 + `CONNECT`/`CONNACK`) | WAN (via broker): `30 / 85 / 180 ms` (QoS 0); `70 / 160 / 320 ms` (QoS 1 PUBACK) | **1–20 Hz** (ESP32 capped at `1 Hz`, `device_bridge.rs:38`) | `2–5 B` fixed hdr + topic length + v5 properties (`~25–80 B`) | Native pub/sub push; zero poll tax | `10,000–100,000` IoT devices per broker (external broker offloads hub!) |
| **MCP (`stdio` / Streamable HTTP)** | `0 RTT` (`stdio`) / **2 RTT** (HTTP) | Local `stdio`: `0.2–2 ms` · WAN HTTP: `45 / 100 / 200 ms` | **0.5–10 Hz** (LLM think time usually `0.5–10 s` dominates!) | `~120–250 B` JSON-RPC 2.0 wrapper + tool schema args | Request/response + optional SSE server notifications | `1,000–5,000` concurrent tool sessions (usually LLM-bound, not wire-bound) |
| **Gemini (`gemini://`, TLS 1.2+)** | **2 RTT** *per request* (1 RTT with TLS 1.3 resumption) | WAN: `80–120 ms` per page/action (new TLS conn each navigation) | **0.2–1 Hz** (turn-based / browse) | Request `<= 1,024 B`; response `~20 B` status line (`20 text/gemini\r\n`) | Strictly pull (no push) | `2,000–5,000` req/s (TLS handshake CPU bound without resumption) |
| **Gopher / Telnet (Plaintext)** | **1 RTT** (TCP SYN/ACK; Gopher closes per req) | LAN: `0.5–2 ms` · Overlay WAN: `22–60 ms` | Gopher: browse only · Telnet: `10–30 Hz` | Gopher: selector + `\r\n`; Telnet: raw bytes (`0xFF` doubled) | Gopher: pull read-only; Telnet: interactive push | `5,000+` on loopback/overlay (prohibited on untrusted WAN `#13929 Q4`) |
| **Tor Onion Service v3** | **~6–12 RTT** circuit build (`1.5–8 s` cold!) | Steady stream: **`p50 = 350–600 ms`**, `p95 = 1.2–2.5 s`, `p99 = 4–10 s` | **0.2–2 Hz** (turn-based / async sync) | `514 B` fixed cells (`498 B` relay payload -> ~3.2% cell overhead + padding) | Bidirectional over circuit (high jitter) | `500–2,000` concurrent circuits per onion service (onion-balance scales out) |
| **Veilid Private Routes** | **~4–8 RTT** route setup (`0.5–3 s`) | Steady `AppCall`: **`p50 = 250–500 ms`**, `p95 = 1–2 s` | **0.5–2 Hz** (`32 KiB` msg cap) | Cap'n Proto RPC envelope + onion routing encryption overhead | Bidirectional `AppMessage` / `AppCall` | `1,000–3,000` active routes per node |
| **IRC / Chat Bot Proxies** | **2–3 RTT** + server registration/OAuth | WAN: **`p50 = 200–800 ms`**, `p95 = 1.5–3 s` (platform rate limits!) | **0.2–1 Hz** (anti-flood capped!) | IRC `512 B` line (+4–8 KiB IRCv3 tags); HTTP/WS JSON for chat bots | Push via WS/Event Queue; strict rate ceilings | Bounded by upstream platform rate limits (typically `1–50 msg/s` per bot!) |
| **ActivityPub / Email (SMTP/IMAP)** | Async multi-hop | **`p50 = 2–30 s`**, `p95 = 1–5 min`, `p99 = hours` (greylisting/retries) | **0.001–0.1 Hz** (async correspondence) | Email: `~1–3 KiB` RFC 5322 headers + `+33%` Base64; AP: `~500 B–2 KiB` JSON-LD | Store-and-forward push (SMTP/Inbox) + IMAP IDLE/poll | Virtually unbounded asynchronous users (queue/disk-bound, not RAM-bound) |
| **Physical Media (`IDBUNDLE/1`, QR)** | Human / courier transit | **Seconds (QR scan) to days (USB/mail)** | Batch sync | `IDBUNDLE/1` JSON manifest (~`200 B` + `~110 B`/entry); QR `~1.2 KiB`/frame | Offline batch; zero network required | Unbounded offline population; import CPU bound (`BLAKE3` + Ed25519 verify) |

### 3.3 Worked Quantitative Scenario (`PROMPT.md` §Track E): REST-Only Agent Playing Turn-Based vs Real-Time Games

Consider an external AI agent or scriptable bot that speaks **only HTTP/1.1 REST** (`GET` state, `POST` input) playing against humans on an ID hub over a realistic **`40 ms` WAN RTT** (`20 ms` one-way), scaled to **`1,000` concurrent active agents**:

#### Case A — Turn-Based Game (Chess, Checkers, Poker, Tic-Tac-Toe)
- **Workload:** Average turn cadence `2 s – 60 s` (human) or `100 ms – 5 s` (AI); state snapshot ~`250 B` JSON; agent polls at `0.5 Hz` (`2 s` interval) or `1.0 Hz` (`1 s` interval), or uses HTTP long-poll (`25 s` hold, `wss_https.rs:71`).
- **Reaction Latency:** `0.5 × T_poll + 1.0 × RTT` = `540 ms` (`1 Hz` poll) or `40 ms` (long-poll) — imperceptible compared to human turn times.
- **Exact Server Load (`1,000` concurrent REST-only agents):**
  - At `0.5 Hz`: **`500 req/s`**, **`0.55 MB/s` (`4.40 Mbps`)** total wire traffic (`1,100 B/req` incl. `850 B` HTTP/1.1 headers + `250 B` JSON).
  - At `1.0 Hz`: **`1,000 req/s`**, **`1.10 MB/s` (`8.80 Mbps`)**.
- **Verdict:** **REST-only is trivial, clean, and fully scalable** for turn-based worlds. Adding `ETag` / `If-None-Match` (`304 Not Modified`, RFC 9110 §13.1.2) and fixing `POST /id/session/{id}` + `GET /id/session/{id}/stream` makes turn-based REST agents first-class citizens.

#### Case B — Real-Time Action Game (Asteroids, Space Invaders, Pacifism — `20 Hz` & `60 Hz` Multiplayer)
Suppose the world ticks at **`20 Hz` (`50.0 ms` frame)** or **`60 Hz` (`16.67 ms` frame)**, emitting a `400 B` JSON state delta (or `100 B` binary postcard delta) per tick, while agents submit active control inputs at `10 Hz` (typical arcade play) up to `20–60 Hz` (every tick).

1. **The Sequential Polling Latency Wall (Exact Queuing Math):**
   - When a server emits state $S_k$ at $t=0$, a REST-only agent running a simple sequential poll loop (`GET -> process -> sleep(T_poll)`) experiences an effective poll period of **$P_{\text{eff}} = T_{\text{poll}} + \text{RTT}$** (NOT $T_{\text{poll}}$!), giving a mean state-to-server-input reaction latency (even with **`0 ms` agent think time**!) of:
     $$L_{p50,\text{seq}} = \frac{T_{\text{poll}} + \text{RTT}}{2} + 0.5\,\text{RTT}_{\text{resp}} + 0.5\,\text{RTT}_{\text{post}} + \frac{T_{\text{tick}}}{2} = 1.5\,\text{RTT} + 0.5\,T_{\text{poll}} + 0.5\,T_{\text{tick}}$$
   - At `40 ms` WAN RTT and `20 Hz` (`T_tick = T_poll = 50 ms`):
     - **REST sequential loop (keep-alive):** **`p50 = 110.0 ms`** (`2.2` full frames behind before agent compute even starts; effective poll period `90.0 ms`, dropping 44% of ticks!).
     - **REST fixed-rate overlapping timer (keep-alive):** **`p50 = 90.0 ms`** (requires concurrent in-flight HTTP requests and client-side reorder handling!).
     - **REST without HTTP keep-alive (fresh TCP + TLS 1.3 = `+2 RTT` per GET & POST):** **`p50 = 270.0 ms`** (completely unplayable!).
     - **SSE + POST / WebSocket / QUIC (0% loss, zero poll wait):** **`p50 = 65.0 ms`** (`RTT + 0.5 × T_tick`) — saving `45 ms` (`41%`) immediately and delivering 100% of ticks!
   - At `40 ms` WAN RTT and **`60 Hz` (`16.67 ms` tick):**
     - A sequential REST poller with `0 ms` sleep can physically issue at most $1000 / 40 = \mathbf{25\text{ GET/s}}$ — **mathematically unable to observe `60 Hz` ticks** without maintaining $\lceil 40 / 16.67 \rceil = \mathbf{3}$ concurrent pipelined GET requests per agent!
2. **Exact Bandwidth & Request Amplification (`1,000` Concurrent Agents — Verified Python Calculations):**

| Transport Mode (`1,000` Concurrent Agents) | HTTP Req/s on Hub | Wire Bandwidth (`20 Hz` Down + `10 Hz` Up) | Wire Bandwidth (`60 Hz` Down + `10 Hz` Up) | Bandwidth vs REST-Poll (`20 Hz`) | Key Architectural Bottleneck |
|---|---:|---:|---:|---:|---|
| **HTTP/1.1 REST Poll (Symmetric `Hz` GET + `Hz` POST)** | `40,000` (`20 Hz`) / `120,000` (`60 Hz`) | **`50.00 MB/s` (`400.0 Mbps`)** | **`150.00 MB/s` (`1,200.0 Mbps`)** | `1.33×` (worst case) | **68.0% pure HTTP/1.1 header tax** (`850 B` hdr / `1,250 B` total); saturates single-node Axum/JSON CPU cliff `[Speculation]` |
| **HTTP/1.1 REST Poll (`Hz` GET + `10 Hz` POST)** | `30,000` (`20 Hz`) / `70,000` (`60 Hz`) | **`37.50 MB/s` (`300.0 Mbps`)** | **`87.50 MB/s` (`700.0 Mbps`)** | **`1.00×` (baseline)** | **68.0% header tax** + sequential poll-period cliff at `60 Hz` |
| **SSE Push (`Hz` Down) + HTTP/2 POST (`10 Hz` Up)** | `10,000` POST/s (`0` GET/s!) | **`10.70 MB/s` (`85.6 Mbps`)** | **`28.50 MB/s` (`228.0 Mbps`)** | **`3.5×` lower** | Eliminates all GET polling & poll wait; works through restrictive corporate proxies |
| **WebSocket JSON (`Hz` Down + `10 Hz` Up)** | **`0` req/s** | **`9.38 MB/s` (`75.0 Mbps`)** | **`25.62 MB/s` (`205.0 Mbps`)** | **`4.0×` lower** | Zero HTTP parse; still pays JSON key verbosity + TCP HOL under loss |
| **WebSocket Binary (`id.v1` + `#5808` Postcard Delta)** | **`0` req/s** | **`3.92 MB/s` (`31.4 Mbps`)** | **`10.16 MB/s` (`81.3 Mbps`)** | **`9.6×` lower** (`12.8×` vs symm. REST!) | Compact binary (`156 B` down / `80 B` up); TCP HOL jitter under `> 0.5%` packet loss |
| **Iroh QUIC Datagrams (`#5808` Postcard Delta)** | **`0` req/s** | **`4.46 MB/s` (`35.7 Mbps`)** | **`11.42 MB/s` (`91.4 Mbps`)** | **`8.4×` lower** | **Zero TCP head-of-line blocking** under loss (`1–2%` loss drops 1 stale tick instead of stalling all ticks by `40–80 ms`!) + direct P2P with zero hub relay! |

3. **Concrete Upgrade Triggers (Normative Platform Guidance):**
   - **Stay on REST (`GET` + `ETag`/`304` or Long-Poll + `POST`):** Update rate `<= 1 Hz`, turn-based or human-paced, tolerated reaction `p95 >= 1,000 ms`.
   - **Upgrade to SSE (`text/event-stream` + `Last-Event-ID`) + HTTP/2 `POST`:** Update rate `1–10 Hz` (live queries, spectators, reactive dashboards, slower real-time worlds) OR behind WS-blocking corporate proxies; cuts hub request count by `67–90%` and eliminates poll-wait latency.
   - **Upgrade to WebSocket Binary (`Sec-WebSocket-Protocol: id.v1` + `#5808` postcard):** Bidirectional `5–30 Hz` action games, collaborative editors, or `> 100` concurrent agents per hub where browser compatibility is required; cuts bandwidth `~10×` vs REST polling.
   - **Upgrade to Iroh QUIC (Datagrams + Multiplexed Streams):** `30–60+ Hz` real-time simulations, lossy mobile/WAN links (`> 0.5%` loss), or direct P2P friend hosting with zero central server in the path.

### 3.4 Machine-Readable Platform Guidance in `app.toml` (Track D Pre-Flight Integration)

Extend `pkgs/id/apps/<app>/app.toml` (discovered by `id-cli/src/app_manifest.rs`) with an additive `[platforms.transport]` contract so both **app authors choose knowingly** and **Track D client pre-flight (`IDEA-0447`) warns agents before joining**:

```toml
[platforms.transport]
latency_class = "real-time"          # "store-and-forward" | "turn-based" | "interactive" | "real-time"
target_tick_hz = 30                  # 0 for event-driven / turn-based
max_comfortable_rtt_ms = 80          # p95 reaction budget before degraded UX warning
min_carrier_tier = 2                 # 0=plaintext, 1=signed-offline, 2=tls/tofu, 3=e2e-mutual
supports_asymmetric = false          # true for turn-based/social/knowledge worlds
preferred_carriers = ["iroh-quic", "ws-binary-id-v1", "https-sse"]
degraded_carriers = ["https-rest-poll"]
degraded_warning = "World ticks at 30 Hz; REST polling incurs >=90 ms lag and 30 req/s. Upgrade to SSE (/id/session/{id}/stream) or WS id.v1."
```

When a REST-only agent queries `GET /v1/apps/{app}/manifest` (or pre-flight negotiates with `client.transports = ["https-rest-poll"]`), the host returns an honest structured advisory (`suitability: "degraded"`, `recommended_upgrade: "https-sse" | "ws-binary-id-v1"`, `estimated_poll_rps_cap: 5`) — and enforces per-client REST polling rate caps so a single misbehaving REST poller cannot starve real-time WebSocket/QUIC participants!

### 3.5 Concrete Latency & Throughput Measurement Harness Plan ("Benchmarks or It Didn't Happen")

Because every internet-wide p95/p99 and single-node saturation figure in §3.2 is currently `[Speculation]`, Track E prescribes a concrete, deterministic measurement harness integrated with `#5685` (DoS & benchmark CI tiering) and `#13088` (100× feasibility):

1. **Harness Binary & Crate Location:** `pkgs/id/benches/transport_latency_bench.rs` (running against a real local `id serve --web --world-ssh-port ...` instance hosting two canonical conformance apps: `chess` [turn-based] and `asteroids` [20 Hz & 60 Hz real-time]).
2. **Controlled Network Profiles (Linux `tc qdisc add dev lo root netem` in an isolated network namespace):**
   - `LAN`: `0.5 ms` RTT, `0%` loss.
   - `WAN-Clean`: `40 ms` RTT (`±3 ms` normal jitter), `0%` loss.
   - `WAN-Lossy-Mobile`: `60 ms` RTT (`±15 ms` jitter), `2%` random packet loss (explicitly exposes TCP/WS/SSE head-of-line blocking vs Iroh QUIC datagrams!).
   - `Relay-Hop`: `65 ms` RTT via local `iroh-relay` / `#14918` serve-proxy broker leg.
   - `Tor-Emulated`: `450 ms` RTT (`±150 ms` Pareto jitter), `0.2%` loss.
3. **Swept Matrix & Metrics (HDR Histogram, 60 s steady-state after 10 s warmup):**
   - **Carriers tested side-by-side:** (a) HTTP/1.1 REST sequential poll, (b) HTTP/2 SSE + POST, (c) WS JSON text, (d) WS Binary `#5808` postcard, (e) SSH exec frames, (f) Iroh QUIC streams, (g) Iroh QUIC datagrams, (h) Iroh relay.
   - **Concurrency tiers:** `1`, `10`, `100`, `500`, `1,000` (and `3,200` stress target per `scale.md:45` building past `#16266`'s closed `1,024` harness cap toward `#15056` / `#13088`!).
   - **Recorded artifacts (JSON + Markdown table committed to `pkgs/id/book/research/evidence/`):** Connection setup time, end-to-end reaction latency (`p50`, `p95`, `p99`, `p99.9`), effective observed tick rate (`Hz`), wire bytes/sec (`rx` + `tx` measured at `veth` interface), `id serve` CPU% and RSS MiB, dropped/lagged frame counts, and exact concurrency threshold where `p99 > 2 × target_tick_ms` (the empirical cliff!).

---

## 4. Heavy-Use Scale + Local-First P2P Invariant (`PROMPT.md` §0)

Every Track E architectural recommendation satisfies BOTH halves of `PROMPT.md` §0 without forking protocols or forcing central infrastructure (`IDEA-0021` *Peer/hosted equivalence*, `IDEA-0212` *Self-hosted tier differs by adapters, not protocol*):

| Dimension | **(a) Local-First P2P (Zero Central Infrastructure)** | **(b) Heavy-Use Scale (Hundreds–Thousands Concurrent Users, TB Data, Heavy Bandwidth)** |
|---|---|---|
| **Default Wire & Hosting Shape** | User runs `id serve` on a laptop and sends a friend an iroh node ticket (`IDEA-0455`). Both speak direct **Iroh QUIC** (1-RTT, `11.4 MB/s` ceiling even at 1,000× `60 Hz`!) or local loopback HTTP/SSH/Gemini/Telnet — **zero broker, zero cloud DB, zero relay in the path**. Offline peers exchange `IDBUNDLE/1` via USB/QR. | Same `CanonicalEnvelopeV1` (`ID-ENV/1`) scales out behind stateless edge HTTP/REST/SSE/GraphQL frontends (`axum` / Cloudflare Workers `hosted-worker/`), ciphertext-only `#14918` serve-proxy brokers, external MQTT v5 brokers (for 10k–100k IoT devices), and Track B log spines (NATS/Redpanda) feeding stateful sharded world hosts (`IDEA-0034`). |
| **Protocol Surface Modularity** | Minimal single binary compiles with `--no-default-features` or `--features web,ssh`; **GraphQL (`id-graphql`), MQTT (`rumqttc`), Tor (`arti`), and chat bot proxies are strictly optional feature-gated / external adapter processes** — zero bloat on local personal nodes! | Public community hubs and large deployments enable `--features web,graphql` + dedicated adapter workers (`id-adapter-mqtt`, `id-adapter-irc`, `id-adapter-atproto`, `id-adapter-mail`), isolating untrusted carrier parsers and DoS load from core world actors. |
| **Backpressure & DoS Protection** | Bounded WS frame caps (`MAX_WS_MESSAGE_BYTES = 1 MiB + 4` across ALL 5 WS endpoints), exact-host `http.request` SSRF allowlist, `#13929 Q4` plaintext Telnet gate, and zero unauthenticated `/ws/stream` writes protect a home laptop immediately out of the box. | Static GraphQL AST depth/alias/cost limits (§1.5), per-principal REST polling caps + `[platforms.transport]` upgrade advisories (§3.4), `Idempotency-Key` dedup caches, fair guest scheduling (`#15577`), and lifting `#15056` (`256` worlds; `#16266`'s `1,024` harness cap is closed) and `#13088` prevent `1,000` polling agents or cyclic GraphQL queries from tipping a shared hub. |
| **Capability & Journal Equivalence** | A capability minted on Alice's laptop and attenuated for Bob verifies identically whether Bob connects over direct iroh QUIC, local SSH, Tor `.onion`, or hands back a signed `IDBUNDLE/1` on a thumb drive. | A community hub or cloud deployment runs the **exact same** `CanonicalEnvelopeV1` verifier and `IDEA-0211` route-pair parity oracle — guaranteeing lossless exit from hosted hubs back to local self-hosting at any time. |

---

## 5. Cross-References to Existing `pkgs/id/book/research/` Chapters & Phase 0 Inventory

To prevent parallel drift during Phase 2 aggregation and Phase 3 book expansion:
- **`pkgs/id/book/research/federation.md`** already defines the three distinct relay roles, `#5814 §7` adapter certification (`IDEA-0033`), route-pair parity (`IDEA-0211`), and OCapN direction (`IDEA-0023`). **Track E extends it** with the 19-carrier long-tail matrix, `ID-ENV/1` wire-invariance proof over `#5808`, and asymmetric reply-route anti-reflection rules.
- **`pkgs/id/book/research/research-messaging.md`** already covers private invite disclosure (`IDEA-0210`) and relay/mailbox/auditor trust separation. **Track E extends it** by binding receipt-time revocation and replay idempotence across store-and-forward carriers (Email, ActivityPub, MQTT retained refusal, `IDBUNDLE/1`).
- **`pkgs/id/book/research/clients.md` & `research-clients.md`** cover shell contracts and playability floors. **Track E extends them** with machine-readable `[platforms.transport]` suitability manifests and exact REST-agent turn-based vs real-time upgrade triggers.
- **`pkgs/id/book/research/scale.md` & `research-measurement.md`** record measured Territory render latencies (`128–148 µs`), world RSS (`18–22 KiB/world`), and hub caps (`#15056` open; `#16266` closed). **Track E extends them** with the §3.2 transport latency/bandwidth budget matrix and the §3.5 `netem` transport benchmark harness plan.
- **`pkgs/id/book/research/surface-coverage.md`** inventories `302` static surfaces as of `2026-11-23`. **Track E updates the protocol layer** to `0625e277` (`2026-12-02`), documenting the newly landed `#18429` routes (`default_home*`, `id-platform-{html,gopher,gemini}`, `world_telnet`), exposing the stubbed `/id/session/{id}/stream` SSE handler, missing WS frame bounds on `/ws/stream` & `/v1/sessions/{id}/socket`, `GET`-only `http.fetch`, unimplemented `net.connect`, and zero GraphQL support.

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Phase 2 aggregation should **update these existing entries in place** rather than creating duplicates:

| Existing ID | Current Status / Issues | Track E Evidence-Backed Update (In-Place Refinement) |
|---|---|---|
| `IDEA-0454` | `inferred` / `[]` | **Audit completed by Track E** (`0625e277`): mark research audit complete, promote status to `recorded`, link Track E dated record, and split implementation into concrete child items `IDEA-TE-01..IDEA-TE-12` covering REST, WebSocket, GraphQL, `ID-ENV/1`, transport suitability manifests, and latency benchmarks. |
| `IDEA-0022` | `recorded` / `[]` | Refine `http.fetch` findings: v1 (`#1062`) is shipped (`world/http_fetch.rs`, `catalog.rs:587`) but strictly `GET`-only, headerless, `32 KiB` cap, `10 req/min`, blocking `std::thread::spawn`; link `IDEA-TE-04` (`http.request` v2 async capability) as its concrete successor. |
| `IDEA-0218` | `open-issue` / `[5674]` | Link `#5808` postcard wire schema v1 + Track E's `ID-ENV/1` canonical wire-invariant envelope (`IDEA-TE-09`) and highlight the verified gap that `/ws/world` (`world_ws.rs:708-714`) still rejects non-UTF-8 binary postcard frames as `Inbound::Unsupported` (`IDEA-TE-05`). |
| `IDEA-0033` | `recorded` / `[]` | Expand `#5814 §7` adapter certification fixture pack to cover all 19 long-tail carriers, asymmetric reply-route anti-reflection checks, receipt-time revocation under simulated delay $\Delta t$, and WSS/HTTPS fallback continuity (`IDEA-TE-01`). |
| `IDEA-0211` | `recorded` / `[]` | Extend route-pair parity oracle to include asymmetric send/receive carrier pairs (e.g., Email/REST send → Gemini/SSE/iroh receive) verifying `ID-ENV/1` Theorem 1–5 invariance. |
| `IDEA-0214` | `open-issue` / `[785 (CLOSED)]` | Note from Phase 0 reconciliation: `#785` is `CLOSED`; keep deferred UDP-denied SSH fallback decision tracked cleanly and cross-reference against `#14918` serve-proxy fallback ladder (`IDEA-0217`). |
| `IDEA-0217` | `recorded` / `[]` | Cross-link `[platforms.transport]` suitability manifests (`IDEA-TE-11`) so per-peer transport negotiation respects world `min_carrier_tier` and `target_tick_hz` (never silently downgrading a 30 Hz world to REST polling without surfacing a degraded advisory). |
| `IDEA-0248` / `IDEA-0203` | `open-issue` `[6280]` / `recorded` | Record exact `main` evidence: `id-caps/src/mcp_bridge.rs` pins the 8 v1 tools + 5 forbidden names + definition-hash anti-poisoning (`tests/mcp_bridge_e2e.rs`), but `rmcp` / live MCP JSON-RPC 2.0 `stdio` & Streamable HTTP wire daemon are still absent (`Cargo.lock`). |
| `IDEA-0284` / `IDEA-0334` | `open-issue` `[14918]` / `recorded` | Record live progress (`PR #18425` replay buffer landed; slice 7 signed RESUME in progress) and link Track E §3.2 serve-proxy latency/RAM budgets (`16 KiB` DATA cap, 5-min replay tail). |
| `IDEA-0447` | `inferred` / `[]` | Wire Track E's `[platforms.transport]` suitability schema (`IDEA-TE-11`) directly into Track D's client pre-flight negotiation response so clients inspect both capability shortfalls and transport latency/polling suitability before joining. |
| `IDEA-0013` | `recorded` / `[]` | Note `/id-sync/1` and `/id-range-sync/1` (`id-sync/src/bridge.rs:6`) should share `ID-ENV/1` / `#5808` framing invariance over both iroh QUIC and WSS/HTTPS fallback legs. |

### New Candidate Inventory Entries (TOML)

All entries below follow the exact Phase 0 schema of `pkgs/id/book/research/idea-inventory.toml` (`depends_on`/`unblocks` as `str`, `sources` as `list[str]`, optional `issues` as `list[int]`, provisional IDs `IDEA-TE-01`..`IDEA-TE-12` for Phase 2 renumbering to `IDEA-0458+`):

```toml
[[idea]]
id = "IDEA-TE-01"
title = "Implement stateful HTTPS world fallback carrier (/id/session/{id} POST + SSE stream)"
statement = "Replace the stubbed empty SSE stream and stateless POST handler in id-web world_ws.rs:723-790 with a real session-keyed HTTPS fallback carrier honoring #5811 §4.1 session continuity, Last-Event-ID replay, and bounded replay buffers so REST/SSE-only and proxy-bound clients can participate in live worlds."
area = "sync-and-transport"
kind = "todo"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-web/src/world_ws.rs:723-790", "doc/2026-11-08T09-45-00Z_design_id5811_wss_https_adapter.md"]
issues = [5674]
depends_on = "IDEA-0218"
unblocks = "REST/SSE-only agents in worlds; corporate-proxy world access; #5811 conformance"

[[idea]]
id = "IDEA-TE-02"
title = "Remote credentialed access for /v1/runs and /v1/sessions with attenuated capability auth"
statement = "Lift the loopback-only 403 restriction on /v1/runs and /v1/sessions/* (runs.rs:53-58, sessions.rs:507-512) behind explicit Ed25519 challenge proofs or attenuated capability bearer tokens, while preserving loopback-only fail-closed defaults when no remote credential policy is configured."
area = "sync-and-transport"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-web/src/runs.rs:53-58", "pkgs/id/crates/id-web/src/sessions.rs:507-525"]
depends_on = "IDEA-0001, IDEA-0002"
unblocks = "Remote REST-only agents and CI/automation clients operating ID over HTTPS"

[[idea]]
id = "IDEA-TE-03"
title = "REST API contract standardization: OpenAPI 3.1, RFC 9457 errors, cursor pagination, Idempotency-Key"
statement = "Unify id-web's REST API surface with machine-readable OpenAPI 3.1 discovery (/v1/openapi.json), RFC 9457 application/problem+json error envelopes across all routes, opaque cursor pagination with RFC 8288 Link headers on list endpoints (/api/files, /api/tags, /api/stream), Accept content negotiation, and IETF Idempotency-Key deduplication on mutating POST/PUT/DELETE routes."
area = "sync-and-transport"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-web/src/routes.rs", "pkgs/id/crates/id-web/src/tags_ws.rs:73-82"]
depends_on = "IDEA-0454"
unblocks = "Self-discovering REST-only agents; reliable mobile/WAN mutation retries; SDK code generation"

[[idea]]
id = "IDEA-TE-04"
title = "Async http.request v2 world capability (methods, allowlisted headers, bodies, response headers)"
statement = "Add an async, non-blocking http.request (v2) host capability complementing GET-only blocking http.fetch (world/http_fetch.rs:45-148, catalog.rs:218-232): support explicit allowlisted methods (GET/POST/PUT/PATCH/DELETE), safe request/response headers with host-bound secret injection, bounded request/response payloads, and per-hop SSRF/allowlist validation on an async reqwest client."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-worlds/src/world/http_fetch.rs:45-148", "pkgs/id/crates/id-caps/src/world_caps/catalog.rs:218-232"]
depends_on = "IDEA-0004, IDEA-0022"
unblocks = "Roc apps calling external REST and GraphQL APIs; gatherer pipelines (Track G); external webhooks"

[[idea]]
id = "IDEA-TE-05"
title = "Harden all id-web WebSocket endpoints and enable binary postcard + arbitrary Sec-WebSocket-Protocol routing"
statement = "Enforce MAX_WS_MESSAGE_BYTES, Ping/Pong keepalive reaping, explicit Lagged notifications, and capability auth across all 5 id-web WebSocket routes (fixing missing bounds on sessions.rs:880 and stream_ui.rs:1302 and unauthenticated /ws/stream writes); enable binary #5808 postcard pass-through on /ws/world (fixing UTF-8-only world_ws.rs:708-714) and add an app/adapter registry for arbitrary Sec-WebSocket-Protocol subprotocol negotiation."
area = "sync-and-transport"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-web/src/world_ws.rs:683-714", "pkgs/id/crates/id-web/src/default_home/stream_ui.rs:1298-1365", "pkgs/id/crates/id-web/src/sessions.rs:856-942"]
issues = [5674]
depends_on = "IDEA-0218, IDEA-0454"
unblocks = "9.6x lower real-time WS bandwidth via binary postcard; graphql-transport-ws; custom app WS subprotocols; DoS-hardened WS endpoints"

[[idea]]
id = "IDEA-TE-06"
title = "Outbound ws.connect world capability and net.connect runtime executor"
statement = "Implement a capability-gated outbound WebSocket client provider (ws.connect / ws.send / ws.subscribe with allowlisted host[:port], Sec-WebSocket-Protocol negotiation, frame caps, and idle timeouts) alongside the staged net.connect executor (currently STAGED_NO_EXECUTOR at actor.rs:3550) so Roc apps, protocol viewers, and external bridges can dial remote WS and TCP/TLS endpoints safely."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-worlds/src/world/actor.rs:3542-3560", "pkgs/id/crates/id-caps/src/world_caps/catalog.rs:885-893"]
depends_on = "IDEA-0004, IDEA-0022"
unblocks = "Roc apps dialing ATProto Jetstream, graphql-ws, Slack/Discord/Matrix gateways, and native protocol viewers"

[[idea]]
id = "IDEA-TE-07"
title = "Optional feature-gated id-graphql server adapter with capability filtering and AST DoS cost caps"
statement = "Build an optional id-graphql adapter crate (feature-gated off by default for zero local-P2P bloat) exposing ID's Track C graph layer over GraphQL-over-HTTP (application/graphql-response+json), GraphQL-over-SSE, and graphql-transport-ws, delegating every resolver to capability-filtered graph visibility (#13583, IDEA-0003) and enforcing pre-execution static AST limits (depth <= 8, aliases <= 16, breadth <= 100, weighted cost charged to fuel quotas, persisted-query mode, capability-gated introspection)."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "https://github.com/graphql/graphql-over-http", "https://github.com/enisdenjo/graphql-ws", "https://github.com/enisdenjo/graphql-sse"]
issues = [10236]
depends_on = "IDEA-0003, IDEA-0015, IDEA-TE-05"
unblocks = "GraphQL-only agents and third-party web/mobile clients querying and subscribing to ID graphs safely"

[[idea]]
id = "IDEA-TE-08"
title = "Pure-Roc id-graphql-client library package layered over http.request and ws.connect"
statement = "Ship a pure-Roc GraphQL client package (pkgs/id/packages/id-graphql-client/) building typed query/mutation/subscription envelopes on top of IDEA-TE-04 (http.request) and IDEA-TE-06 (ws.connect) without adding any GraphQL runtime dependency to core id-worlds."
area = "platform-and-language"
kind = "idea"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md"]
depends_on = "IDEA-TE-04, IDEA-TE-06"
unblocks = "Roc apps integrating with external GraphQL APIs (GitHub, Linear, federated GraphQL hubs)"

[[idea]]
id = "IDEA-TE-09"
title = "Canonical wire-invariant envelope (ID-ENV/1) over #5808 postcard schema with signed asymmetric reply_route"
statement = "Specify and implement CanonicalEnvelopeV1 (ID-ENV/1) layering over #5808 postcard wire schema v1 (TLV 0x0010 ReplyRouteV1 bound via reply_route_hash inside the Ed25519 signature, ordered capability attenuation chain, Track B JournalLinkV1, receipt-time revocation, and replay nonce) with golden cross-carrier parity vectors across QUIC, WSS, REST, Email, MQTT, Tor, and IDBUNDLE/1."
area = "sync-and-transport"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "doc/2026-11-16_decision_id5808_postcard_wire_schema_v1.md", "pkgs/id/crates/id-worlds/src/multi_transport.rs", "pkgs/id/crates/id-sync/src/envelope.rs"]
issues = [5674, 13929]
depends_on = "IDEA-0006, IDEA-0016, IDEA-0218, IDEA-0449"
unblocks = "Asymmetric send/receive routing (#13929 S2); wire-invariant capabilities and Track B journals; anti-reflection reply routing; IDEA-0211 route-pair parity"

[[idea]]
id = "IDEA-TE-10"
title = "Long-tail transport adapter wave: live MQTT v5, MCP wire daemon, IRCv3, Tor v3, Noise/Veilid, Email, ActivityPub/ATProto"
statement = "Promote the remaining long-tail carriers from design/PoC to conformance-certified adapters under config/transport-adapters/registry.json (#13926/#13929) carrying ID-ENV/1 unchanged: (1) live MCP stdio/Streamable-HTTP daemon over mcp_bridge.rs (#6280), (2) real MQTT v5 broker client replacing in-memory device_bridge.rs with native Response Topic asymmetric replies, (3) signed SMTP/IMAP mail gateway, (4) IRCv3 listener/bridge, (5) Tor v3 / Noise / Veilid privacy overlays, and (6) ActivityPub / ATProto Jetstream bridges."
area = "sync-and-transport"
kind = "proposal"
size = "XL"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "config/transport-adapters/registry.json", "pkgs/id/src/device_bridge.rs", "pkgs/id/crates/id-caps/src/mcp_bridge.rs"]
issues = [13926, 13929, 6280]
depends_on = "IDEA-TE-09, IDEA-0033"
unblocks = "Universal multi-transport reach across IoT, agents, fediverse, privacy overlays, email, and chat proxies"

[[idea]]
id = "IDEA-TE-11"
title = "Machine-readable [platforms.transport] suitability declarations in app.toml and pre-flight upgrade advisories"
statement = "Add an additive [platforms.transport] block to app.toml (latency_class, target_tick_hz, max_comfortable_rtt_ms, min_carrier_tier, supports_asymmetric, preferred_carriers, degraded_carriers, degraded_warning) surfaced via /v1/apps/{app}/manifest and Track D client pre-flight so REST-only agents receive explicit polling-latency warnings and upgrade hints (SSE/WS/QUIC) before joining real-time worlds."
area = "capabilities"
kind = "proposal"
size = "S"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/crates/id-cli/src/app_manifest.rs"]
depends_on = "IDEA-0447, IDEA-0454"
unblocks = "Honest latency UX for agents and clients; server-side REST polling rate guards"

[[idea]]
id = "IDEA-TE-12"
title = "Empirical multi-transport latency and amplification benchmark harness (tc netem + HDR histograms)"
statement = "Build pkgs/id/benches/transport_latency_bench.rs benchmarking live id serve across LAN, WAN-Clean (40 ms), WAN-Lossy-Mobile (60 ms, 2% loss), Relay-Hop, and Tor-Emulated profiles for 1..1,000+ agents on Chess (turn-based) and Asteroids (20/60 Hz) across REST poll, SSE+POST, WS JSON, WS binary postcard, SSH exec, and Iroh QUIC streams/datagrams, committing verified evidence tables to pkgs/id/book/research/evidence/ under #5685 CI tiering."
area = "operations"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md", "pkgs/id/book/research/scale.md", "pkgs/id/book/research/research-measurement.md"]
issues = [5685, 6281, 13088]
depends_on = "IDEA-TE-01, IDEA-TE-05, IDEA-0053"
unblocks = "Replacing [Speculation] transport budgets with measured p50/p95/p99 and concurrency cliff numbers"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

All issues below were verified **`OPEN`** on `developing-today/code` on `2026-12-02`:

1. **`#5674`** (*`id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies`*) — Comment linking Track E's `ID-ENV/1` canonical wire-invariant envelope over `#5808` (`IDEA-TE-09`), the stubbed `/id/session/{id}/stream` HTTPS fallback finding (`world_ws.rs:781-790`, `IDEA-TE-01`), and the `/ws/world` UTF-8-only binary payload restriction (`world_ws.rs:708-714`, `IDEA-TE-05`).
2. **`#13926`** (*`epic: Multi-transport reach — any protocol as a carrier`*) — Comment linking Track E's 19-carrier matrix (§2.1), verified `Cargo.lock` dependency audit (§1.1), and long-tail adapter wave (`IDEA-TE-10`).
3. **`#13929`** (*`design: transport adapter contract — declarations, levels, asymmetric routing (multi-transport head)`*) — Comment linking Track E's `ID-ENV/1` signed `reply_route_hash` anti-reflection defense, receipt-time revocation proof (§2.3), and S2 routing-core envelope contract (`IDEA-TE-09`).
4. **`#6280`** (*`id(phase-14): Agents in worlds (MCP bridge) — core topic`*) — Comment linking Track E's audit of `id-caps/src/mcp_bridge.rs` (8 pinned tools, 5 forbidden tools, definition-hash pinning) vs missing live MCP `stdio`/Streamable-HTTP wire daemon (`IDEA-0203`, `IDEA-TE-10`).
5. **`#14918`** (*`id: complete serve-proxy protocol after codec and mux-credit slices`*) — Comment linking Track E's serve-proxy wire overhead & latency/replay-buffer budget analysis (§3.2) and §3.5 `Relay-Hop` benchmark profile (`IDEA-TE-12`).
6. **`#5685`** / **`#6281`** / **`#13088`** (*DoS suite & benchmark programme / Scale hardening / 100× feasibility*) — Comment linking Track E's GraphQL AST DoS test vectors (`IDEA-TE-07`), WS `max_message_size` audit gap (`sessions.rs:880`, `stream_ui.rs:1302`), and `transport_latency_bench.rs` harness plan (`IDEA-TE-12`).
7. **`#10236`** / **`#7612`** (*Evaluate query-language options / Native graph navigation API v1*) — Comment linking Track E's optional feature-gated `id-graphql` capability-safe adapter specification (`IDEA-TE-07`) so GraphQL stays an additive opt-in protocol surface rather than a mandatory core dependency.
8. **`#15056`** (*hub open-worlds ceiling 256*) & **`#14862`** (*Roc checkers/chess network multiplayer*) — Comment linking Track E's `1,000`-agent turn-based vs real-time transport budget analysis (§3.3) and `[platforms.transport]` manifest declarations (`IDEA-TE-11`).

### New GitHub Issues to File

Each candidate issue below is backed by verified code evidence on `main` (`0625e277`), has no existing open duplicate, and maps 1:1 to provisional `IDEA-TE-##` entries (Phase 2 resolves `IDEA-TE-##` → final `IDEA-####` → `#N`):

1. **`fix(web): implement stateful HTTPS world fallback carrier (/id/session/{id} POST + SSE stream)`**
   - **Labels:** `app/id`, `kind/bug`, `meta/protocol-gap`, `priority/high`
   - **Linked Ideas:** `IDEA-TE-01`, `IDEA-0454` (`Refs #18437`, `#5674`)
   - **Code Evidence:** `pkgs/id/crates/id-web/src/world_ws.rs:723-790` — `GET /id/session/{id}/stream` ignores `_session_id` and returns `futures::stream::empty()`; `POST /id/session/{id}` ignores `_session_id` and drops `run_session` on every request.
   - **Dependencies:** None (blocks REST/SSE-only agents and corporate-proxy world sessions).
   - **Acceptance Criteria:** (a) Session state keyed by `session_id` persists across multiple `POST /id/session/{id}` batches and `GET /id/session/{id}/stream` reconnects with bounded idle TTL; (b) `Last-Event-ID` replays missed server→client frames without renumbering the session; (c) Live E2E test proves a client plays a full turn-based and streaming world session using strictly `POST` + `GET text/event-stream` with WebSocket disabled.

2. **`feat(web): support credentialed remote access on /v1/runs and /v1/sessions/*`**
   - **Labels:** `app/id`, `kind/feature`, `meta/protocol-gap`, `priority/normal`
   - **Linked Ideas:** `IDEA-TE-02`, `IDEA-0454` (`Refs #18437`)
   - **Code Evidence:** `pkgs/id/crates/id-web/src/runs.rs:53-58` and `pkgs/id/crates/id-web/src/sessions.rs:507-525` unconditionally return `403` for non-loopback or reverse-proxied requests.
   - **Dependencies:** `IDEA-0001` (capability model).
   - **Acceptance Criteria:** (a) Default configuration remains strictly loopback-only (`403` preserved with zero config change); (b) Opt-in remote policy authenticates callers via Ed25519 challenge proof (`x-id-nonce`/`x-id-proof`) or attenuated capability token scoped to allowed subcommands/apps; (c) Reverse-proxy mode respects explicitly trusted proxy CIDRs without widening default exposure; (d) Unit + live integration tests cover valid remote run, attenuated-scope refusal, and spoofed-header refusal.

3. **`feat(web): standardize REST API contract (OpenAPI 3.1, RFC 9457 errors, cursor pagination, Idempotency-Key)`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`
   - **Linked Ideas:** `IDEA-TE-03`, `IDEA-0454` (`Refs #18437`)
   - **Code Evidence:** `Cargo.lock` (`utoipa`/`aide`/`openapiv3` = `0`); 4 divergent error JSON shapes (`routes.rs`, `tags_ws.rs:76`, `default_home/transport.rs:135`, `sessions.rs:761`); unpaginated `/api/files` & `/api/tags`; zero `Idempotency-Key` support on `/api/*` mutations.
   - **Dependencies:** None.
   - **Acceptance Criteria:** (a) `GET /v1/openapi.json` serves valid OpenAPI 3.1 covering `/v1/*` and `/api/*` routes (validated in CI); (b) Unified RFC 9457 `application/problem+json` error helper adopted across `/v1/*` and new `/api/*` endpoints (with backwards-compatible opt-in via `Accept`); (c) Opaque cursor pagination + `Link` headers on `/api/files`, `/api/tags`, `/api/stream`; (d) Bounded `Idempotency-Key` replay cache on mutating endpoints returning exact original status/body on retry and `409` on payload mismatch.

4. **`feat(caps,worlds): add async http.request v2 world capability (methods, allowlisted headers, bodies, response headers)`**
   - **Labels:** `app/id`, `kind/feature`, `priority/high`
   - **Linked Ideas:** `IDEA-TE-04`, `IDEA-0022`, `IDEA-0454` (`Refs #18437`)
   - **Code Evidence:** `pkgs/id/crates/id-caps/src/world_caps/catalog.rs:218-232, 587-595` (`http.fetch` is strictly `GET`-only, single `url` arg); `pkgs/id/crates/id-worlds/src/world/http_fetch.rs:45-148` (blocking `reqwest::blocking::Client` + `std::thread::spawn` per call, `32 KiB` cap `world_caps.rs:542`, zero request/response headers).
   - **Dependencies:** `IDEA-0004`, `IDEA-0022`.
   - **Acceptance Criteria:** (a) Registered `http.request` (`version: 1`, `DefaultCeiling::Excluded`, `CLASS_NET_OUT`) supporting allowlisted methods (`GET`/`POST`/`PUT`/`PATCH`/`DELETE`), allowlisted request headers (with host-bound credential references so secrets never enter guest memory), bounded request/response bodies, and filtered response headers (`Content-Type`, `ETag`, `Link`, `Retry-After`); (b) Runs on async `reqwest::Client` with zero per-request OS thread spawning; (c) Preserves per-hop `http_fetch_url` allowlist validation + private/loopback IP SSRF refusal; (d) Bound, refusal, redirect-off-list, and replay tests pass.

5. **`fix(web): harden WebSocket endpoints (frame caps, keepalives, auth, lag) and add binary postcard + arbitrary Sec-WebSocket-Protocol routing`**
   - **Labels:** `app/id`, `kind/security`, `kind/feature`, `meta/protocol-gap`, `priority/high`
   - **Linked Ideas:** `IDEA-TE-05`, `IDEA-0454` (`Refs #18437`, `#5674`)
   - **Code Evidence:** `sessions.rs:880` & `default_home/stream_ui.rs:1302` omit `.max_message_size(...)` (contradicting `id-core/src/frames.rs:20-24`); `stream_ui.rs:1305-1365` has no auth, allows arbitrary `"author"` spoofing, no Ping/Pong, and silently drops `RecvError::Lagged`; `world_ws.rs:692, 708-714` hardcodes `"id.v1"` and rejects non-UTF-8 binary payloads.
   - **Dependencies:** `IDEA-0218` (`#5674`).
   - **Acceptance Criteria:** (a) Every WS endpoint in `id-web` enforces `.max_message_size(MAX_WS_MESSAGE_BYTES)` (pinned by an adversarial oversized-frame test per route), server-initiated Ping/Pong dead-peer reaping, and explicit Lagged notices; (b) `/ws/stream` binds writes to authenticated principal/capability; (c) `/ws/world` accepts binary `#5808` postcard frames natively alongside UTF-8 JSON; (d) Pluggable WS subprotocol router negotiates registered `Sec-WebSocket-Protocol` tokens cleanly (`400`/`1002` on unsupported required protocol).

6. **`feat(caps,worlds): implement outbound ws.connect world capability and net.connect executor`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`
   - **Linked Ideas:** `IDEA-TE-06`, `IDEA-0454` (`Refs #18437`)
   - **Code Evidence:** `pkgs/id/crates/id-caps/src/world_caps/catalog.rs:885-893` (`net.connect` registered, zero `ws.*` capabilities); `pkgs/id/crates/id-worlds/src/world/actor.rs:3542-3560` (`"net.connect"` in `STAGED_NO_EXECUTOR`, fails closed with `unknown_cap`).
   - **Dependencies:** `IDEA-0004`, `IDEA-0022`.
   - **Acceptance Criteria:** (a) Host provider `ws.connect`/`ws.send`/`ws.close` + subscription `ws.recv` (`DefaultCeiling::Excluded`, `CLASS_NET_OUT`) backed by `tokio-tungstenite` with exact `host[:port]` allowlist, `Sec-WebSocket-Protocol` selection, `MAX_WS_MESSAGE_BYTES` cap, and rate/connection quotas; (b) `net.connect` executor wired for allowlisted TCP/TLS protocol viewers (`gopher`/`gemini`/`ssh`/`telnet`) with `#13929 Q4` plaintext guard; (c) Adversarial tests prove unlisted host refusal, SSRF refusal, and clean teardown on world exit.

7. **`feat(graph,web): add optional feature-gated id-graphql server adapter with capability filtering and AST DoS cost caps`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`
   - **Linked Ideas:** `IDEA-TE-07`, `IDEA-TE-08`, `IDEA-0454` (`Refs #18437`, `#10236`)
   - **Code Evidence:** `pkgs/id/Cargo.lock` has `0` GraphQL crates; GitHub code search confirms `0` GraphQL server/client runtime code in `pkgs/id/`.
   - **Dependencies:** `IDEA-0003`, `IDEA-0015`, `IDEA-TE-05` (for `graphql-transport-ws`).
   - **Acceptance Criteria:** (a) New optional `id-graphql` crate wired behind `--features graphql` (default OFF so local P2P binaries incur zero overhead); (b) Supports GraphQL-over-HTTP (`application/graphql-response+json`), GraphQL-over-SSE, and `graphql-transport-ws`; (c) Every resolver enforces Track C capability visibility (`#13583` — zero private node/count oracle); (d) Static AST pre-execution guard enforces depth `<= 8`, aliases `<= 16`, breadth `<= 100`, weighted cost budget, optional persisted-query-only mode, and capability-gated introspection, verified by adversarial DoS tests under `#5685`.

8. **`feat(sync,worlds): implement canonical wire-invariant envelope (ID-ENV/1) and signed asymmetric reply_route`**
   - **Labels:** `app/id`, `kind/feature`, `meta/protocol-gap`, `priority/high`
   - **Linked Ideas:** `IDEA-TE-09` (`Refs #18437`, `#5674`, `#13929`)
   - **Code Evidence:** `id-worlds/src/multi_transport.rs:152-192` (`StoreAndForwardEnvelope` has unsigned string `capability_id` and no cryptographic signature/attenuation chain/journal link); `id-sync/src/envelope.rs` covers friend requests only; `#5808` fixes outer framing without the unified semantic envelope.
   - **Dependencies:** `IDEA-0006`, `IDEA-0016`, `IDEA-0218`, `IDEA-0449`.
   - **Acceptance Criteria:** (a) `CanonicalEnvelopeV1` deterministic postcard codec + `#5808` TLV `0x0010` `ReplyRouteV1` bound via `reply_route_hash`; (b) Golden byte-for-byte test vectors (positive + negative: truncated, trailing byte, non-minimal varint, tampered `reply_route`, attenuated-widening attempt, expired/revoked at receipt time); (c) Anti-reflection gate rejecting unverified push `reply_route` targets; (d) Route-pair parity test (`IDEA-0211`) proving bit-identical admission across QUIC, WSS, REST, Email, and `IDBUNDLE/1`.

9. **`feat(cli,caps): add [platforms.transport] suitability manifest schema and pre-flight upgrade advisories`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`
   - **Linked Ideas:** `IDEA-TE-11`, `IDEA-0447`, `IDEA-0454` (`Refs #18437`)
   - **Code Evidence:** `pkgs/id/crates/id-cli/src/app_manifest.rs` parses `[platforms]` (`supported`, `default_surface`, `line_mode`, `purity`, `permissions`) but has no transport latency-class, tick-rate, or polling-suitability metadata.
   - **Dependencies:** `IDEA-0447`.
   - **Acceptance Criteria:** (a) Additive `[platforms.transport]` parsed in `app_manifest.rs` with safe defaults for existing apps and populated for canonical apps (`chess` = `turn-based`, `asteroids`/`space-invaders` = `real-time` `30 Hz`); (b) Exposed on `GET /v1/apps/{app}/manifest` and client pre-flight handshake; (c) REST-only agent connecting to a real-time world receives structured `degraded` suitability advisory naming SSE/WS/QUIC upgrade endpoints.

10. **`perf(id): add multi-transport latency and polling-amplification benchmark harness (netem + HDR histograms)`**
    - **Labels:** `app/id`, `kind/performance`, `priority/normal`
    - **Linked Ideas:** `IDEA-TE-12`, `IDEA-0454` (`Refs #18437`, `#5685`, `#6281`, `#13088`)
    - **Code Evidence:** `pkgs/id/book/research/scale.md` measures only local in-process Territory guest render (`128–148 µs`) and world RSS, with zero live wire-latency measurements across REST/SSE/WS/SSH/QUIC/Relay.
    - **Dependencies:** `IDEA-TE-01`, `IDEA-TE-05`.
    - **Acceptance Criteria:** (a) `pkgs/id/benches/transport_latency_bench.rs` runs automated `LAN`, `WAN-Clean (40 ms)`, `WAN-Lossy-Mobile (60 ms, 2% loss)`, `Relay-Hop`, and `Tor-Emulated` profiles against live `id serve` for `chess` and `asteroids` (`1..1,000` agents); (b) Outputs machine-readable JSON + Markdown evidence tables (`p50`/`p95`/`p99`/`p99.9`, wire MB/s, CPU%, RSS, lag drops, empirical concurrency cliff) committed to `pkgs/id/book/research/evidence/` to replace `[Speculation]` entries in Track E §3.2.

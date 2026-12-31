# What an outside agent can reach: REST, WebSocket, GraphQL and the long tail of transports

_Track E of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-02 against `main` at `222aabceb2`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). The audit's code observations name files under `pkgs/id/` read at that revision; the dated updates below carry later measurements. Where a statement is an inference rather than a reading, it says so._

## Current status: held HTTP delivery (2026-12-04)

The snapshot below describes the original audit, not today's HTTP carrier. [#18618](https://github.com/developing-today/code/issues/18618) landed the fourth transport in revision 18 of the [shell contract](https://github.com/developing-today/code/blob/main/pkgs/id/contract/shell-contract.v1.json). A client joins over `POST /id/session/{id}` and can submit later batches to that same held session without rejoining. It reads server frames on `GET /id/session/{id}/stream` using SSE event IDs; `Last-Event-ID` resumes within the held session, not after the session has ended. `DELETE /id/session/{id}` explicitly leaves.

The earlier carrier test exercises chat, stream resume and leave. [#19592](https://github.com/developing-today/code/pull/19592) adds the shipped plain-text guest witness: separate join and input requests produce `count=0` and `count=1` on the same SSE stream without another snapshot, and DELETE returns 204. The [exact-head Fleet test](https://github.com/developing-today/fleet/actions/runs/47333424064) passed. This is in-process router evidence, not a live TLS test, a new latency measurement, or a new claim about GraphQL. For current participant-facing framing details see [the web UI and HTTP API](../reference/web-ui.md).

## Current status: a NATS stream adapter in code (2026-12-06)

The long-tail table below, written against the snapshot, lists NATS among the transports "not in code". That changed on 2026-12-05: #19457 landed `crates/id-transport-nats` (slice 9110-08, #10215), a NATS JetStream-shaped ordered-stream adapter behind the stable message-stream port. It is a contract proof only — it models JetStream behaviour in memory, links no NATS client and opens no socket — so NATS is still not a carrier an outside agent can reach, and the snapshot's finding stands for reach; only the "not in code" wording is superseded.

## The answer first (original audit snapshot)

> **Status update (2026-12-31, `main` at `8e0c3a05`):** Two transport items in the original audit snapshot below have advanced on `main`: (1) [`pkgs/id/contract/shell-contract.v1.json`](../../contract/shell-contract.v1.json) is now at **version 1, revision 30** declaring all four transports (`iroh`, `websocket`, `ssh-exec`, `https`), superseding the snapshot's revision 17 / 3-transport note and the 2026-12-04 revision 18 note; and (2) MCP is no longer only a translator library without a server or transport — CLI stdio server and capability policy/gateway modules have landed in [`pkgs/id/crates/id-cli/src/cli/mcp.rs`](../../crates/id-cli/src/cli/mcp.rs), [`commands/mcp/mod.rs`](../../crates/id-cli/src/commands/mcp/mod.rs), [`commands/mcp/stdio.rs`](../../crates/id-cli/src/commands/mcp/stdio.rs), and [`pkgs/id/crates/id-caps/src/mcp_policy.rs`](../../crates/id-caps/src/mcp_policy.rs) (alongside [`mcp_attach.rs`](../../crates/id-caps/src/mcp_attach.rs), [`mcp_bridge.rs`](../../crates/id-caps/src/mcp_bridge.rs), and [`mcp_gateway.rs`](../../crates/id-caps/src/mcp_gateway.rs)).

ID has one world-session protocol, and it really is independent of the wire. A WebSocket-only agent can play a world today. A REST-only agent cannot hold a session, and a GraphQL-only agent has nothing to talk to. Loopback S1 measurements now exist for the shipped streaming carriers on a CI runner, plus one two-machine iroh run between two CI runners over the internet (about 31 ms per chat round trip). There is still no fleet-laptop reference baseline, so app authors should treat these numbers as one observed point, not as cross-network budgets.

- **WebSocket**: fully served for worlds. `/ws/world` carries JSON shell-contract frames, including the agent-facing features (`agent_profile`, `screen_subscribe`, `semantic_diff`).
- **REST**: partial. An admin can mint a capability and read the host view. Joining and playing over plain HTTP goes through one fallback route that takes binary length-prefixed batches, runs a fresh session for every POST and keeps nothing between them. Its server-to-client SSE leg is an empty stream.
- **GraphQL**: absent, as server and as client.
- **MCP**: a translator library with no server and no transport.
- **Measurement**: the committed fleet-laptop baseline still records transport cells as `unsupported`; a separate CI-runner S1 record now measures the `session_roundtrip` workload over iroh, WebSocket and ssh-exec loopback carriers.

The rest of this chapter gives the evidence, what each transport implies for the capability and journal contracts, a proposed latency budget per transport class, and the ideas and issues that follow.

## One protocol, several carriers

The world session is defined once. `crates/id-worlds/src/world_session/mod.rs` describes itself as a transport-neutral session driver, and every carrier implements the `SessionIo` trait (`world_session/types.rs`) and calls the same `run_session`. Authority travels inside the frames as a join capability; the carrier's own identity grants nothing. That is the property the multi-transport programme needs ([#13926](https://github.com/developing-today/code/issues/13926), head design [#13929](https://github.com/developing-today/code/issues/13929)): a capability means the same thing whichever wire carried it.

The shell contract (`contract/shell-contract.v1.json`, version 1, revision 17, frames up to 1 MiB) declares three transports:

| Carrier        | Where                                                      | Framing                                                                                    | Session                  | Status                                                |
| -------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------ | ----------------------------------------------------- |
| iroh QUIC      | ALPN `/id-world/1` (`crates/id-worlds/src/world_net.rs`)   | u32 big-endian length prefix                                                               | one bidirectional stream | shipped server and client (`id world join`)           |
| WebSocket      | `/ws/world` (`crates/id-web/src/world_ws.rs`)              | one JSON frame per text message; binary messages for negotiated MessagePack screen patches | one connection           | shipped server; browser client in `web/src/world.ts`  |
| SSH exec       | command `id-world/1` (`crates/id-worlds/src/world_ssh.rs`) | u32 big-endian length prefix                                                               | one SSH channel          | shipped server and client (`id world join --via ssh`) |
| HTTPS fallback | `POST /id/session/{id}`, `GET /id/session/{id}/stream`     | length-prefixed binary batch up; JSON `{"frames":[…]}` down                                | **none held**            | partial (below); not in the contract's transport list |

> **Status update (`92c41d8f`, 2026-12-28 UTC):** `pkgs/id/contract/shell-contract.v1.json` is now version `1`, revision `30` (`max_frame_bytes: 1048576`) and declares **four** transports: `iroh`, `websocket`, `ssh-exec`, and `https`. Held HTTPS sessions (`POST /id/session/{id}`, `GET /id/session/{id}/stream`, `DELETE /id/session/{id}`) were added to the contract in revision 18 (#18618). The table above preserves the historical revision 17 survey snapshot.

The CLI's world client knows only iroh and SSH (`WorldVia` in `crates/id-cli/src/cli/world.rs`). There is no stdio carrier.

## The audit, protocol by protocol

### HTTP and REST

**As a server.** Three HTTP surfaces ship:

- the axum router in `crates/id-web` (assembled in `routes.rs`), which carries the world API, files, identity, tags, the gallery and registry, and about 150 default-home demo routes;
- the semantic-HTML platform listener in `crates/id-platform-html`;
- the hosted Cloudflare Worker (`hosted-worker/src/worker.ts` and the per-tenant Durable Object in `user-do.ts`), whose `/v1/state`, `/v1/blobs`, `/v1/kv`, `/v1/bridge/*` and migration routes carry tenant data and the signed-object bridge, but never a world session.

For worlds, the JSON routes an agent can use are `POST /api/world/invite` (mints a capability; needs the admin secret), `GET /api/world/host-view` (admin only, paged with an `after` cursor), `GET /api/world/metrics` and `GET|POST /api/world/directory` (`world_ws.rs`). The REST run and session API (`POST /v1/runs`, `/v1/sessions`, its input route, SSE events and WebSocket) is careful work with replay cursors and retention, but it runs CLI subcommands rather than world sessions, and it answers loopback peers only, refusing any forwarding header (`peer_allowed` in `runs.rs`).

The world fallback route `POST /id/session/{id}` (`world_ws.rs`, `https_session_post_handler`) is where a REST-only agent would have to live, and it does not yet hold a session:

- The body is binary length-prefixed frames (`split_post_batch` in `wss_https.rs`), not JSON.
- The `{id}` path segment is read into `_session_id` and ignored.
- Each POST runs `run_session` from the beginning and ends when the batch is used up, so every POST must carry its own `join`, presence does not survive between requests, and nothing resumes.
- Replies are collected after the session ends from an outbound channel of capacity 64. _Inference, not tested:_ a batch whose replies exceed 64 frames blocks the session's sends until the 30-second send deadline in `world_session/mod.rs` treats the connection as closed.
- Its one test checks a refused join and an oversized batch. No successful join, input and reply round trip is tested.

The design that route implements, [#5811](https://github.com/developing-today/code/issues/5811) (`doc/2026-11-08T09-45-00Z_design_id5811_wss_https_adapter.md`), says the session outlives the carrier and the client resumes with the same session ID and last-seen sequence. The code has the route shapes and the invariant comments, not the held session.

Auth on the web interface is an optional whole-interface token (cookie, bearer or query), an Origin check and a Host allow-list (`security.rs`), with the listener bound to 127.0.0.1 by default. The world admin secret is read from `x-world-admin-token` on invite and host-view but from `Authorization: Bearer` on metrics.

There is no OpenAPI or other machine-readable description of any HTTP route. The only machine-readable schemas are the shell contract and `benchmarks/result-v1.schema.json`.

**As a client.** `reqwest` serves the hosted bridge's one-shot legs (`crates/id-sync/src/bridge_http.rs`), the Turso store (`crates/id-store/src/turso.rs`) and a world fetch provider (`crates/id-worlds/src/world/http_fetch.rs`); `crates/id-pg` translates PostgREST requests. A world app reaches HTTP only through that declared fetch provider.

### WebSocket

**As a server**, five sockets ship. `/ws/world` is the world bridge: it offers subprotocol `id.v1`, takes messages up to 1 MiB plus four bytes, answers pings but sends none, and relies on the session's 10-minute idle timeout (`SessionConfig` in `world_session/types.rs`). The others are `/ws/collab/{doc_id}` (MessagePack, its own `[8, token]` auth), `/ws/tags` (JSON, server to client), `/ws/stream` (the default-home activity stream, `default_home/stream_ui.rs`) and `/v1/sessions/{id}/socket` (run-session events and input, loopback only). The hosted Worker's `/v1/bridge/ws` is a hibernating Durable Object socket for the signed-object bridge, not for worlds.

**As a client**, the browser world shell opens `/ws/world` with JSON text frames and reconnects with a backoff of `min(500·2ⁿ, 10 000)` ms (`web/src/world.ts`). After a reconnect it re-snapshots instead of replaying from its cursor, because the server offers no durable history identity to resume against. The Rust side has a tokio-tungstenite client for the hosted bridge (`crates/id-sync/src/bridge.rs`). The serve-proxy WebSocket fallback leg (`src/serve_proxy_leg.rs`) is library code that `id-cli` does not wire.

**Custom protocols for apps**: none. An app cannot register a WebSocket route or subprotocol; every socket is fixed in the host.

### Server-sent events, long-poll and streaming HTTP

Real SSE ships only on the loopback run and session API. The world fallback's `GET /id/session/{id}/stream` returns `futures::stream::empty()`: the response is an SSE stream that ends at once without carrying a frame. Long-poll is declared (`CarrierMode::HttpsLongPoll` and a 25-second `LONG_POLL_TIMEOUT` in `wss_https.rs`) and `https_keepalive_frame` exists, but no handler uses either.

### GraphQL

Absent. No GraphQL server or client crate appears in any `Cargo.toml` or `package.json` under `pkgs/id`. What exists instead for reading the graph is: the world session's `records` and `documents` query frames, paged by prefix and `after`; `GET /api/graph` and `POST /api/d5/graph/query` (focus, radius, budget, verbs, time window) over the default-home dataset; and the client-side PostgREST translation in `id-pg`.

### The long tail

| Transport                       | State at `222aabceb2`                                                  | Where                                                                               |
| ------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| iroh relays                     | shipped; n0 public relays by default                                   | `crates/id-core/src/connectivity.rs`; chained relay ALPN `/id-chained-relay/1`      |
| SSH                             | shipped server and client                                              | `world_ssh.rs`, `world_ssh/client.rs`                                               |
| Telnet                          | shipped server                                                         | `world_telnet.rs`, wired in `crates/id-cli/src/commands/serve/protocols.rs`         |
| Gopher, Gemini, semantic HTML   | shipped servers; Gemini client used only in tests                      | `crates/id-platform-gopher`, `crates/id-platform-gemini`, `crates/id-platform-html` |
| SMTP                            | shipped client to a loopback relay                                     | `crates/id-directory/src/directory_mail.rs`                                         |
| ATProto                         | shipped read-only HTTP ingest; the caller supplies any firehose socket | `crates/id-import-atproto`                                                          |
| MQTT                            | proof of concept against an in-memory broker                           | `src/device_bridge.rs`                                                              |
| MCP                             | translator and policy library; no server, no transport                 | `crates/id-caps/src/mcp_bridge.rs`; `book/reference/mcp.md`                         |
| IRC                             | reference bridge core (`line` + `bridge`); opens no socket/store yet   | `crates/id-bridge-irc` (#18845 slice 3); `crates/id-worlds/src/multi_transport.rs`  |
| Zulip, Slack, Discord           | demo HTTP routes and a trait; no wire client                           | `crates/id-worlds/src/multi_transport.rs`                                           |
| Sneakernet bundles              | HTTP pack and import routes                                            | `multi_transport.rs` policy                                                         |
| NATS                            | in-memory JetStream-shaped `MessageStreamPort` contract proof only     | `crates/id-transport-nats` (#10215 slice 9110-08; no NATS client/socket)            |
| Tor, Noise, Veilid, ActivityPub | not in code                                                            | `doc/2026-11-24T01-04-53Z_design_multi-transport-reach/`                            |

The production `id serve` router registers these iroh ALPNs: `/iroh-meta/3`, iroh-blobs, iroh-gossip, iroh-docs, `/id-journal-gossip/1` (`JOURNAL_GOSSIP_ALPN` in `crates/id-sync/src/journal_gossip_net.rs`, when `--journal-gossip-store` and `--journal-gossip-journal` are configured; #27653, #32369, #32387), `/id-range-sync/1`, `/id-world/1`, `/id-world-replication/1`, `/id-envelope/1`, `/id-artifact-push/1`, `/id-artifact-pull/1`, `/id-ssh-tunnel/1`, `/id-program-registry/1` and `/id-chained-relay/1` (`crates/id-cli/src/commands/serve.rs`). Outside the `id serve` router, `id-sync` also defines `/id-sync/1` and `/id-sync/2` (`crates/id-sync/src/log_sync.rs`, where the accept side is registered only in tests) and `/id-fed-exchange/1` (`crates/id-sync/src/federation/exchange_net.rs`).

## What an outside agent meets today

- **WebSocket-only**: can do everything a shell can. The gaps are operational: no server keepalive pings (an idle agent is dropped after 10 minutes and a proxy may drop it sooner), and if the web interface is exposed beyond loopback, the shared web token is the only interface-level gate.
- **REST-only**: can get a capability if it holds the admin secret, but cannot hold a session, receive pushed frames, or send JSON. A turn-based agent could in principle carry its whole move in one batch per POST, re-joining each time, but presence and ordering across POSTs are not guaranteed by anything.
- **GraphQL-only**: nothing to connect to.
- **MCP-only**: nothing to connect to; `book/reference/mcp.md` says so and tells agents to speak the session protocol directly.

## Asymmetric and mixed paths: what each transport implies for the contracts

The multi-transport record makes asymmetric routing a hard requirement: send and receive transports are chosen independently, and a reply address is part of the message contract (`doc/2026-11-24T01-04-53Z_design_multi-transport-reach/`). Read against the code, four things follow.

1. **The capability contract already holds across the stream carriers.** Because iroh, WebSocket, SSH exec and the HTTPS fallback all run one `run_session` and read authority only from the join frame, a capability cannot mean more over one wire than another. This is the strongest existing piece and should be the template for every new carrier.

2. **The journal contract holds only where the world session runs.** Every committed event goes through the same driver, so the journal is wire-independent for those four carriers. The Telnet, Gopher, Gemini and semantic-HTML listeners run Wasm apps directly through `ServeAppDriver` (`serve/protocols.rs`) with no world hub, join capability or journal. A "world" reached over Gemini is therefore not the same world, with the same authority and history, as one reached over WebSocket. Either those listeners become `SessionIo` carriers or the platform must declare the difference, which is exactly the "honestly declared specialization" that Track D of the prompt asks for.

3. **The carrier security gate is not applied to worlds.** `CarrierKind::security_tier` and `AsymmetricRoutePolicy` in `multi_transport.rs` rank carriers from plaintext (Gopher, Telnet) to mutually authenticated (SSH, iroh), but only demo routes call them. A world cannot today say "joins over tier 3 only" or "read-only below tier 2".

4. **Session continuity is tied to one carrier connection.** Every working carrier holds exactly one session per connection, the server keeps no session to come back to, and the browser re-snapshots after a reconnect. Asymmetric delivery needs the opposite: a server-held session, keyed by a session ID, that frames can enter by one carrier and leave by another, with a last-seen sequence for resume. The #5811 design already describes this for POST-up and SSE-down; nothing implements it, and the shell contract has no field that names a reply route. _Inference:_ the held session is the single prerequisite that unlocks REST, SSE, long-poll, store-and-forward carriers and resume after a dropped socket, so it is the highest-leverage transport work.

## Latency honesty: a budget per transport class

The prompt asks for latency budgets per transport class written into platform guidance. ID has no reference-class or real-network transport baseline to base a budget on: the in-process baselines (`benches/BASELINES.md`: about 5.2 ms per fsynced journal append, about 1.4 µs per session fan-out delivery; `benches/results/2026-11-25T10x-reference-laptop/`: warm joins near 14 µs) say the host is not the bottleneck, and the committed `benches/baseline.jsonl` remains the fleet-laptop matrix with unsupported transport cells. A separate CI-runner S1 loopback run now measures `session_roundtrip`, but those relative-only values do not establish a cross-network budget. The budgets below remain a **proposal built from external sources**.

Three outside anchors set the scale:

- **What a person notices.** Nielsen's response-time limits: 0.1 s feels instantaneous and is needed for direct manipulation, 1 s keeps the flow of thought, 10 s is the limit of attention ([Nielsen, "Website Response Times", 2010](https://www.nngroup.com/alertbox/response-times.html)).
- **What polling costs.** RFC 6202 finds long-poll average latency near one network transit but a maximum above three, a full set of headers on every message, and recommends a request timeout of about 30 seconds as the safe value ([RFC 6202 §2.2, §5.5](https://www.rfc-editor.org/rfc/rfc6202.html)).
- **What real-time games already absorb.** Valve's Source engine still defaults to a 100 ms interpolation delay, which deliberately renders the world in the past to hide jitter ([Valve Developer Community, "Interpolation"](https://developer.valvesoftware.com/wiki/interpolation)).

Two facts about the carriers matter as well. iroh starts every connection through a relay and moves to a direct path after hole punching, which its documentation says works in roughly nine of ten network configurations, falling back to the relay otherwise ([iroh, "Holepunching"](https://docs.iroh.computer/concepts/holepunching)); a relayed path adds the relay's round trip. Server-sent events reconnect on their own and send `Last-Event-ID`, and the HTML standard suggests a comment line about every 15 seconds so idle proxies keep the stream open ([WHATWG HTML §9.2](https://html.spec.whatwg.org/multipage/server-sent-events.html)).

| Class                           | ID carriers                                       | Added latency per server-to-client frame (model)                          | Fits                                                                         | Does not fit                    |
| ------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ------------------------------- |
| In-process                      | tests, benches, embedded hosts                    | microseconds (measured)                                                   | everything                                                                   | —                               |
| Persistent bidirectional stream | iroh direct, WebSocket, SSH exec                  | one network transit                                                       | real-time play within the 100 ms anchor on a near network; everything slower | nothing, if the network is near |
| Relayed stream                  | iroh via relay, any stream through a proxy        | one transit plus the relay detour                                         | the same, with a tighter real-time margin                                    | twitch play across continents   |
| HTTP push (SSE down, POST up)   | the #5811 fallback, once its session is held      | one transit down; a request per client frame up                           | turn-based play, chat, dashboards, agents that act every second or slower    | fast continuous input           |
| Long-poll                       | declared, not built                               | average about one transit, worst case above three; headers on every frame | turn-based play and notifications                                            | real-time play                  |
| Plain polling                   | an agent re-POSTing on a timer                    | half the poll interval on average                                         | slow turn-based play                                                         | anything interactive            |
| Store-and-forward               | email, MQTT through an offline broker, sneakernet | minutes to days                                                           | asynchronous play, mail-style games, delivery of invites and results         | any live session                |

**Observed S1 loopback results (2026-12-03, `ci-runner`, release build, 4 CPU threads):**

| Carrier/configuration                       | Join median (5 reps) | Chat round-trip median (500 samples) | Minimum round trip |
| ------------------------------------------- | -------------------: | -----------------------------------: | -----------------: |
| iroh / direct (`standard-default`)          |             1,654 µs |                             1,137 µs |             639 µs |
| iroh / local relay (`standard-relay-local`) |             1,839 µs |                             1,312 µs |             785 µs |
| WebSocket / loopback (`standard-default`)   |               362 µs |                             1,008 µs |             521 µs |
| SSH exec / loopback (`standard-default`)    |               723 µs |                             1,056 µs |             642 µs |

These are end-to-end loopback measurements on one CI runner, not one-way frame latency or a fleet-laptop reference. Each participant's chat frames are paced at 250 ms outside the RTT sample to stay below the default 50-messages-per-10-seconds abuse term. The raw S1 matrix and full run record are in [`benches/results/2026-12-03T19-31Z-world-transport-s1-ci/`](https://github.com/developing-today/code/tree/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-03T19-31Z-world-transport-s1-ci).

Proposed guidance for app authors, once measured: a world that needs direct manipulation (pointer drags, real-time movement) should declare that it needs a persistent stream; a world that is turn-based should declare that it tolerates HTTP push or long-poll; a world that works by mail should say so and accept the store-and-forward class. The declaration belongs in the capability-requirement language Track D designs, so a client can know before joining whether its transport is good enough.

**Observed two-machine run (2026-12-04, `ci-runner`, release build, two GitHub-hosted runners, 4 CPUs each):**

| Carrier/configuration                    | Join median (5 reps) | Chat round-trip median (500 samples) | p95 round trip | Minimum round trip |
| ---------------------------------------- | -------------------: | -----------------------------------: | -------------: | -----------------: |
| iroh / internet, n0 relays and discovery |            76,367 µs |                            30,723 µs |      30,999 µs |          24,045 µs |

The host and client ran as separate jobs on separate runners and met through iroh's default n0 relays and address discovery, so the path is whatever the network allowed; the run does not record whether it ended direct or relayed. A round trip over the internet costs about 27 times the loopback iroh figure above, and the narrow gap between median and p95 says the path was steady. This is one observed point between two cloud VMs, not a budget. Rerun it with a manual `id bench` dispatch with `transport_session_roundtrip_wan` set ([#18619](https://github.com/developing-today/code/issues/18619)); the run record is in [`benches/results/2026-12-04T00-26Z-world-transport-wan-ci/`](https://github.com/developing-today/code/tree/e6c718f44ec85883a13cffd8861a7a1954826aba/pkgs/id/benches/results/2026-12-04T00-26Z-world-transport-wan-ci).

**Measurement plan.** Transport adapters and S1 measurements are now complete for iroh direct, local-relay iroh, WebSocket and SSH exec on loopback, and for iroh between two machines over the internet. A future reference-laptop run can then update the committed `benches/baseline.jsonl`; until then the CI-runner values remain separate and do not turn the proposed budgets above into fact.

_Update (2026-12-02, [#18726](https://github.com/developing-today/code/issues/18726)): the first adapter has landed. The `session_roundtrip` workload in `world_bench` serves the real WebSocket bridge on a loopback port and measures chat-frame round trips (join→snapshot printed as its own line), so the `websocket` cell for that workload is `measured` in web-feature builds. The iroh and SSH-exec adapters and the two-machine run remain open on [#18619](https://github.com/developing-today/code/issues/18619); the snapshot findings above are unchanged._

_Update (2026-12-03, [#18619](https://github.com/developing-today/code/issues/18619)): the iroh adapter has landed. `session_roundtrip` now also serves the same hub over the real `/id-world/1` protocol on a loopback iroh endpoint with relays off, joins with a guest capability and measures chat-frame round trips, so its `iroh` cell is `measured` in every build. A first smoke run (`--quick`, 60 round trips, GitHub-hosted runner, not a reference-class machine) gave a 497 µs median round trip and a 765 µs join. That is a loopback smoke figure, not an S1 baseline. Relayed iroh, the SSH-exec adapter and the two-machine run remain open on #18619._

_Update (2026-12-03, [#18619](https://github.com/developing-today/code/issues/18619)): the SSH-exec adapter has landed. `session_roundtrip` now also serves the same hub with the world SSH server on a loopback port, opens a frame session over an exec channel, joins with a guest capability and measures chat-frame round trips. Its `ssh-exec` cell is `measured` in `ssh`-feature builds. A first smoke run (`--quick --features ssh`, 60 round trips each, GitHub-hosted runner, not a reference-class machine) gave a 528 µs median round trip and a 139 µs join over SSH exec. In the same run, iroh gave 576 µs and a 736 µs join. These are loopback smoke figures, not S1 baselines. Relayed iroh and the two-machine run remain open on #18619._

_Update (2026-12-03, [#18619](https://github.com/developing-today/code/issues/18619), [S1 run 47179398320](https://github.com/developing-today/code/actions/runs/47179398320)): the direct `id-bench` workflow on main SHA `66a803760293` built web assets, passed the benchmark adapter and chat-pacing tests, and recorded all four loopback transport cells at S1. The run is `ci-runner` class; the join medians and 500-sample RTT medians are in the table above, with the raw matrix and log under `benches/results/2026-12-03T19-31Z-world-transport-s1-ci/`. The first attempts exposed two harness defects: the S1 sender exceeded the default chat rate, and the WebSocket adapter's join frame lacked a capability. The benchmark now paces sends below the rate limit, surfaces error frames with a timeout, and joins WebSocket with a guest capability. The real two-machine run and fleet-laptop reference baseline remain outstanding._

## Reflection: what a routine user would want next

- **After 3 months**: an agent or script author wants a JSON HTTP door that holds a session and pushes frames, and a description they can generate a client from. Today they must reverse-engineer the WebSocket frames from the contract file.
- **After 1 year**: people on restrictive networks want the same world over whatever gets through: HTTPS when UDP is blocked, the relay when hole punching fails, and resume after a phone changes networks without losing their place.
- **After 2 years**: operators want to choose which carriers a world accepts and at what security tier, and to see per-carrier latency for their own users.
- **After 5 years**: worlds are reached through carriers nobody built for (federation, mail, buses), and the guarantee users rely on is that a capability and the world's history mean the same thing on every one of them. The held, carrier-independent session and the per-carrier declaration are what make that guarantee checkable.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0458 to IDEA-0467; IDEA-0454 (this audit) is updated to point here.

| ID        | Idea                                                                                                                                                                                                                                              |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0458 | Hold world sessions on the server, keyed by session ID with a last-seen sequence, so frames can enter and leave by different carriers and a dropped connection resumes.                                                                           |
| IDEA-0459 | A JSON-bodied HTTP door for world sessions: POST frames as JSON, receive by SSE with `Last-Event-ID` resume and 15-second keepalive comments, built on the held session.                                                                          |
| IDEA-0460 | Implement the declared long-poll mode on the held session with a 30-second request timeout.                                                                                                                                                       |
| IDEA-0461 | Publish an OpenAPI description of the world HTTP routes, generated from the code, beside the shell contract.                                                                                                                                      |
| IDEA-0462 | Server keepalive pings on `/ws/world` so idle agents and proxies do not drop the session before the idle timeout.                                                                                                                                 |
| IDEA-0463 | Add the HTTPS carrier to the shell contract's transport list once it holds sessions, and test it against the recorded shell transcripts.                                                                                                          |
| IDEA-0464 | Run the Telnet, Gopher, Gemini and semantic-HTML listeners as world-session carriers, or declare in the world's capability statement that those platforms are not the same world.                                                                 |
| IDEA-0465 | Apply the carrier security tier to world joins, so a world can require a minimum tier or allow only read-only access below one.                                                                                                                   |
| IDEA-0466 | Transport adapters for the `world_bench` harness (iroh direct and relayed, WebSocket, SSH exec) and measured per-carrier baselines.                                                                                                               |
| IDEA-0467 | A GraphQL read surface over records, documents and graph queries, with subscriptions carried as `graphql-transport-ws` on the held session, filtered by the querier's capability; evaluate against Track C's query-language work before building. |

## Candidate issues

Checked against open issues on 2026-12-02. #5811 (closed) designed the HTTPS fallback; [#5674](https://github.com/developing-today/code/issues/5674) and [#13929](https://github.com/developing-today/code/issues/13929) remain the umbrella designs, so these were filed as implementation issues rather than new designs.

1. [#18618](https://github.com/developing-today/code/issues/18618): **the HTTPS fallback holds no session and its SSE stream is empty** (IDEA-0458, IDEA-0459, IDEA-0463). Includes the inferred 64-frame stall, which the first test should confirm or rule out.
2. [#18619](https://github.com/developing-today/code/issues/18619): **transport adapters for the world benchmark harness** (IDEA-0466).
3. [#18620](https://github.com/developing-today/code/issues/18620): **keepalive pings on the world WebSocket** (IDEA-0462).
4. [#18621](https://github.com/developing-today/code/issues/18621): **the protocol listeners bypass the world session** (IDEA-0464, IDEA-0465), which needs Track D's specialization declarations before it can be closed by declaration rather than code.
5. [#18622](https://github.com/developing-today/code/issues/18622): **an OpenAPI description for the world HTTP routes** (IDEA-0461), which also settles the inconsistent admin-secret header.
6. GraphQL (IDEA-0467) stays an inventory entry until Track C reports, so it does not start a third query surface by accident.

The book's reference chapters also disagreed with the code; this pass corrected them: [The web UI](../reference/web-ui.md) now says the fallback's SSE stream is not implemented, and [WebSocket protocols](../reference/websockets.md) lists all five sockets.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`).
- **Web Wasm ABI v1 & native stdio platform:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies the browser Wasm contract (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, `12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), while [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, with `5`-`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.

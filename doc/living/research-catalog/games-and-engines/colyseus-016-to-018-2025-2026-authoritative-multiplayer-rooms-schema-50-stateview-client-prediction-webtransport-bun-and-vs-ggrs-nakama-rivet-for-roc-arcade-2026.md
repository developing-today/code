# Colyseus 0.16 to 0.18 (2025–Nov 2026): Authoritative Multiplayer Rooms, Schema 5.0, `StateView`, Built-In Client Prediction & Lag Compensation, WebTransport, Bun, and vs. GGRS, Nakama, and Rivet for ROC Arcade (`#28437`)

- **Catalog Lane**: `games-and-engines` (Research Library Lane 1)
- **Last Verified**: `2026-12-30`
- **Primary Upstream**: [Colyseus 0.18 Release Notes](https://colyseus.io/blog/colyseus-018-is-here/) | [Colyseus 0.17 Release Notes](https://colyseus.io/blog/colyseus-017-is-here/) | [Colyseus 0.16 Release Notes](https://colyseus.io/blog/colyseus-016-is-here/) | [Colyseus Tunnel Announcement](https://colyseus.io/blog/colyseus-tunnel/) | [Colyseus Prediction Playground](https://github.com/colyseus/prediction-playground) | [Colyseus Documentation](https://docs.colyseus.io/)
- **License**: MIT (free, open-source, self-hostable; optional Colyseus Cloud hosting from \$15/mo per location)
- **Linked Issues**: `Refs #20785`, `Refs #28437`

---

## 1. Executive Summary & Architectural Thesis

**Colyseus** (created by Endel Dreyer) is an **MIT-licensed**, Node.js/Bun TypeScript framework for **server-authoritative multiplayer game rooms** with automatic binary delta state synchronization, matchmaking, and multi-engine client SDKs (stable: TypeScript, React, Unity, Defold, Haxe, Construct 3, Flutter FFI; alpha: Godot, GameMaker, C Native SDK) ([Colyseus Overview](https://colyseus.io/)).

Between February 2025 and November 2026 (`0.16.0` → `0.17.0` → **`0.18.x`**, up to `0.18.12`, positioned as the final release before `1.0`), Colyseus closed its historical gap for fast-paced action games and full-stack developer experience:

1. **Built-in Client-Side Prediction, Rollback Reconciliation & Lag Compensation (`0.18`, `2026-08-20`)**: Historically, Colyseus excelled at turn-based, social, and mid-tempo rooms but forced teams to hand-roll action netcode. `0.18` adds a shared fixed-timestep `step()` loop where the server stays authoritative while clients run local prediction, input replay reconciliation, remote-entity interpolation, dead reckoning, and server-side hit-test rewind (`allowRewindState`, `lastSeenBy`), validated across 12 open-source labs in `colyseus/prediction-playground` ([0.18 Release](https://colyseus.io/blog/colyseus-018-is-here/), [Prediction Playground](https://github.com/colyseus/prediction-playground)).
2. **Schema 5.0 & `StateView` Per-Client Filtering (`0.16` → `0.18`)**: `0.16` replaced `@filter()` with **`StateView`** for per-client visibility (fog-of-war, private hands, LOD), and `0.18` introduced **Schema 5.0** with a decorator-free `schema({ x: t.number().default(0) }, "Player")` builder, a strict 63-field-per-Schema startup guard (preventing silent field-64 production desyncs), and removal of legacy `@colyseus/fossil-delta-serializer`.
3. **Resilience, Full-Stack Type Safety & Persistence (`0.17` → `0.18`)**: `0.17` (`2026-02-06`) added automatic reconnection (`onDrop` / `allowReconnection` / `onReconnect` with handshake skipping), `defineServer()` full-stack TS typing across rooms/messages/Zod HTTP routes, `QueueRoom` matchmaking, `maxMessagesPerSecond` rate limiting, and `selectByLatency(endpoints)`. `0.18` added **`@colyseus/database`** (Drizzle ORM on SQLite or PostgreSQL, reusable as matchmaking driver) and **`@colyseus/admin`** (beta multi-process room inspector + RBAC console).
4. **Transport & DevX Modernization (`2025–Nov 2026`)**: Experimental **WebTransport (QUIC)** with `client.sendUnreliable()` (`0.16`), Bun WebSockets (`@colyseus/bun-websockets`), first-class Vite HMR integration (`colyseus/vite`, `2026-04-10`), and **`@colyseus/tunnel`** (`2026-11-23`) for instant HTTPS/WS/WebTransport playtesting from localhost via QR code ([Colyseus Tunnel](https://colyseus.io/blog/colyseus-tunnel/)).

For **`developing-today/code`** (**ROC Arcade Catalog `#28437`**, `id`, `fleet`): Colyseus `0.18` is **not** a replacement for **P2P deterministic rollback netcode (`GGRS` / `GGPO` / `Easel`)** in 2-player fighting or twitch arcade games where zero-server-cost peer-to-peer and frame-exact determinism dominate. However, for **3+ to 50-player browser/Defold/mobile arcade games** (party games, co-op survival, RTS fog-of-war, leaderboards/lobbies, anti-cheat authoritative scoring, and Discord Embedded Activities), self-hosted MIT Colyseus `0.18` on `fleet` (or Bun) provides a far lighter, lower-ceremony stack than Nakama while avoiding Photon's per-CCU fees.

---

## 2. Verified Release Timeline (`0.16` through `0.18.12`, 2025–Nov 2026)

| Release                            | Date         | Verified Highlights & Breaking Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| :--------------------------------- | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.16.0`**                       | `2025-02-18` | Introduced **`StateView`** (per-client visibility, fog-of-war, private fields; deprecating/removing `@filter()`/`@filterChildren()`); experimental **WebTransport (QUIC)** with `client.sendUnreliable()`; direct Room class properties (`state`, `patchRate`, `maxClients`, `autoDispose`); `onAuth(client, options, context)`; custom byte-level encoding/decoding APIs ([0.16 Blog](https://colyseus.io/blog/colyseus-016-is-here/)).                                                                                                                                                                  |
| **`0.17.0`**                       | `2026-02-06` | Automatic reconnection (`onDrop`, `allowReconnection`, `onReconnect`, client handshake skip); unified **`defineServer()`** with end-to-end TypeScript typing; Zod-validated HTTP routes (`createEndpoint`/`createRouter`); `QueueRoom` matchmaking; `maxMessagesPerSecond` rate limiting; `room.ping()` & `selectByLatency(endpoints)`; `@colyseus/sdk/debug` inspector. Breaking: `onLeave(client, code)` takes numeric close code ([0.17 Blog](https://colyseus.io/blog/colyseus-017-is-here/)).                                                                                                        |
| **Vite Plugin**                    | `2026-04-10` | First-class `colyseus/vite` integration for unified client/server builds and HMR ([Colyseus Blog](https://colyseus.io/blog/)).                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| **`0.18.0`**                       | `2026-08-20` | Final milestone before `1.0`: **built-in client-side prediction, rollback reconciliation, interpolation, dead reckoning & server lag compensation**; **Schema 5.0** (`schema({ ... })` builder, strict 63-field cap); request/response messaging (`room.request()`); **`@colyseus/database`** (Drizzle ORM on SQLite/PostgreSQL) & **`@colyseus/admin`** (beta); per-password salted `@colyseus/auth` (breaking pre-0.18 hashes); Playground endpoints 404 in prod by default; removed `client.id` and `@colyseus/fossil-delta-serializer` ([0.18 Blog](https://colyseus.io/blog/colyseus-018-is-here/)). |
| **`0.18.12` + `@colyseus/tunnel`** | Nov 2026     | Flutter FFI package `colyseus ^0.18.12` on pub.dev (`2026-11-11`); **`@colyseus/tunnel`** (`2026-11-23`) shares localhost HTTP/WS/WebTransport on `*.play.colyseus.dev` with mobile QR code and automatic `.env`/`.git` blocking (routes via San Francisco relay—playtests only, not latency benchmarks) ([Tunnel Blog](https://colyseus.io/blog/colyseus-tunnel/)).                                                                                                                                                                                                                                      |

---

## 3. Deep Technical Architecture & Failure Modes

### 3.1 Binary Delta Sync (`@colyseus/schema` 5.0) & `StateView`

Each Colyseus `Room` owns an authoritative in-memory `Schema` tree mutated at a fixed simulation tick and broadcast as compact binary patches at `patchRate` (e.g., 10–60 Hz).

- **Schema 5.0 ergonomic & safety fixes (`0.18`)**: Moving from legacy TypeScript decorators (`@type("number")`) to explicit `schema({ x: t.number().default(0) }, "Player")` removes experimental-decorator toolchain fragility across Vite/Bun/esbuild. Enforcing a **63-field cap per Schema** at startup closes a long-standing silent-desync footgun on field 64.
- **`StateView` trade-offs**: Enables server-side fog-of-war (demonstrated in _Fable of War_, a 50-player RTS room) and hidden card hands without leaking state to cheating clients. **Caveat**: Colyseus explicitly warns that `StateView` is **not yet optimized for very large datasets**—rooms with thousands of dynamically filtered entities should partition spatial grids or cap per-room entity counts ([0.16 Blog](https://colyseus.io/blog/colyseus-016-is-here/)).

### 3.2 Authoritative Prediction, Reconciliation & Lag Compensation (`0.18`)

- **Shared `step()` model**: Developers write a fixed-timestep simulation step shared between server and client. Local inputs apply immediately on the next frame; when authoritative server state arrives, the client rewinds and replays unacknowledged inputs while smoothing corrections. Remote entities interpolate smoothly behind a small jitter buffer.
- **Lag compensation (`allowRewindState` / `lastSeenBy`)**: For hitscan/action games (demonstrated in _ColyStrike_ FPS and _Colyseus Karts_ at 200 ms injected latency), the server rewinds target hitboxes to the timestamp the shooter actually rendered, while clamping malformed client inputs before simulation code reads them ([Prediction Playground](https://github.com/colyseus/prediction-playground)).
- **Transport caveat (TCP head-of-line blocking vs. WebTransport)**: Default Colyseus transport remains **WebSockets over TCP**, which suffers head-of-line blocking on lossy mobile/Wi-Fi networks. Experimental **WebTransport (QUIC)** (`0.16`) unlocks unreliable datagrams (`client.sendUnreliable()`), but browser/proxy support and non-web native SDK parity remain less mature than WebSockets.

### 3.3 Failure Modes, Security & Cross-Platform Realities

- **Single-threaded Node.js/Bun room bottleneck**: Each Room runs on the JS event loop. Heavy physics or 50+ player pathfinding inside one Room can stall `patchRate` jitter; horizontal scaling distributes _rooms across processes/machines_ (using Redis/Postgres matchmaking driver), not a single room across CPU cores.
- **SDK maturity split**: TypeScript, React, Unity, Defold, Haxe, and Construct 3 SDKs are marked **stable**, whereas **Godot, GameMaker, and C (Native SDK)** remain **alpha** as of late 2026 ([Colyseus FAQ](https://colyseus.io/)). For Rust/Roc native clients, there is no official stable Rust SDK yet (bridging requires the alpha C SDK or a custom WebSocket/Schema client).
- **Auth & dev-endpoint hygiene**: Upgrading pre-0.18 `@colyseus/auth` deployments requires preserving `AUTH_SALT` and forcing password resets due to the new per-password salting scheme. Never expose `@colyseus/playground` or `@colyseus/admin` without an auth guard in production.

---

## 4. Comparison vs. Multiplayer & Netcode Alternatives (2026)

| Dimension                   | **Colyseus `0.18`**                                                | **GGRS / GGPO / Easel**                                     | **Nakama `3.35` (Heroic Labs)**                               | **Rivet / RivetKit (`2025–2026`)**                           |
| :-------------------------- | :----------------------------------------------------------------- | :---------------------------------------------------------- | :------------------------------------------------------------ | :----------------------------------------------------------- |
| **License**                 | **MIT**                                                            | MIT / Apache-2.0                                            | Apache-2.0 (core)                                             | Apache-2.0                                                   |
| **Topology**                | Server-authoritative rooms (Node.js / Bun)                         | P2P mesh (WebRTC/UDP) or lightweight relay                  | Authoritative Go server + CockroachDB/Postgres                | Portable stateful Actors (Node/Bun/Workers/BYOC)             |
| **Netcode Model**           | Binary delta sync + built-in prediction/lag comp                   | Deterministic input rollback (frame-exact)                  | Custom authoritative match loop (Go/TS/Lua)                   | Custom actor RPC + WebSockets/SSE                            |
| **Anti-Cheat & Fog of War** | **Strong** (`StateView` + server authority)                        | Weak (all peers hold full state)                            | **Strong** (server-authoritative)                             | **Strong** (server-authoritative)                            |
| **Meta-Game Services**      | Basic (`@colyseus/database` + `@colyseus/admin`)                   | None (match netcode only)                                   | **Full** (friends, clans, wallets, tournaments, leaderboards) | Modular (lobbies, auth, actors, hibernation)                 |
| **Best Fit for ROC Arcade** | 3–50p browser/Defold/mobile action, party, RTS, Discord Activities | 2–4p twitch/fighting/retro arcade (`WASM-4`, `Bevy`, `Roc`) | Live-ops meta-game backend for large persistent titles        | Serverless/scale-to-zero stateful game rooms on `fleet`/edge |

Cross-references in this catalog:

- [GGRS & Wasm Deterministic Rollback Netcode (2025–2026)](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)
- [GGRS & Matchbox Rollback Over WebRTC for Rust & Wasm](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md)
- [Easel Dec 2026 Incremental Rollback Netcode vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
- [GGPO Rollback Netcode Determinism & Audio Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
- [Defold 1.12 HTML5/Wasm & WebGPU Backend](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [WASM-4 & Firefly Zero Fantasy Consoles & Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [YNOproject Wasm Multiplayer Overlay & GPL/AGPL Boundary](./ynoproject-ynoengine-ynoserver-easyrpg-wasm-multiplayer-overlay-badges-and-gpl-agpl-boundary-for-roc-arcade-2026.md)

---

## 5. Concrete Relevance & Actionable Ideas for ROC Arcade (`#28437`) & `fleet`

1. **Clear Netcode Split for ROC Arcade Catalog (`#28437`)**:
   - **2–4p twitch/fighting/retro arcade games** (especially Roc/Rust/Wasm cartridges): use **GGRS / deterministic rollback** over WebRTC/Iroh for zero-server-cost play and frame-exact feel.
   - **Multi-player party, co-op, RTS fog-of-war, or authoritative-leaderboard web/Defold games**: adopt **Colyseus `0.18`** (MIT, Bun WebSockets + `@colyseus/database` on PostgreSQL/SQLite) hosted on `fleet` Kubernetes/Cloud Run, reusing the official stable **TypeScript** and **Defold** SDKs.
2. **Discord Activity & Instant Mobile Playtesting**:
   - Colyseus's single-origin Vite + WebSocket/WebTransport design and `@colyseus/tunnel` QR workflow align well with rapid mobile/Discord Activity playtesting (keep latency benchmarks off the San Francisco preview tunnel and run them against local LAN or `fleet` nodes).
3. **Watch the Alpha C Native SDK for Roc/Rust Interop**:
   - Track the stabilization of Colyseus's C Native SDK before investing in a custom Roc/Rust Schema 5.0 wire client; for pure-Rust authoritative servers on `fleet`, compare against **RivetKit** or custom `axum`/QUIC rooms.

---

## 6. Verification & Primary Sources

- **Colyseus `0.18` Release Notes (`2026-08-20`)**: [https://colyseus.io/blog/colyseus-018-is-here/](https://colyseus.io/blog/colyseus-018-is-here/)
- **Colyseus `0.17` Release Notes (`2026-02-06`)**: [https://colyseus.io/blog/colyseus-017-is-here/](https://colyseus.io/blog/colyseus-017-is-here/)
- **Colyseus `0.16` Release Notes (`2025-02-18`)**: [https://colyseus.io/blog/colyseus-016-is-here/](https://colyseus.io/blog/colyseus-016-is-here/)
- **Colyseus Tunnel Announcement (`2026-11-23`)**: [https://colyseus.io/blog/colyseus-tunnel/](https://colyseus.io/blog/colyseus-tunnel/)
- **Colyseus Prediction Playground (12 Open-Source Labs)**: [https://github.com/colyseus/prediction-playground](https://github.com/colyseus/prediction-playground)
- **Colyseus Framework, Pricing & SDK Matrix**: [https://colyseus.io/](https://colyseus.io/) | [https://colyseus.io/pricing/](https://colyseus.io/pricing/) | [https://docs.colyseus.io/](https://docs.colyseus.io/)
- **Flutter `colyseus ^0.18.12` Package (`2026-11-11`)**: [https://pub.dev/packages/colyseus](https://pub.dev/packages/colyseus)

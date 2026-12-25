# LiveStore (`livestorejs/livestore`, 2025–2026): Event-Sourced Reactive SQLite, Cloudflare Durable Objects Sync, and the July 2026 Licensing Shift

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [LiveStore Event Sourcing vs. CRDTs (`Automerge` / `Loro` / `Jazz`) for Local-First Apps (Starter)](./livestore-event-sourcing-vs-crdt-local-first-starter.md)
  - [Jazz (`garden-co/jazz`): CoValues, `cojson` & E2EE Local-First CRDTs](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md) _(in b039)_

## 1. Executive Summary & Scope

**LiveStore** (`livestorejs/livestore`) is a TypeScript-first local-first state management framework that pairs a **reactive client-side SQLite database** with a **built-in Git-like event-sourcing sync engine**. Rather than using CRDTs directly, LiveStore models mutations as immutable domain **events** (analogous to Redux actions) replayed through deterministic **materializers** (analogous to Redux reducers) into local SQLite tables—syncing out of the box via self-hosted **Cloudflare Workers + Durable Objects (`@livestore/sync-cf`)** or ElectricSQL (`@livestore/sync-electric`). Crucially for open-source evaluation, LiveStore remains in **beta** as of late 2026 and tracked a **July 2026 licensing epic (`#1511`, `0.4.0`)** to transition future releases from Apache-2.0 to a size-gated source-available license (with prior releases remaining Apache-2.0).

## 2. Architecture & Design Mechanics

- **Dual Local SQLite Databases**: By default, every LiveStore client maintains two local SQLite databases:
  1. **Event Log Database**: Append-only log of local and synced domain events.
  2. **State Database**: Materialized relational tables produced deterministically by running event materializers; queried via LiveStore's typed query builder or raw SQL (with explicit result schemas and immutable read-only query outputs).
- **Git-Like Push/Pull Sync Engine**: Instead of peer-to-peer gossip, LiveStore synchronizes events through a central authoritative sync backend using a Git-style push/pull model (rebasing local uncommitted events on top of pulled canonical server events and re-materializing affected SQLite state).
- **Self-Hosted Sync Providers**: LiveStore does not lock users into a proprietary managed cloud. Official self-hosted sync adapters include:
  - **`@livestore/sync-cf`**: Uses **Cloudflare Durable Objects** for WebSocket connectivity and persists events directly inside the Durable Object's built-in SQLite storage (with Cloudflare D1 optional).
  - **`@livestore/sync-electric`**: Integrates with ElectricSQL over HTTP push/pull with long-polling.
- **Multi-Platform Adapters**:
  - **Web**: Persists via **OPFS** (Origin Private File System); automatically falls back to in-memory storage in Safari/Firefox private browsing.
  - **Mobile (iOS/Android)**: `@livestore/adapter-expo` for React Native / Expo.
  - **Server / Edge / Desktop**: Node.js, Bun, Deno, `@livestore/adapter-cloudflare` (stateful Workers/DOs), and Electron/Tauri via the web adapter (native desktop adapter tracked upstream).
  - **UI Bindings**: React, Vue, Solid, Svelte, and custom elements.

## 3. History & 2025–2026 Evolution

- **2024–2025**: Evolved from Riffle/Overtone local-first reactive SQLite research into the public Apache-2.0 `livestorejs/livestore` TypeScript monorepo with OPFS Wasm SQLite and Cloudflare Durable Objects sync.
- **2026 (`0.4.0` & Licensing Epic `#1511`)**:
  - Continued active development across web, Expo, and Cloudflare Workers adapters while explicitly stating on its project status page (as of late 2026) that LiveStore is **in beta and not yet ready for all production scenarios**.
  - **July 27, 2026 — Licensing Transition (`#1511`)**: Opened an epic to adopt a **size-gated source-available license** for future releases (`0.4.0+`), while confirming that past releases remain Apache-2.0.

## 4. Design Trade-Offs & Failure Modes

| Dimension                                 | Strength                                                                                 | Trade-Off / Failure Mode                                                                                                                                   |
| :---------------------------------------- | :--------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Event Sourcing + SQLite Materializers** | Full SQL joins/aggregations, deterministic state rebuilds, clean Redux-like mental model | Not a true decentralized P2P CRDT; requires a central sync authority to order canonical events (Git-like rebase conflicts must be handled by event design) |
| **Cloudflare Durable Objects Sync**       | Zero-ops, globally edge-deployed sync with DO SQLite persistence (`@livestore/sync-cf`)  | Single-DO throughput limits per room/tenant; no built-in end-to-end encryption (unlike Jazz CoValues) unless layered at the event payload level            |
| **Web OPFS + Wasm SQLite**                | Instant synchronous local SQL queries with zero network latency                          | Adds a few hundred KB to web bundles; private browsing in Safari/Firefox falls back to ephemeral in-memory storage                                         |
| **Licensing Risk (`#1511`, Jul 2026)**    | Prior releases remain Apache-2.0                                                         | Planned shift to a **size-gated source-available license** (`0.4.0+`) introduces commercial/compliance friction compared to pure MIT/Apache-2.0 stacks     |
| **Maturity**                              | Strong DX and multi-framework adapters                                                   | Officially beta in late 2026; schema/materializer migrations and large-event-log compaction require careful validation before production                   |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - Dual SQLite architecture (state DB + event log DB), Redux-style event/materializer model, Git-like push/pull sync, `@livestore/sync-cf` (Cloudflare Durable Objects + DO SQLite, optional D1), `@livestore/sync-electric`, OPFS web persistence with private-browsing in-memory fallback, `@livestore/adapter-expo`, `@livestore/adapter-cloudflare`, beta status, and "few hundred kB" bundle overhead are directly verified from LiveStore documentation summaries ([Repo Roundup / LiveStore Docs audit, read Nov 16, 2026](https://www.thegnar.com/blog/repo-roundup-june-2nd)).
  - The July 27, 2026 licensing epic (`0.4.0`, size-gated source-available license for future releases; past releases stay Apache-2.0) is directly verified on GitHub ([`livestorejs/livestore#1511`](https://github.com/livestorejs/livestore/issues/1511)).
- **Speculation / Open Questions**:
  - Final revenue/team-size thresholds of the proposed source-available license and timeline for exiting beta / shipping a native Tauri/Rust adapter.

## 6. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers & Web**: First-class target via `@livestore/sync-cf` and OPFS Wasm SQLite.
- **Android**: Supported via `@livestore/adapter-expo` (React Native/Expo), not as a native Rust/Kotlin library—limiting direct adoption in non-JS Android or Rust-core apps.

## 7. Relevance to `developing-today/code` (`id`, `Super`, `Launchpad`, Cloudflare)

- **Architectural Pattern to Borrow (Without License Risk)**: LiveStore's **dual-SQLite (event log + materialized state) + Cloudflare Durable Object SQLite push/pull** pattern is a clean, pragmatic alternative to complex CRDTs for structured relational apps (`Super`, `Launchpad`) where a single Durable Object can serialize canonical event ordering per workspace.
- **Licensing & Language Guardrail**: Because of the **July 2026 source-available license shift (`#1511`)**, beta status, and TypeScript-only runtime, `developing-today/code` should **not** take a hard dependency on LiveStore `0.4.0+` without a license review—instead preferring permissive Apache-2.0/MIT Rust-native building blocks (`SQLite`/`Turso` + `Automerge`/`Loro` or custom DO event logs).

## 8. Primary Citations

1. [LiveStore Licensing Epic (`livestorejs/livestore#1511`, Jul 27, 2026)](https://github.com/livestorejs/livestore/issues/1511)
2. [LiveStore Architecture, Sync Providers & Platform Adapters Audit (Docs read Nov 16, 2026)](https://www.thegnar.com/blog/repo-roundup-june-2nd)
3. [GitHub `sync-engine` Topic — LiveStore Repository Metadata](https://github.com/topics/sync-engine)

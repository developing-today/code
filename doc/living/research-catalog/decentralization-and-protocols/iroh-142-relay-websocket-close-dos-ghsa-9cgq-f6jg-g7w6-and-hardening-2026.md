# `iroh` 1.4.2 Security Advisory (`GHSA-9cgq-f6jg-g7w6`): Non-Home Relay WebSocket-Close DoS & Upgrade Floor (Nov–Dec 2026)

- **Slug**: `iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026`
- **Category**: P2P Relay Transport Security & Availability Hardening
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [`iroh` 1.4.2 Minimum Dependency Floor & Relay Timeout Gate for `id` Starter](./iroh-142-dependency-floor-and-relay-timeout-gate-for-id-starter.md)
  - [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On **November 18, 2026**, n0 published **`GHSA-9cgq-f6jg-g7w6`** (Moderate severity, High Availability impact; discovered by Anthropic's OSS Scanner as `ANT-2026-VLPHAYRL`) affecting **`iroh < 1.4.2`** ([GHSA-9cgq-f6jg-g7w6](https://github.com/n0-computer/iroh/security/advisories/GHSA-9cgq-f6jg-g7w6)). Any `iroh` endpoint in default configuration that dials an untrusted peer ticket or published address pointing to an attacker-controlled **non-home relay** can have its **entire relay transport permanently wedged**—silently, with **zero logs above debug level**—until the application destroys and recreates the `Endpoint`. **`iroh 1.4.2`** resolves the defect; there are no configuration workarounds other than upgrading or never dialing untrusted addresses.

## 2. Root Cause & Failure Mechanics

1. **Trigger**: The application dials a peer whose ticket or published endpoint address names an attacker-controlled non-home relay.
2. **Unbounded Close Wait**: When the `iroh` endpoint later closes that idle non-home relay connection, it waits for the remote server to complete the **WebSocket close handshake without a timeout**, while stopping service of internal relay-actor requests.
3. **Silent Global Relay Lockup**: If the malicious relay ignores the WebSocket close frame and holds the TCP socket open, the actor blocks forever. The very next send to any relay without an active connection permanently stalls the endpoint's relay handling:
   - The endpoint **cannot dial new peers** via any relay.
   - The endpoint **cannot answer inbound peers** reaching it via its own home relay.
   - Existing connections **can no longer send on relay paths** (only already-established direct UDP paths keep working).
   - **Observability Gap**: Nothing is logged above `debug` level, making production triage opaque.

## 3. Ecosystem Ripple Effect (Late 2026)

- **Downstream Pin Lag**: Both **`iroh-blobs` `0.104.1`/`0.105.0`** (Nov 4–13, 2026) and **`p2panda` `v0.8.0`** (Nov 10, 2026) bumped `iroh` to **`1.4.1`**—one patch _below_ the `1.4.2` fix ([iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)). Any workspace using `iroh` via transitive crates must explicitly enforce **`iroh >= 1.4.2`** in `Cargo.lock` / `cargo deny`.

## 4. Concrete Relevance to `developing-today/code`

- **Immediate `id` & `fleet` Guardrail**: Add a `cargo-deny` / CI minimum-version check forbidding `iroh < 1.4.2` across all `developing-today/code` crates, especially any `id` node accepting user-supplied `BlobTicket`/`NodeTicket` strings from untrusted peers.
- **Relay Watchdog**: Even on `1.4.2+`, monitor home-relay round-trip heartbeats in `id` health telemetry so silent relay-actor stalls cannot hide behind `debug`-only logs.

## 5. Primary Citations

- [GHSA-9cgq-f6jg-g7w6: `iroh` relay that ignores WebSocket close can stop all of an endpoint's relay traffic (Nov 18, 2026)](https://github.com/n0-computer/iroh/security/advisories/GHSA-9cgq-f6jg-g7w6)
- [n0-computer/iroh-blobs CHANGELOG.md (showing `iroh 1.4.1` bump prior to `1.4.2`)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)

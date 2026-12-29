# `iroh` 1.4.2 Minimum Dependency Floor & Relay Timeout Gate for `id`

- **Slug**: `iroh-142-dependency-floor-and-relay-timeout-gate-for-id-starter`
- **Category**: P2P Supply-Chain Security & Relay Availability
- **Lane**: `decentralization-and-protocols` (`am-catalog-promotion-124951`)
- **Status**: `r2` (Deep Research Article)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Related Items**:
  - [`iroh` 1.4.2 Security Advisory (`GHSA-9cgq-f6jg-g7w6`)](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On November 18, 2026, `n0-computer` disclosed **`GHSA-9cgq-f6jg-g7w6`** (Moderate severity, High Availability impact; reported via Anthropic's OSS Scanner as `ANT-2026-VLPHAYRL`) affecting all **`iroh < 1.4.2`** releases ([GHSA-9cgq-f6jg-g7w6](https://github.com/n0-computer/iroh/security/advisories/GHSA-9cgq-f6jg-g7w6)). Because an attacker-controlled non-home relay can silently wedge an `iroh` endpoint's **entire** relay actor by ignoring a WebSocket close handshake while holding TCP open—with **zero logs above `debug` level** and **no runtime config workaround**—`developing-today/code` must enforce `iroh >= 1.4.2` as a hard workspace supply-chain floor (`Cargo.toml` + `deny.toml`) and pair it with an adversarial mock-relay close-timeout regression test in `id` CI.

## 2. Vulnerability Mechanics & Failure Model

As detailed in the companion advisory analysis ([`iroh` 1.4.2 Security Advisory](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)), the fault is a single-actor head-of-line deadlock:

1. **Untrusted Peer Dial**: An `id` node (desktop, Android, or browser `iroh-web`) dials a peer ticket or DNS/Pkarr record containing an attacker-specified non-home relay URL.
2. **Idle Teardown Without Timeout**: When the non-home relay connection becomes idle and `iroh < 1.4.2` initiates WebSocket shutdown, the internal relay actor awaits the peer's WebSocket close frame **unboundedly** while suspending service of other relay-actor requests.
3. **Global Relay Blackout**: Any subsequent send to a relay without an already-warm connection blocks indefinitely:
   - Outbound dials to _unrelated_ healthy peers via relays stall permanently.
   - Inbound connections arriving on the node's own **home relay** go unanswered.
   - Browser Wasm clients (`iroh-web`), which are **strictly relay-only** over WebSocket ([Iroh 1.0 Self-Hosted Relays](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)), suffer total network isolation until the `Endpoint` is torn down and recreated.

## 3. Supply-Chain Floor Enforcement Plan (`Cargo.lock` & `cargo-deny`)

Answering Open Question 1: enforcing the floor across `id`, `iroh-blobs`, and transitive P2P crates (`p2panda-net`, `iroh-gossip`) requires three layered CI checks so a transitive dependency cannot silently pull a vulnerable `iroh < 1.4.2` or duplicate crate version into `Cargo.lock`:

### 3.1 Workspace Version Floor (`Cargo.toml`)

Pin workspace dependencies to `iroh = ">=1.4.2"` (and aligned `iroh-relay` / `iroh-base` versions) and verify resolution with:

```bash
cargo tree -i iroh --duplicates
```

### 3.2 Hard Ban Rule (`deny.toml`)

Add an explicit version-range ban in `deny.toml` so `cargo deny check bans` fails CI immediately if any workspace member or transitive crate resolves `iroh < 1.4.2`:

```toml
[bans]
multiple-versions = "deny"
deny = [
    { crate = "iroh@<1.4.2", reason = "GHSA-9cgq-f6jg-g7w6: unbounded non-home relay WebSocket close DoS" },
    { crate = "iroh-relay@<1.4.2", reason = "Keep iroh-relay aligned with iroh >= 1.4.2 close-timeout fix" },
]
```

### 3.3 `cargo-audit` Advisory Gate

Run `cargo audit --deny warnings` in `Fleet` CI so RustSec / GHSA advisories (`GHSA-9cgq-f6jg-g7w6`) block PR merges automatically even if `deny.toml` rules are refactored.

## 4. Adversarial Mock-Relay Regression Test Design

Answering Open Question 2: dependency floors prevent accidental downgrades, but an integration test verifies the _behavioral_ invariant directly against future regressions or custom `iroh-relay` patches:

| Test Phase      | Action                                                                                                                                                                           | Assertion / Bound                                                                                                     |
| :-------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| **1. Setup**    | Spawn a local healthy home `iroh-relay` (Relay A) and a local adversarial TCP/WebSocket mock relay (Relay B) on loopback                                                         | Both endpoints connect cleanly to Relay A; direct UDP disabled to force relay path                                    |
| **2. Trigger**  | Client dials a dummy peer address advertising Relay B, then drops the dial/connection to trigger idle non-home relay close                                                       | Relay B accepts TCP + WS upgrade, receives WS `Close` frame, **drops the reply**, and keeps the TCP socket open       |
| **3. Recovery** | Immediately after close initiation (and within a strict timeout, e.g., `<= 10 s`), Client dials a healthy Peer C via Relay A and answers an inbound dial from Peer D via Relay A | Both relay dials succeed with bounded latency; `Connection::path_events()` reports healthy home-relay `Selected` path |
| **4. Cleanup**  | Assert zero hung tasks and clean `Endpoint::close()` within `<= 5 s`                                                                                                             | Test passes deterministically without flaky external network access                                                   |

## 5. Defense-in-Depth & Trade-Offs

| Control                                                    | What It Stops                                                                                      | Trade-Off / Limit                                                                                              |
| :--------------------------------------------------------- | :------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| **`iroh >= 1.4.2` floor + `deny.toml`**                    | Eliminates `GHSA-9cgq-f6jg-g7w6` root cause across all peers                                       | Requires lockstep upgrades of `iroh-blobs` / `p2panda-net` if they pin older major/minor `iroh`                |
| **Self-hosted relay allowlist (`RelayMode::Custom`)**      | Prevents `id` endpoints from dialing arbitrary untrusted non-home relays at all                    | Breaks open federation with third-party public `n0` relays unless explicitly opted in                          |
| **Endpoint health watchdog (`Connection::path_events()`)** | Detects wedged relay paths and triggers `Endpoint` recycling if a future transport deadlock occurs | Reactive recovery (drops active streams) rather than root-cause prevention                                     |
| **`EndpointHooks` admission control**                      | Blocks unauthenticated or revoked `EndpointId`s on always-on `id` mesh peers                       | Operates post-relay connection; does not protect against malicious non-home relay servers during outbound dial |

## 6. Cross-Platform, Wasm & Android Implications

- **Browser Wasm (`iroh-web`)**: Because Wasm clients cannot open raw UDP sockets and rely 100% on WebSocket relays, a wedged relay actor is fatal until page reload. Enforcing `iroh >= 1.4.2` in the Wasm crate graph is non-negotiable for `Launchpad` web sync.
- **Android Mobile Lifecycle**: On Android, cellular/Wi-Fi handovers constantly tear down and recreate relay WebSockets. Unbounded close waits exacerbate battery drain and zombie sockets during Doze transitions; the `1.4.2` close timeout directly improves Android reconnect reliability.

## 7. Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| :------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | `GHSA-9cgq-f6jg-g7w6` (published Nov 18, 2026; Moderate severity, High Availability impact; `ANT-2026-VLPHAYRL`) affects `iroh < 1.4.2`; an attacker-controlled non-home relay that ignores WebSocket close frames while holding TCP open silently wedges the endpoint's relay actor with zero logs above `debug`; `iroh 1.4.2` fixes the issue with no config workaround; `Iroh 1.0+` exposes `Connection::path_events()` and `EndpointHooks` for path observability and admission control. |
| **Vendor / Author Claims**       | `n0-computer` confirms upgrading to `iroh >= 1.4.2` is the sole complete remediation when dialing untrusted peer addresses.                                                                                                                                                                                                                                                                                                                                                                  |
| **Speculation / Open Questions** | Current exact `iroh` version pinned inside `developing-today/code`'s root `Cargo.lock` must be verified directly in a full checkout (`cargo tree -i iroh`) since sparse doc-only checkouts do not inspect the `Cargo.lock` blob; exact idle-close timeout constant chosen in `iroh 1.4.2` should be checked when setting the mock-relay integration test's upper bound.                                                                                                                      |

## 8. Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Primary blast radius—`id` nodes exchange peer tickets and sync envelopes across untrusted networks; adding the `deny.toml` ban and adversarial mock-relay test directly hardens `id-sync` availability.
- **`Fleet`**: Runs `cargo deny check bans`, `cargo audit`, and the loopback mock-relay integration test on every PR so a transitive crate bump can never reintroduce `iroh < 1.4.2`.
- **`Launchpad` & `Super`**: Protects browser Wasm (`iroh-web`) and Android clients from silent relay lockups when joining multi-user rooms or fetching remote blobs.
- **`Roc`**: Host platforms linking `id`/`iroh` for P2P asset sync inherit the workspace floor automatically without changing pure Roc application code.

## 9. Primary Citations

- [GitHub Security Advisory `GHSA-9cgq-f6jg-g7w6` (`n0-computer/iroh`, Nov 18, 2026)](https://github.com/n0-computer/iroh/security/advisories/GHSA-9cgq-f6jg-g7w6)
- [Companion Analysis — `iroh` 1.4.2 Security Advisory & Hardening (2026)](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
- [Companion Architecture — Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)

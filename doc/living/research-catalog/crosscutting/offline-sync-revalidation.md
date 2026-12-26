# Offline Continuity & Reconnect Revalidation

- **Status:** `Deep Research Complete`
- **Category:** `crosscutting` (Lane 2 — Decentralization & Protocols)
- **Tracking Issue(s):** `#20785`, `#27665`, `#28175`, `#27943`, `#28443`
- **Related Entries:** [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`iroh-blobs-bao-verified-streaming-sync.md`](../protocols-standards/iroh-blobs-bao-verified-streaming-sync.md), [`loro-crdt-fugue-movable-tree.md`](../software-tools/loro-crdt-fugue-movable-tree.md)
- **Last Updated:** `2026-12-20`
- **Next Refresh:** `2027-03-20`
- **Status:** `Active Baseline (r2 — refreshed 2026-12-21)`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27665`, `#28175`, `#27943`, `#28443`
- **Related Entries:** [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`openfga-spicedb-authorization-caching-consistency.md`](../software-tools/openfga-spicedb-authorization-caching-consistency.md)
- **Last Updated:** `2026-12-21`

## 1. Executive Summary

Local-first offline continuity in `developing-today/code` (`id`, Launchpad, Super, ROC Arcade) requires four coordinated guarantees: (1) **atomic asset/shell caching** so failed Service Worker upgrades never brick an offline client, (2) **honest UI degradation** (disconnected peers visibly frozen/greyed, offline mutations tagged with an asterisk `*` audit flag), (3) **deterministic reconnect revalidation** against the authoritative server or peer anchor (with explicit rollback/branch choice on divergence), and (4) **realistic offline testing** that severs the origin socket/router rather than relying on Chromium's page-level offline toggle (`#28175`).

## 2. Four-Layer Continuity Contract

| Layer                                  | Implemented / Target Mechanism                                                                                                                                             | Failure Mode Prevented                                                                          |
| :------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **1. Shell & Bundle Cache**            | Service Worker atomic cache-generation swap (`doc/super/bench/shell-upgrade.mjs`); validate MIME/hash before activating new generation                                     | Captive portals or CDN errors returning HTTP 200 HTML for JS/Wasm modules bricking offline boot |
| **2. Local Mutation & Audit**          | Optimistic local writes + CRDT/op-log (e.g., Loro 1.0 / Automerge) or quantized step log (`id.leaderboard/v1` `offlineStep`); UI marks unverified offline actions with `*` | Silent data loss or players mistaking unverified offline scores for attested standings          |
| **3. Verified Blob & Archive Restore** | BLAKE3 Bao prefix verification (`iroh-blobs` / R2 `id.blob/v1`) + encrypted private archive snapshots (`#27943`)                                                           | Corrupted or truncated partial downloads during intermittent mobile handoffs                    |
| **4. Reconnect Revalidation**          | Replay offline steps/ticks against server anchor; merge convergent CRDT ops or present explicit conflict/rollback UI                                                       | Split-brain state divergence or silent last-write-wins clobbering                               |

## 2. Architecture, Mechanics & Reconnect Boundaries

- **Atomic Cache-Generation Swaps:** Service worker upgrades must preserve the previous playable cache generation if a replacement module fails validation or returns HTML on HTTP 200.
- **Deterministic Offline Testing (`#28175`):** Testing offline scenarios requires disconnecting the origin socket/router—not merely toggling page offline mode—because Service Worker fetches can bypass page offline state in Chromium.
- **Fail-Closed AuthZ Revalidation on Reconnect:** When replaying queued offline mutations (`*`-flagged steps) against a central or federated server anchor, authorization checks must bypass bounded-staleness caches (using SpiceDB `fully_consistent` / fresh `ZedToken` or OpenFGA `HIGHER_CONSISTENCY`) so permissions revoked during the offline window cannot be exploited via stale cache hits (see [`openfga-spicedb-authorization-caching-consistency.md`](../software-tools/openfga-spicedb-authorization-caching-consistency.md)).
- **Conflict & Rollback UX:** If an offline step fails server-anchor schema or AuthZ revalidation, preserve the user's local draft in a quarantine/branch view rather than silently discarding work.

## 3. Verified Testing Traps (`#28175`)

- **Chromium SW Bypass**: Setting Playwright/DevTools page offline mode does **not** reliably block Service Worker background fetches in Chromium (`#28175`). Authentic offline harness tests must disconnect or blackhole the origin socket/router itself.
- **Truncated Stream Drills**: Mirroring `iroh-blobs` `#297`/`#298`, offline-interruption tests should cut HTTP `206` and QUIC streams mid-flight and assert that clients reject incomplete payloads rather than caching truncated bytes as `Ok`.
  Comparable to Ink & Switch local-first software principles, Linear sync engine, Figma offline conflict reconciliation, and Zanzibar causal-token (`ZedToken`) consistency fencing.

## 4. Open Gaps & Actionable Next Steps

- **Cross-Device Private Archive Restoration (`#27943`)**: Remains open; Willow's Drop Format (`Candidate`) or Loro 1.0 Shallow Snapshots (`depth=1`, `0.37 ms` load) paired with BLAKE3 integrity envelopes offer concrete building blocks.
- **Android Offline Secure Context**: Pair Service Worker cache-generation swaps with `WebViewAssetLoader` (`https://` origin) in `id-launchpad-android` so offline `SharedWorker` and storage APIs remain available without loopback sockets.
- Service Worker atomic cache-generation swaps
- Hybrid Logical Clocks (HLC)
- Causal AuthZ fencing tokens (ZedTokens / `HIGHER_CONSISTENCY`)

## 5. Repository References

- Evidence & Benchmarks: `doc/super/recovery-scale.md` (`P6`–`P10`), `doc/super/bench/shell-upgrade.mjs`
- Tracking Issues: `#27665`, `#28175`, `#27943`, `#28443`
- Evidence recorded in `doc/super/recovery-scale.md` (`P6`–`P10`, `doc/super/bench/shell-upgrade.mjs`).
- Cross-device private archive restoration remains open under `#27943`.

## Verified Sources

- [AuthZed Docs — SpiceDB Best Practices (ZedTokens & Causal Freshness)](https://authzed.com/docs/spicedb/best-practices)
- [OpenFGA Docs — Query Consistency Modes](https://openfga.dev/docs/interacting/consistency)

## Change log

- r2 (2026-12-21): Added fail-closed AuthZ consistency revalidation boundary on reconnect (`ZedToken` / `HIGHER_CONSISTENCY`), quarantine/branch UX guidance, and cross-link to SpiceDB/OpenFGA consistency analysis.
- r1 (2026-12-20): Initial Active Baseline.

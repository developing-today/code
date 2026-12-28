# Research Supplement: RFC 8767 -- Serving Stale Data to Improve DNS Resiliency

- **Batch**: `21513-b282` (`Track E`, cells `E373`-`E375`)
- **Primary Source**: IETF RFC 8767, _Serving Stale Data to Improve DNS Resiliency_, March 2020 (`https://www.rfc-editor.org/info/rfc8767/`)
- **Updates**: RFC 1034, RFC 1035, and RFC 2181 (TTL definitions and retention semantics)
- **Scope**: Additive, docs-only DNS resolver reference covering expired RRset retention, the four serve-stale timers, refresh-first ordering, TTL handling, and certificate-authority security caveats.

## 1. Updated TTL Semantics

Historically (RFC 1035 / RFC 2181), an expired TTL required recursive resolvers to discard the RRset immediately. RFC 8767 expands TTL semantics so a recursive resolver may retain expired RRsets in cache and serve them only when authoritative servers are unreachable or failing to refresh:

- **Retention cap**: Suggests capping stale retention (e.g., up to 7 days) and updates RFC 2181 to interpret TTL values with the high-order bit set as positive rather than `0`.
- **Refresh-first rule (Section 7)**: Stale data is used only after a refresh attempt fails or times out, avoiding serving outdated records when authoritative servers are healthy.
- **No EDNS opt-in/signaling option (Section 9)**: The IETF explicitly rejected both an EDNS opt-in option and a dedicated serve-stale EDNS signaling option (later diagnostic reporting is handled via RFC 8914 Extended DNS Error code `3`, Stale Answer).

## 2. Core Resolver Timers and Response Behavior

| Timer / Parameter      | Role in RFC 8767                                                                                                                                              | Operational Impact                                                            |
| :--------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------- |
| Client response timer  | Maximum time a recursive resolver waits between receiving a client query and sending a reply (triggers stale fallback if upstream refresh has not completed). | Shields stub resolvers from timing out during authoritative outages.          |
| Query resolution timer | Caps total time spent attempting upstream resolution (can continue asynchronously after stale reply is sent).                                                 | Bounds resolver state and socket resource consumption.                        |
| Failure recheck timer  | Minimum interval before retrying a failed upstream lookup (e.g., 5 s in Unbound).                                                                             | Prevents query amplification floods against struggling authoritative servers. |
| Maximum stale timer    | Upper bound on how long past expiry a cached RRset remains eligible for stale serving (suggested cap up to 7 days).                                           | Balances outage survivability against serving indefinitely obsolete records.  |

When serving a stale RRset, resolvers emit a short positive TTL (commonly capped at `30` seconds) so downstream stub caches re-query promptly once upstream recovers. Records originally received with `TTL = 0` are generally not retained for stale serving.

## 3. Security and Certificate Authority Caveats

Because serving stale DNS records can delay propagation of revoked or updated `CAA`, `TXT` (ACME DNS-01), or address records during an outage or attack, RFC 8767 warns that Certificate Authorities should either resolve names directly from the DNS root or query resolvers configured with serve-stale disabled.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes RFC 8767 serve-stale resolver mechanics for DNS resilience design without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 8767, _Serving Stale Data to Improve DNS Resiliency_, March 2020 (`https://www.rfc-editor.org/info/rfc8767/`)
  | Timer / Parameter | Role in RFC 8767 | Operational Impact |
  | :--- | :--- | :--- |
  | Client response timer | Maximum time a recursive resolver waits between receiving a client query and sending a reply (triggers stale fallback if upstream refresh has not completed). | Shields stub resolvers from timing out during authoritative outages. |
  | Query resolution timer | Caps total time spent attempting upstream resolution (can continue asynchronously after stale reply is sent). | Bounds resolver state and socket resource consumption. |
  | Failure recheck timer | Minimum interval before retrying a failed upstream lookup (e.g., 5 s in Unbound). | Prevents query amplification floods against struggling authoritative servers. |
  | Maximum stale timer | Upper bound on how long past expiry a cached RRset remains eligible for stale serving (suggested cap up to 7 days). | Balances outage survivability against serving indefinitely obsolete records. |

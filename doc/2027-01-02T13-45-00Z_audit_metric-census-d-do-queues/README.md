Metric census D (Drew 2027-01-02): Durable Objects requests/duration + Queues ops. No overlap: #37270 audit explicitly excluded DO; no open PR touches DO/Queues efficiency (checked 2027-01-02 ~13:35Z).

Live (GraphQL durableObjectsInvocationsAdaptiveGroups / queueMessageOperationsAdaptiveGroups, token by name cloudflare.api-token-day-to-day):

- DO requests: 46,808 in last 1d; 193,622/7d (27.7k/day avg) — today is a spike (id-launchpad). Context pace 38k/day = 114% of 1M/mo allowance.
- 1d by class: PublicLaunchpad (id-launchpad) 15,567; MessageStore (message-bridge) 11,007; DecisionSetEvents 7,047; PmEdge 7,043 (4,489 own + 2,542 via decision-events + 12 via message-bridge); PmNotify 2,891; BlobHolderDO 1,790; SuperWorld 1,285.
- DO wall time 1d ~15,900s: SuperWorld 9,679s (61%), PmEdge ~3,945s, TransportState 1,445s on only 144 req (~10s/req), PublicLaunchpad 688s, DecisionSetEvents 285s, MessageStore 268s.
- Queues: 38,271 billable ops/7d (~5.5k/day; context 2.4k/day), write/read/delete balanced (12.6k/12.8k/12.9k) = no retry storm. By queue: nix-cache-indexing 23,896 (62%), webhook-gateway-delivery 14,375 (38%), others ~0. Only 6 queues exist.

Findings / ranked methods (savings/effort, none make things worse):

1. PublicLaunchpad 15.6k/day (33% of DO req): every non-asset catalog request hits the singleton DO. Worker-layer in-isolate TTL / Cache API for public read-only GETs, or D1/KV catalog snapshot. Saving up to ~10k/day, effort M, staleness risk to bound.
2. MessageStore 11k/day (24%): ~1 DO req per Worker req = client polling. Long-poll/WebSocket push or poll backoff+jitter; in-isolate stats cache. Saving up to ~8k/day, effort M-L.
3. PmEdge ~7k/day: LIVE_MS=20s alarm while app listening dominates (up to 4,320/day); coalescing live wake to the existing 60s clock saves ~2.9k/day at 20s->60s freshness cost — tradeoff, not applied. Hibernation + ping auto-response already in place.
4. DecisionSetEvents 7k/day: ingest already batched per set + hibernating sockets, BUT WS "ping" is answered in webSocketMessage (wakes DO, counts request). Fix applied in this lane: setWebSocketAutoResponse (PmEdge precedent). Fanout-on-duplicate is a documented recovery guarantee — not removed.
5. PmNotify 2.9k/day: 60s heartbeat + alarm at +150s. 120s/+300s halves it, doubles dead-man detection latency — tradeoff, not applied.
6. SuperWorld duration 61%: hibernation already; 30s alarm while sockets open -> 60s halves alarm req/duration at +30s idle-close delay. Pose-flush coalescing is the other lever.
7. TransportState duration: ~10s/req probe hold; source not in this repo (preserved download only) — needs its owner lane.
8. Queues: billable ops are per message (write+read+delete, 64KB chunks); consumer batch_size does NOT reduce ops (id-super-jobs already 100; webhook batch 1/concurrency 1 and r2-drive-mover batch 1 are deliberate). Only lever is fewer messages: coalesce nix-cache indexing events per message (nix-cache repo). At ~7% allowance, low priority. Visibility/retry: retry_delay=0 but reads~=writes, no storm to fix.

Applied in this lane: DecisionSetEvents ping auto-response + census record. Rest ranked above for owner lanes.

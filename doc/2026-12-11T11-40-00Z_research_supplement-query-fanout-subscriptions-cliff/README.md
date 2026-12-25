# Supplement — Cliff 1 Deep Dive: Graph Query Fan-Out, Incremental View Maintenance & Subscription Backpressure

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track H record, §1.1 (Cliff 1 — Graph Query Fan-Out & Live Subscriptions) — [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- **Cells covered:** `H16`–`H18` (batch `21513-b15`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track H §1.1 identifies **Cliff 1 (Graph Query Fan-Out & Live Subscriptions)** as the first scaling wall when a world grows from a handful of local peers (Shape 1/2) to 100s–1,000s of concurrent live subscribers (Shape 3/4): naively re-evaluating every subscriber's graph query on every write scales as $O(W \times S)$ where $W$ is write rate and $S$ is subscriber count. This supplement gathers five primary systems and web standards that break the $O(W \times S)$ wall.

## 2. Incremental view maintenance — Noria & Differential Dataflow (`H16`)

- **Noria (OSDI '18, source S1):** Introduces **partially-stateful dataflow** for read-heavy web workloads. Instead of materializing every row of every derived view in RAM (which blows memory budgets at TB scale), Noria keeps only hot keys materialized in leaf views, evicts cold entries under memory pressure, and fills misses on demand via **upqueries** through the dataflow graph.
- **Differential Dataflow (source S2):** Represents changing collections as multisets of `(record, timestamp, multiplicity)` tuples (`+1` insert, `-1` delete) and propagates only minimal incremental deltas through joins, aggregations, and fixed-point graph iterations.
- **Inference for ID:** Pairing Differential-style delta propagation for active hot subscriptions with Noria-style partial state (evicting cold query views when no subscriber is connected) lets a single shared view serve 1,000 subscribers with one incremental update per write rather than 1,000 re-queries, while keeping Shape 1 laptop memory bounded.

## 3. Change-stream extraction & fan-out coalescing (`H17`)

- **PostgreSQL Logical Replication (source S3):** Streams row-level changes directly from the write-ahead log (WAL) via logical decoding publications and replication slots, decoupling transactional commits from downstream read replicas and materialized view updaters.
- **NATS Core Pub/Sub & Queue Groups (source S5):** Distinguishes 1-to-N subject fan-out (every subscriber receives the delta) from queue-group load balancing (exactly one worker in a group processes a heavy job).
- **Capability-safe fan-out sharing (inference for ID):** Two subscribers with identical normalized `GraphQueryIR` and identical capability-mask equivalence classes can share one upstream delta stream (`query_hash + cap_class_hash`), while subscribers with distinct capability masks must either filter deltas per-subscriber or stay in separate equivalence buckets so zero unauthorized deltas cross the boundary.

## 4. Client resume, slow consumers & backpressure (`H18`)

- **WHATWG Server-Sent Events (source S4):** Standardizes lightweight server-to-client event streams over HTTP with monotonic `id:` fields and automatic reconnect sending the `Last-Event-ID` header.
- **Bounded per-subscriber queues & snapshot fallback (inference for ID):** When a mobile or high-latency subscriber falls behind the ring-buffer window of recent deltas, the hub must never grow per-connection buffers unboundedly; instead it emits a **resync/coalesce marker** (or closes the stream with a resume cursor) prompting the client to fetch a fresh paginated snapshot at the current journal sequence number and resume delta streaming from that point.

## 5. Actionable design takeaways for ID (`#21513`)

1. **Coalesce identical live queries by `(query_ir_hash, capability_equivalence_id)` (`H16`):** Collapse $O(W \times S)$ re-evaluation to $O(W \times Q_{\text{unique}})$ incremental delta computation.
2. **Adopt Noria-style partial materialization with eviction (`H16`–`H17`):** Keep materialized query state strictly proportional to active hot views rather than total TB graph size.
3. **Standardize monotonic cursor resume (`Last-Event-ID` / journal seq) with bounded slow-consumer cutoffs (`H18`):** Protect Shape 3/4 hubs from OOM under slow clients without stalling fast peers.

## 6. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Jon Gjengset et al. (USENIX OSDI '18) — _Noria: dynamic, partially-stateful data-flow for high-performance web applications_: <https://www.usenix.org/conference/osdi18/presentation/gjengset>
- **S2:** TimelyDataflow — _Differential Dataflow_: <https://github.com/TimelyDataflow/differential-dataflow>
- **S3:** PostgreSQL Documentation — _Logical Replication_: <https://www.postgresql.org/docs/current/logical-replication.html>
- **S4:** WHATWG HTML Living Standard — _Server-Sent Events_: <https://html.spec.whatwg.org/multipage/server-sent-events.html>
- **S5:** NATS Documentation — _Queue Groups & Core Pub/Sub_: <https://docs.nats.io/nats-concepts/core-nats/queue>
- **S1:** Jon Gjengset et al. (USENIX OSDI '18) — *Noria: dynamic, partially-stateful data-flow for high-performance web applications*: <https://www.usenix.org/conference/osdi18/presentation/gjengset>
- **S2:** TimelyDataflow — *Differential Dataflow*: <https://github.com/TimelyDataflow/differential-dataflow>
- **S3:** PostgreSQL Documentation — *Logical Replication*: <https://www.postgresql.org/docs/current/logical-replication.html>
- **S4:** WHATWG HTML Living Standard — *Server-Sent Events*: <https://html.spec.whatwg.org/multipage/server-sent-events.html>
- **S5:** NATS Documentation — *Queue Groups & Core Pub/Sub*: <https://docs.nats.io/nats-concepts/core-nats/queue>

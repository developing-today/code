# Latency Ladder (`100ms → 10ms → <1ms`)

- **Status:** `Active Baseline`
- **Category:** `crosscutting`
- **Tracking Issue(s):** `#27692`, `#28444`, `#27667`
- **Related Entries:** [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

Engineering discipline treating latency as a stepped ladder: any measured operation hitting **100 ms** triggers a tracked issue and a concrete design path to **10 ms**, and ideally **< 1 ms** for local/cached reads, while explicitly separating physical network RTT from compute time.

## 2. Architecture / Mechanics / Specification

- Always report p50, p95, p99, and max with sample size, cold vs warm split, CPU, memory, and byte throughput.
- Physical speed-of-light RTT across continents cannot be eliminated — only mitigated via edge caching, local-first replicas, and optimistic prediction.

## 3. State of the Art & Prior Art

Inspired by Jeff Dean's "Latency Numbers Every Programmer Should Know" and tail-latency research ("The Tail at Scale").

## 4. Related Entities for Recursive Discovery

- HdrHistogram / DDSketch tail-latency reporting
- Client-side prediction & rollback netcode

## Supplemental: Relevance to `developing-today/code`

- `#27692`: verified 40-byte graph range p95 `11.987 ms` (target `< 1 ms` warm).
- Super room peer delivery baseline measured `681.5 ms` p95 at 96 guests pre-batching; batched run evidence is audited in Wave 3.

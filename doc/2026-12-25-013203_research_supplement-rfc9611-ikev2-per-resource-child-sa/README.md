# Research Supplement: RFC 9611 -- IKEv2 Support for Per-Resource Child Security Associations (SAs)

- Batch: 21513-b657 (code-producer-seat)
- Track / Matrix Cells: Track G (G868-G870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9611 (Proposed Standard), "Internet Key Exchange Protocol Version 2 (IKEv2) Support for Per-Resource Child Security Associations (SAs)" (A. Antony, T. Brunner, S. Klassert, P. Wouters, July 2024) -- https://www.rfc-editor.org/info/rfc9611/

## 1. Executive Summary

RFC 9611 extends IKEv2 (RFC 7296) so peers can negotiate and install multiple Child Security Associations (Child SAs) sharing identical Traffic Selectors (TSi/TSr), each bound to a distinct CPU core or hardware queue. By giving every resource its own independent Sequence Number Counter, peers scale IPsec throughput across cores without cross-CPU cryptographic state locking or disabling anti-replay protection.

## 2. Bottleneck Analysis & IKEv2 Notify Extensions

1. **Single-Queue Sequence Number Bottleneck**:
   - Standard single-Child-SA IPsec deployments serialize sequence-number assignment across hardware queues/CPUs, often throttling 10+ Gbps links down to 2-5 Gbps under AES-GCM.
   - RFC 9611 reports scaling aggregate throughput from ~5 Gbps on 1 CPU to 40-60 Gbps across 25-30 CPUs by allocating per-resource Child SAs with identical Traffic Selectors rather than relying on Populate From Packet (PFP, RFC 4301), which either explodes SA count (one per flow) or under-partitions single high-rate flows.
2. **Protocol Notify Payloads (Section 5)**:
   - **`SA_RESOURCE_INFO` (Notify Message Status Type)**: Signals that an additional `CREATE_CHILD_SA` exchange with identical Traffic Selectors is being requested specifically to bind a dedicated CPU/queue resource for parallel throughput.
   - **`TS_MAX_QUEUE` (Notify Message Error Type)**: Returned by a responder when the initiator requests more per-resource Child SAs for a single Traffic Selector set than the peer is willing to allocate, providing clean admission control without tearing down existing Child SAs.

## 3. Application to developing-today/code

- Highlights a high-leverage concurrency pattern for authenticated encrypted transport and sync engines in `developing-today/code`: shard independent nonce/sequence-number spaces per worker/queue with explicit peer-negotiated shard caps (`TS_MAX_QUEUE`-style backpressure) instead of contending on a single shared counter lock or sacrificing replay protection.

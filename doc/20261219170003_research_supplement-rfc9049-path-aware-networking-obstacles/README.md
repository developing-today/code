# Research Supplement: RFC 9049 -- Path Aware Networking: Obstacles to Deployment (A Bestiary of Roads Not Taken)

- **Batch**: `21513-b403` (Track B, cells `B535-B537`)
- **Primary Source**: S. Dawkins (Ed.), "Path Aware Networking: Obstacles to Deployment (A Bestiary of Roads Not Taken)," RFC 9049, IRTF Informational (PANRG), DOI `10.17487/RFC9049`, June 2021: <https://www.rfc-editor.org/info/rfc9049/>

## 1. Path-Aware Internetwork Definition and Historical Scope

Published by the IRTF Path Aware Networking Research Group (PANRG), RFC 9049 catalogs decades of IETF/IRTF path-aware proposals (including ST2, Quick-Start, and TRIGTRAN) to analyze why explicit endpoint discovery of path properties and endpoint path selection rarely achieved broad Internet deployment. Paths are defined as unidirectional and time-dependent sequences of network elements between nodes.

## 2. Recurring Deployment Obstacles

- **End-to-End Measurement Sufficiency**: When endpoints can infer comparable path characteristics in a few round trips without intermediate router cooperation, implementers avoid adding on-path protocol complexity.
- **Router Fast-Path & Parallelism Constraints**: Backbone routers process packets in parallel across network processors; requiring per-packet state synchronization or slow-path inspection degrades forwarding throughput. Furthermore, propagation delay often renders router-reported capacity estimates stale by the time they reach the sender (as seen in Quick-Start experiments).
- **Endpoint API Gap**: The de facto sockets API lacks standard primitives for applications to express path-characteristic expectations to the underlying transport stack.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9049 URL resolves.

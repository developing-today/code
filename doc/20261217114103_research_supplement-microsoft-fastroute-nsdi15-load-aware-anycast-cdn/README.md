# Microsoft FastRoute (NSDI '15): Load-Aware Anycast Routing for Modern CDNs

- **Batch**: `21513-b297` (`Track A`, cells `A394`-`A396`)
- **Primary Sources**:
  - [FastRoute: A Scalable Load-Aware Anycast Routing Architecture for Modern CDNs -- USENIX NSDI '15](https://www.usenix.org/conference/nsdi15/technical-sessions/presentation/flavel) (A. Flavel et al., Microsoft / Microsoft Research)
  - [NSDI '15 Paper PDF](https://files.usenix.org/s3fs-public/cdn/nsdi15-paper-flavel.pdf)

## 1. Collocated DNS + Proxy Anycast Architecture (A394)

Standard BGP anycast delivers low-latency proximity routing for CDNs, but sacrifices per-node load control because routers route packets blindly without knowing proxy utilization. FastRoute solves this by collocating authoritative DNS and HTTP proxy services in every edge node:

- **Self-correlation**: Because DNS queries and subsequent proxy traffic share the same anycast catchment zone, an overloaded proxy can shed future traffic locally through its collocated DNS responder without requiring a centralized global traffic-engineering controller.

## 2. Layered Anycast Rings & Anti-Ping-Pong Offloading (A395)

- **Layered overflow rings**: Instead of diverting traffic from an overloaded node to a peer node in the same ring (which risks ping-pong oscillations between neighboring overloaded sites), FastRoute organizes nodes into hierarchical anycast rings and overflows excess traffic to the closest node in the next ring.
- **Handling diurnal vs. step-change load**: The local load manager handles both gradual diurnal traffic curves and sudden step changes (such as a neighboring PoP failing and dumping its catchment onto the next closest node) by adjusting offload probability `x` above a utilization threshold and linearly decaying `x` back toward `0` once load subsides.

## 3. DNS TTL Lag, Priority Offloading, and Engineering Takeaways (A396)

- **Control-loop lag & priority shedding**: Delayed DNS TTL expiry introduces mild oscillation around the utilization threshold; FastRoute mitigates hard-limit saturation (`100%`) by prioritizing low-value endpoints for offload first and alerting when uncontrollable (already-cached) load approaches capacity.
- **Engineering takeaways for `developing-today/code`**:
  - Never route overload laterally within the same anycast tier; use hierarchical overflow tiers to guarantee loop-free shedding.
  - Design edge load-shedding thresholds with headroom below 100% to absorb DNS TTL and connection-reuse lag during PoP failover step changes.

Refs #21513
Refs #18437
Refs #20785

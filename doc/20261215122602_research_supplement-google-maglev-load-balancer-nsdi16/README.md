# Track A Research Supplement: Google Maglev (Eisenbud et al., NSDI 2016)

- **Cells**: `A271`, `A272`, `A273`
- **Batch**: `21513-b205` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Software L4 Load Balancing Architecture (A271)

Google's Maglev (NSDI 2016) replaces dedicated hardware L4 load balancers with a distributed software load balancer running on commodity Linux servers:

- **ECMP Ingress & BGP Announcements**: Each Maglev machine runs a **controller** (monitors forwarder health and announces/withdraws VIPs via BGP) and a **forwarder** (processes incoming VIP packets). Upstream routers distribute packets across Maglev instances via Equal-Cost Multipath (ECMP).
- **Direct Server Return (DSR) & Encapsulation**: Maglev encapsulates ingress packets (GRE) toward selected backends; backends reply directly to the router via DSR so Maglev does not carry larger return-path traffic.
- **Zero-Copy Packet Pipeline**: Forwarder threads process packets without copying (~350 ns/packet on standard servers), and a steering module falls back to round-robin across worker queues if a single 5-tuple flood saturates one queue.

## 2. Maglev Consistent Hashing Lookup Table (A272)

Maglev hashes packet 5-tuples into a fixed-size lookup table of prime length `M` (`backend = table[hash(key) mod M]`):

- **Permutation Construction**: For each backend `i` in a pool of size `N`, Maglev derives `offset` and `skip` from two independent hash functions and generates `permutation[i][j] = (offset + j * skip) mod M`. Prime `M` guarantees every `skip` is coprime to `M`, so each permutation visits all `M` slots.
- **Interleaved Population**: A round-robin loop lets each backend claim the next unfilled slot in its permutation until all `M` entries are populated.
- **Balance and Disruption Properties**:
  - **Fair Load Balance**: Backends differ by at most 1 slot in the table; choosing `M > 100 * N` bounds hash-space imbalance to under 1%.
  - **Minimal Disruption**: When a backend joins or leaves, most entries remain mapped to their prior backend, with O(1) data-plane lookup latency.

## 3. Connection Tracking and Atomic Reconfiguration (A273)

- **Per-Thread Connection Table**: Because ECMP reshuffles or backend churn can alter hash mappings mid-flow, each forwarder thread maintains a fixed-size connection-tracking table keyed by 5-tuple so active TCP connections stay pinned to their chosen backend without cross-thread lock contention.
- **Atomic Config Commits**: VIPs are modeled as `<Prefix Group, IP suffix, port, protocol>` tuples; configuration updates learned from files or RPCs are committed atomically so packet threads never observe half-built lookup tables.

## Sources

- Daniel E. Eisenbud et al., _Maglev: A Fast and Reliable Software Network Load Balancer_, USENIX NSDI 2016: https://files.usenix.org/s3fs-public/cdn/nsdi16-paper-eisenbud.pdf
- Adrian Colyer, _the morning paper -- Maglev_: https://blog.acolyer.org/2016/03/21/maglev-a-fast-and-reliable-software-network-load-balancer/
- Daniel E. Eisenbud et al., _Maglev: A Fast and Reliable Software Network Load Balancer_, USENIX NSDI 2016: https://files.usenix.org/s3fs-public/cdn/nsdi16-paper-eisenbud.pdf
- Adrian Colyer, _the morning paper -- Maglev_: https://blog.acolyer.org/2016/03/21/maglev-a-fast-and-reliable-software-network-load-balancer/

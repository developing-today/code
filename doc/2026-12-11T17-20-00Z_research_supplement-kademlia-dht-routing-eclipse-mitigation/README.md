# Research Supplement: Kademlia DHT Routing, Operational Churn, and Eclipse/Sybil Mitigations (Track C: C31-C33)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C31 Kademlia XOR metric, k-buckets, and alpha-parallel iterative lookups, C32 Mainline DHT and libp2p Kad-DHT client-vs-server operational lessons under NAT churn, C33 BEP-42 IP-bound node IDs and disjoint-path Eclipse mitigation)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

When ID peers discover relays, rendezvous addresses, or public space records without relying solely on a central directory, a Distributed Hash Table (DHT) must survive high NAT churn and active routing-table poisoning:

1. How do Kademlia's symmetric XOR metric, k-bucket replacement policy, and alpha-concurrent iterative lookups achieve O(log N) routing hops?
2. Why did large production DHTs (BitTorrent Mainline DHT, IPFS / libp2p Kad-DHT) introduce strict client-vs-server modes and reachability checks?
3. How do IP-bound node IDs (BEP-42), disjoint lookup paths, and bucket diversity limits mitigate Eclipse and Sybil attacks?

## 2. Primary Source Findings

### 2.1 Kademlia XOR Metric and Routing Tables (C31)

Kademlia defines distance between 160-bit or 256-bit node identifiers via bitwise XOR (`d(x, y) = x ^ y`), which is symmetric and unidirectional: for any target and distance, there is a unique point at that distance, ensuring lookups converge along shared paths that naturally warm caches (see [Maymounkov & Mazieres, Kademlia LNCS Paper](https://pdos.csail.mit.edu/~petar/papers/maymounkov-kademlia-lncs.pdf)).

- **Preference for long-lived nodes**: Each k-bucket keeps up to `k` contacts ordered by last-seen time and refuses to evict a responsive older node in favor of a newly arrived node, exploiting the heavy-tailed uptime distribution of peer-to-peer networks to stabilize routing and resist churn-based flooding.
- **Iterative alpha-parallel lookups**: Querying `alpha` (commonly 3) closest unqueried peers concurrently masks straggler latency and packet loss while letting the querier verify progress directly.

### 2.2 Production Lessons: Mainline DHT and libp2p Kad-DHT (C32)

Real-world deployments revealed that admitting unreachable NATed or short-lived mobile peers into routing tables causes severe lookup timeouts (see [BitTorrent BEP 0005: DHT Protocol](https://www.bittorrent.org/beps/bep_0005.html), [libp2p Kad-DHT Specification](https://github.com/libp2p/specs/blob/master/kad-dht/README.md), and [IPFS DHT Concepts](https://docs.ipfs.tech/concepts/dht/)).

- **Client vs. server mode**: libp2p Kad-DHT splits nodes into DHT clients (which query the network without joining others' routing tables) and DHT servers (only publicly dialable nodes verified by AutoNAT), dramatically reducing lookup latency and dead-bucket ratios.
- **Bounded provider records and republishing**: Storing only small signed provider/pointer records (not bulk payloads) with bounded TTLs and periodic republishing prevents unbounded memory growth on routing servers.

### 2.3 Eclipse and Sybil Resistance (C33)

Without constraints on node ID generation, an attacker can cheaply mine IDs arbitrarily close to a victim's target key and surround it (an Eclipse attack).

- **IP-bound node IDs (BEP-42)**: BitTorrent BEP-42 binds the top bits of a node's ID to a CRC32C hash of its external IP address (with a small random salt), forcing an attacker to control diverse IP subnets rather than spinning up thousands of IDs from one host (see [BitTorrent BEP 0042: DHT Security Extension](https://www.bittorrent.org/beps/bep_0042.html)).
- **Subnet diversity and disjoint lookups**: Enforcing per-prefix IP/ASN caps inside each k-bucket (as in libp2p's CPL diversity filter) and executing lookups over node-disjoint paths (as in S/Kademlia) ensures a single malicious cluster cannot intercept all routes to a key.

## 3. Comparative Summary

| Mechanism                                | Threat Addressed               | Deployment Overhead                 | Residual Limitation                           |
| ---------------------------------------- | ------------------------------ | ----------------------------------- | --------------------------------------------- |
| Long-lived k-bucket bias                 | Churn and rapid table flooding | None (built into Kademlia)          | Vulnerable to patient long-running Sybils     |
| AutoNAT client/server split              | High NAT lookup timeouts       | Requires dial-back verification     | Fewer total server nodes in routing overlay   |
| BEP-42 IP-bound node IDs                 | Targeted key-space Eclipse     | Low (CRC32C check on peer ID)       | Weaker under large IPv6 / botnet prefixes     |
| Bucket IP/ASN diversity + disjoint paths | Concentrated subnet Eclipse    | Moderate (extra lookup concurrency) | Does not replace cryptographic record signing |

## 4. Design Takeaways for ID

1. **Restrict DHT server participation to verified public peers**: Keep mobile and NATed ID clients in DHT client mode by default so routing tables stay fast and reliable.
2. **Require self-authenticating signed records**: Treat the DHT strictly as an untrusted pointer/discovery layer; every retrieved endpoint or relay record must carry a verifiable signature from the target space or peer identity key.
3. **Combine subnet diversity caps with fallback bootstrap paths**: Enforce per-subnet diversity limits in k-buckets and pair DHT discovery with independent DNS/pkarr or trusted-relay fallbacks so an Eclipse attempt degrades discovery gracefully rather than isolating a peer.

## 5. References

1. [Kademlia: A Peer-to-Peer Information System Based on the XOR Metric](https://pdos.csail.mit.edu/~petar/papers/maymounkov-kademlia-lncs.pdf)
2. [libp2p Kad-DHT Specification](https://github.com/libp2p/specs/blob/master/kad-dht/README.md)
3. [BitTorrent BEP 0005: DHT Protocol](https://www.bittorrent.org/beps/bep_0005.html)
4. [IPFS Concepts: Distributed Hash Tables](https://docs.ipfs.tech/concepts/dht/)
5. [BitTorrent BEP 0042: DHT Security Extension](https://www.bittorrent.org/beps/bep_0042.html)
   | Mechanism | Threat Addressed | Deployment Overhead | Residual Limitation |
   | --- | --- | --- | --- |
   | Long-lived k-bucket bias | Churn and rapid table flooding | None (built into Kademlia) | Vulnerable to patient long-running Sybils |
   | AutoNAT client/server split | High NAT lookup timeouts | Requires dial-back verification | Fewer total server nodes in routing overlay |
   | BEP-42 IP-bound node IDs | Targeted key-space Eclipse | Low (CRC32C check on peer ID) | Weaker under large IPv6 / botnet prefixes |
   | Bucket IP/ASN diversity + disjoint paths | Concentrated subnet Eclipse | Moderate (extra lookup concurrency) | Does not replace cryptographic record signing |

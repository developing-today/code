# Research Supplement: Epidemic Broadcast Trees, GossipSub Peer Scoring, and QUIC Mesh Routing (Track C: C25-C27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track C (C25 HyParView and Plumtree eager/lazy broadcast trees, C26 libp2p GossipSub v1.1 peer scoring, C27 Iroh QUIC direct-peer and relay-assisted gossip)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement compares decentralized pubsub and epidemic broadcast protocols for propagating live ID space updates across peer meshes:

1. How do hybrid eager/lazy broadcast trees (Plumtree over HyParView, as implemented in `iroh-gossip`) achieve low latency without the duplicate-message bandwidth blowup of naive flooding?
2. How does libp2p GossipSub v1.1 defend open meshes against spam, eclipse, and silent-drop attacks using local peer scoring?
3. How does Iroh combine direct QUIC hole-punching with fallback relays so mobile and NAT-bound peers stay connected to gossip topics?

## 2. Primary Source Findings

### 2.1 Epidemic Broadcast and Plumtree Eager/Lazy Trees (C25)

Pure gossip protocols achieve high reliability through periodic random peer exchange, but sending full payloads to every neighbor wastes bandwidth (see [Gossip Protocol Overview](https://en.wikipedia.org/wiki/Gossip_protocol)).

Plumtree (Epidemic Broadcast Trees) layered over HyParView membership maintenance splits each peer's neighbors into two sets (implemented in Rust by [iroh-gossip Repository](https://github.com/n0-computer/iroh-gossip)):

- **Eager push peers**: Form a low-latency spanning tree that forwards full message payloads immediately.
- **Lazy push peers**: Receive only compact message IDs (`IHAVE`); if a peer misses a payload due to a broken tree link, it sends a `GRAFT` request to repair the tree, while duplicate eager paths are trimmed with `PRUNE`.

### 2.2 libp2p GossipSub v1.1 Peer Scoring (C26)

Open peer-to-peer networks face Sybil flooding, invalid messages, and selfish peers that withhold forwarding. GossipSub v1.1 extends mesh-plus-gossip pubsub with local, non-transmitted peer scoring (see [libp2p GossipSub v1.1 Specification](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/gossipsub-v1.1.md) and [GossipSub v1.1 Paper (arXiv)](https://arxiv.org/abs/2007.02754)):

- **Application-specific validation**: Peers validate messages before forwarding and penalize neighbors that emit invalid payloads.
- **Mesh delivery scoring**: Peers track time-in-mesh, first-message deliveries, and mesh delivery rate, pruning underperforming neighbors and enforcing IP-colocation penalties to resist Sybil eclipsing.
- **Flood publishing & opportunistic grafting**: Publishers flood new messages to high-scoring peers above a threshold to keep propagation latency bounded even under partial mesh attacks.

### 2.3 Iroh QUIC Direct-Peer and Relay-Assisted Mesh (C27)

Iroh builds peer-to-peer networking over QUIC with public-key node addressing, hole-punching, and stateless home relays (see [Iroh Documentation](https://www.iroh.computer/docs) and [n0-computer/iroh Repository](https://github.com/n0-computer/iroh)).

- **Immediate connectivity via relay**: New peers connect through an encrypted relay channel immediately while negotiating direct UDP hole-punching in the background, upgrading seamlessly without dropping streams.
- **Topic-scoped gossip**: `iroh-gossip` runs HyParView + Plumtree directly over Iroh QUIC connections, keeping transport encryption and NAT traversal cleanly decoupled from topic broadcast logic.

## 3. Comparative Summary

| Protocol / Stack                     | Overlay Topology                      | Duplicate Bandwidth        | Abuse Defense                          | Best Fit in ID                                |
| ------------------------------------ | ------------------------------------- | -------------------------- | -------------------------------------- | --------------------------------------------- |
| HyParView + Plumtree (`iroh-gossip`) | Spanning tree (eager) + backup (lazy) | Low (pruned tree + IHAVE)  | Topic membership / app validation      | Trusted or invite-scoped collaborative spaces |
| libp2p GossipSub v1.1                | Degree-bounded mesh (`D`) + gossip    | Moderate (mesh degree `D`) | Local peer scoring, IP colocation caps | Large open or semi-open public topics         |
| Iroh QUIC + Relay                    | Direct UDP with relay fallback        | Transport layer            | End-to-end TLS / Ed25519 node IDs      | Cross-NAT desktop and mobile peer links       |

## 4. Design Takeaways for ID

1. **Match overlay complexity to topic trust boundary**: Use lightweight Plumtree/HyParView meshes (`iroh-gossip`) for private invite-only spaces, and reserve GossipSub-style peer scoring for large untrusted discovery topics.
2. **Send compact digests on lazy links**: Propagating small content hashes (`IHAVE`) and pulling full payloads on demand protects mobile peers from redundant traffic.
3. **Decouple NAT traversal from pubsub logic**: Running gossip over QUIC connections with automatic relay fallback keeps mobile peers responsive across Wi-Fi/cellular handoffs.

## 5. References

1. [Gossip Protocol Overview](https://en.wikipedia.org/wiki/Gossip_protocol)
2. [iroh-gossip Repository](https://github.com/n0-computer/iroh-gossip)
3. [libp2p GossipSub v1.1 Specification](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/gossipsub-v1.1.md)
4. [GossipSub v1.1 Paper (arXiv)](https://arxiv.org/abs/2007.02754)
5. [Iroh Documentation](https://www.iroh.computer/docs)
6. [n0-computer/iroh Repository](https://github.com/n0-computer/iroh)
   | Protocol / Stack | Overlay Topology | Duplicate Bandwidth | Abuse Defense | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | HyParView + Plumtree (`iroh-gossip`) | Spanning tree (eager) + backup (lazy) | Low (pruned tree + IHAVE) | Topic membership / app validation | Trusted or invite-scoped collaborative spaces |
   | libp2p GossipSub v1.1 | Degree-bounded mesh (`D`) + gossip | Moderate (mesh degree `D`) | Local peer scoring, IP colocation caps | Large open or semi-open public topics |
   | Iroh QUIC + Relay | Direct UDP with relay fallback | Transport layer | End-to-end TLS / Ed25519 node IDs | Cross-NAT desktop and mobile peer links |

# Kademlia, S/Kademlia, BEP-42, and Active Sybil / Content-Eclipse Defenses (2025–2026): INRIA `SR-DHT-Store`, Disjoint-Path Lookups in `rust-libp2p`, and Discovery Lessons for Iroh, `pkarr`, and `id`

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **Key References**: Baumgart & Mies S/Kademlia (2007), BitTorrent `BEP 42` (DHT Security Extension), INRIA `arXiv:2505.01139` / `hal-05424411` (2025–2026)

## 1. Executive Summary

Distributed Hash Tables based on **Kademlia**'s XOR metric power the public discovery layers of BitTorrent Mainline DHT ([`pkarr` / Iroh discovery](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)), [IPFS Kubo](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md) / `rust-libp2p`, and Ethereum node discovery. While Kademlia's preference for long-lived nodes in $k$-buckets provides mild natural resistance to routing-table churn, **unconstrained identity generation enables targeted content-eclipse and active Sybil attacks** that bypass passive defenses:

1. **Active Sybil Early-Termination Attacks (INRIA, 2025–2026)**: Building on Sridhar et al.'s content-eclipse work, INRIA researchers ([`arXiv:2505.01139`](https://arxiv.org/abs/2505.01139), [HAL `hal-05424411`, Apr 2026](https://inria.hal.science/hal-05424411/file/active-sybil-attack-and-efficient-mitigation-strategy-in-ipfs-dht.pdf)) demonstrated an optimized active Sybil attacker on the IPFS Kademlia DHT ($256$-bit keyspace, $k=20$, $\alpha=10$, $\beta=3$) that positions Sybil nodes below KL-divergence detection thresholds and **advertises fake provider records to trigger early lookup termination—achieving an 80% attack success rate**.
2. **Region-Based Mitigation (`SR-DHT-Store`)**: To counter active content eclipsing without a central CA, INRIA introduced **`SR-DHT-Store`**, which dynamically computes the expected XOR distance region where honest resolvers must reside and issues **systematic region-based queries** rather than aggregating all discovered peers into a single greedy closest-$k$ pool.
3. **Production Hardening Spectrum (`S/Kademlia` vs. `BEP-42` vs. `rust-libp2p` Disjoint Paths)**: Real-world DHTs trade off identity cost, IP binding, and lookup fanout: **S/Kademlia** uses static+dynamic cryptographic puzzles ($O(2^{c_1} + 2^{c_2})$ creation, $O(1)$ verification) and $d$ **disjoint lookup paths**; **BitTorrent `BEP-42`** binds the first 21 bits of each 160-bit node ID to `CRC32c(masked_ip | r<<29)` to throttle single-IP Sybil farms; and **`rust-libp2p` (`libp2p-kad`)** combines self-certifying `PeerId`s, signed `PeerRecord` envelopes, and optional **S/Kademlia disjoint-path queries**.

---

## 2. Kademlia & S/Kademlia Security Foundations

### 2.1 Why Plain Kademlia Is Vulnerable

- **Free ID Selection (Eclipse Attack)**: In vanilla Kademlia, any node picks its own 160-bit (or 256-bit) ID. An attacker can brute-force $\ge k$ IDs closer in XOR distance to a target CID or peer than any honest node, surrounding the target and intercepting all `FIND_NODE` / `GET_PROVIDERS` queries ([HAL `hal-05424411`](https://inria.hal.science/hal-05424411/file/active-sybil-attack-and-efficient-mitigation-strategy-in-ipfs-dht.pdf)).
- **Shared Greedy Lookup Pool**: Standard iterative lookups query $\alpha$ peers in parallel and merge all returned contacts into one shortlist—so a single adversarial responder returning closer fake peers or bogus provider records can poison or prematurely terminate the entire lookup.

### 2.2 S/Kademlia Extensions (Baumgart & Mies, 2007)

- **Dual Cryptographic Puzzles for Node IDs**: Combines a **static puzzle** (public-key hash must start with $c_1$ leading zero bits, preventing free choice of target XOR neighborhood) with a **dynamic puzzle** (making bulk Sybil ID generation computationally expensive at $O(2^{c_1} + 2^{c_2})$ while keeping signature + puzzle verification $O(1)$) ([S/Kademlia KIT PDF](https://telematics.tm.kit.edu/publications/Files/267/SKademlia_2007.pdf), [Giuliano Mega S/Kademlia analysis](https://www.giulianomega.com/post/2023-07-24-secure-kademlia/)).
- **Disjoint Lookup Paths ($d$ Paths)**: Runs $d$ independent iterative lookups where **no node may be queried in more than one path**. If the fraction of adversarial nodes is $m$ and a path has length $i$, the probability that at least one disjoint path contains zero adversaries rises to $1 - (1 - (1-m)^i)^d$, converging on $d$ independent close neighbors that each know the full sibling set $s$ ([S/Kademlia KIT PDF](https://telematics.tm.kit.edu/publications/Files/267/SKademlia_2007.pdf)).
- **Reliable Sibling Broadcast**: Maintains an explicit sibling table of size $s$ around the node's own ID so replicated records survive up to $k-1$ adversarial neighbors when majority voting is used.

---

## 3. Production Hardening & 2025–2026 Attack Landscape Comparison

| Mechanism / System                   | Identity Binding                                                                                                                                                                                                        | Lookup Hardening                                                       | Primary Strength                                              | Primary Weakness / Bypass                                                                                                                                                                                                 |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Plain Kademlia**                   | Random self-chosen ID                                                                                                                                                                                                   | Single greedy $\alpha$-parallel shortlist                              | Minimal overhead; long-lived $k$-bucket preference            | Trivial Sybil & content-eclipse attacks                                                                                                                                                                                   |
| **S/Kademlia**                       | Static + dynamic PoW crypto puzzles ($O(2^{c_1}+2^{c_2})$) + signed RPCs                                                                                                                                                | $d$ **disjoint lookup paths** + sibling broadcast                      | Strong theoretical eclipse resistance without a CA            | PoW punishes mobile/low-power devices; GPU farms outpace weak $c_1/c_2$                                                                                                                                                   |
| **BitTorrent Mainline (`BEP-42`)**   | First **21 bits** = `CRC32c(masked_ip \| r<<29)` ([`Net::BitTorrent::DHT::Security`](https://metacpan.org/pod/Net::BitTorrent::DHT::Security), [Go `pkg/dht`](https://pkg.go.dev/github.com/cbluth/bittorrent/pkg/dht)) | Standard iterative lookup                                              | Zero CPU penalty on mobile; throttles single-IP Sybil farms   | Weak against botnets or large IPv6 `/64` allocations; breaks under rapid mobile IP churn                                                                                                                                  |
| **IPFS / `rust-libp2p` `kad`**       | Self-certifying `PeerId` (public key multihash) + signed `PeerRecord`                                                                                                                                                   | Optional S/Kademlia disjoint paths (`libp2p-kad`)                      | Cryptographic peer auth + Noise transport                     | Default single-pool lookup vulnerable to **80% active-Sybil early termination** ([HAL `hal-05424411`](https://inria.hal.science/hal-05424411/file/active-sybil-attack-and-efficient-mitigation-strategy-in-ipfs-dht.pdf)) |
| **INRIA `SR-DHT-Store` (2025–2026)** | Compatible with IPFS self-certifying `PeerId`s                                                                                                                                                                          | Dynamic XOR-distance calculation + **systematic region-based queries** | Neutralizes active-Sybil early termination without central CA | Requires publisher/resolver protocol adoption; slightly higher query count than single-pool lookup                                                                                                                        |
| **Iroh `pkarr` + DNS / Relay**       | Ed25519 `NodeId` signed BEP-44 records + DNS fallback                                                                                                                                                                   | Multi-path discovery (Mainline DHT + `pkarr` HTTP relay + mDNS)        | Avoids relying on a single untrusted DHT for liveness         | Still relies on Mainline DHT / relay availability when DNS is unused                                                                                                                                                      |

---

## 4. Concrete Relevance to `id`, Iroh, and Fleet

1. **Never Rely on a Single Public Kademlia DHT for Critical `id` Liveness**:
   - The 2026 INRIA active-Sybil result (80% eclipse rate against IPFS Kademlia's default lookup termination) reinforces why **`id`** and **Fleet** must treat any public DHT as an **untrusted, best-effort hint layer**, never as a single source of truth.
2. **Validate Signatures & Combine Discovery Channels (`pkarr` + DNS + Local mDNS)**:
   - Because Iroh `NodeId`s and `pkarr` (`BEP-44`) records are Ed25519-signed, Sybil nodes can **eclipse/censor** a record (denial of availability) but **cannot forge** a peer's endpoints. Pairing Mainline DHT (`BEP-42` hardened) with `pkarr` HTTP relays, DNS TXT/SVCB fallback, and LAN mDNS guarantees that an active DHT eclipse cannot isolate Fleet or `id` peers.
3. **Require Disjoint-Path or Region-Based Queries If Building Any Custom `libp2p-kad` Index**:
   - If any Launchpad or Fleet subsystem ever embeds `rust-libp2p`'s `libp2p-kad`, enable **disjoint query paths** and never terminate a lookup early on unverified provider records; validate cryptographic signatures before counting a result toward $\beta$ termination.
4. **Avoid PoW Identity Puzzles on Android/Mobile**:
   - S/Kademlia's PoW puzzles burn mobile battery and delay first-run onboarding; prefer IP-scoped rate limiting (`BEP-42`-style) on public bootstrap nodes plus authenticated peer lists for private Fleet meshes.

---

## 5. Related Entries in This Catalog

- [BitTorrent Mainline DHT (`mainline 8` / `pkarr 8.1`, 2025–2026): BEP-44, Server-Mode DoS Limits & Iroh Discovery](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)
- [IPFS Kubo `0.39`–`0.43.1` (2025–2026): Optimistic Provide & Service Worker Gateways](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)
- [IPFS Helia `7.x` & Verified Fetch `8.x` (2025–2026): Optional libp2p & Direct Browser Retrieval](./ipfs-helia-7x-verified-fetch-8x-and-service-worker-gateway-2025-2026-optional-libp2p-ipip-548-direct-browser-retrieval-and-post-shipyard-stewardship-2026.md)
- [Iroh `1.0` (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [Freenet `1.0` & `freenet-core` (Dec 2026): Small-World Routing vs. Iroh & Willow](./freenet-10-and-freenet-core-v02178-dec-2026-wasmtime-contracts-delegates-plumtree-pq-quic-and-small-world-routing-vs-iroh-and-willow-for-id-and-launchpad-2026.md)
- [GNUnet `0.25`–`0.26.2` & GNU Name System (`RFC 9498`, 2025–2026)](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md)
- [Holochain `0.6`–`0.7` & Kitsune2 (2025–2026): Agent-Centric DHT & Iroh Migration](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)

## 6. Primary Sources

- INRIA — [Active Sybil Attack and Efficient Defense Strategy in IPFS DHT (`arXiv:2505.01139`, May 2025)](https://arxiv.org/abs/2505.01139) and [HAL Full Paper (`hal-05424411`, Apr 2026)](https://inria.hal.science/hal-05424411/file/active-sybil-attack-and-efficient-mitigation-strategy-in-ipfs-dht.pdf).
- Ingmar Baumgart & Sebastian Mies — [S/Kademlia: A Practicable Approach Towards Secure Key-Based Routing (KIT)](https://telematics.tm.kit.edu/publications/Files/267/SKademlia_2007.pdf) and [Giuliano Mega — Secure Key-Based Routing with S/Kademlia](https://www.giulianomega.com/post/2023-07-24-secure-kademlia/).
- BitTorrent `BEP-42` Implementations — [`Net::BitTorrent::DHT::Security` (`CRC32c` 21-bit IP binding, Jul 2026)](https://metacpan.org/pod/Net::BitTorrent::DHT::Security), [Go `pkg/dht` `GenerateSecureNodeID` (Mar 2026)](https://pkg.go.dev/github.com/cbluth/bittorrent/pkg/dht), and [`naturalpolice/libdht`](https://github.com/naturalpolice/libdht).
- `libp2p` & Kademlia Overview — [NetOfPeers: How Kademlia Works (Sep 2026)](https://netofpeers.net/how-kademlia-works-xor-routing-and-decentralized-lookups-demystified/) and [libp2p Contributors Forum (S/Kademlia Disjoint Paths in `rust-libp2p`)](https://discuss.libp2p.io/c/contributors/6).

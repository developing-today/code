# BitTorrent Mainline DHT (`mainline 8` / `dht 7.0.0`, BEP 5/42/43/44) & `pkarr 8.1` (2025–2026): Server-Mode DoS Limits, `pkarr-relay 2`, `PKTap` Android UniFFI & Integration with `iroh 1.7.0` for `id` and `fleet`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b206-v1`
- **Status**: `r2` deep-dive reference (verified against `Lib.rs` `dht 7.0.0` Aug 2026, `Docs.rs` `pubky-testnet 0.18.0` Nov 9, 2026 with `pkarr ^8.1`/`mainline ^8`, `pubky.org/resources` Nov 2026, `iroh 1.7.0` Docs.rs, and `johnzilla/pktap` as of December 2026)
- **Scope**: **BitTorrent Mainline DHT (`mainline 8` / `dht 7.0.0`) & `pkarr 8.1` (`pkarr-relay 2`, `pkdns`)** — `BEP_0005` / `BEP_0042` / `BEP_0043` / `BEP_0044` signed mutable DNS-over-DHT records, server-mode post-parse DoS/rate-limiting failure modes, and Android NFC+UniFFI `PKTap` architecture — complementing [Iroh `pkarr` Mainline DHT Node & Content Discovery](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md), [Pubky Homeserver `0.2.0` & SDK](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md), and [Iroh `1.5`–`1.7` Post-Quantum `X25519MLKEM768` & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) for **`id`**, **`fleet`**, and **Android**.

---

## 1. Executive Summary & Architectural Verdict

By late 2026, the **Mainline DHT + `pkarr`** Rust stack (maintained by Synonym/Pubky and used by **`iroh 1.7.0`**'s `N0` DNS/Pkarr address lookup preset) matured to **`mainline ^8`**, **`pkarr ^8.1`**, **`pkarr-relay ^2`**, and **`dht 7.0.0`** (Aug 5, 2026, MIT) ([`Docs.rs pubky-testnet 0.18.0`, Nov 9, 2026](https://docs.rs/crate/pubky-testnet/latest); [`Lib.rs dht 7.0.0`](https://lib.rs/crates/dht); [`Docs.rs iroh 1.7.0`](https://docs.rs/crate/iroh/latest)). By encoding Ed25519-signed DNS packets inside **BitTorrent `BEP_0044` mutable DHT items**, `pkarr` turns the ~10M-node BitTorrent Mainline DHT into a zero-infrastructure, self-sovereign public-key-addressable DNS plane—powering Iroh endpoint/content discovery, Pubky homeservers, `pkdns`, and serverless mobile apps like **`PKTap`** ([Pubky Resources, Nov 30, 2026](https://pubky.org/resources/); [`johnzilla/pktap`](https://github.com/johnzilla/pktap/blob/main/CLAUDE.md)).

For **`id`**, **`fleet`**, and **Android**:

1. **Default to Client Mode (`BEP_0043` read-only) on Mobile & Edge Nodes**: Never run Mainline DHT server mode on battery-powered Android devices or unfirewalled edge nodes—`dht 7.0.0` explicitly documents that **server mode has no built-in rate limiting**, and custom request filters only run _after_ parsing incoming Bencode packets (creating a CPU/amplification DoS vector without OS-level UDP rate limiting) ([`Lib.rs dht 7.0.0`](https://lib.rs/crates/dht)).
2. **Use `pkarr-relay ^2` + `iroh` N0 DNS/Pkarr Preset for Fast Mobile Resolution**: Raw UDP DHT lookups suffer multi-second cold-start latency and hostile mobile NAT/carrier UDP drops; pair `pkarr` with `pkarr-relay` (HTTPS bridge) or Iroh's DNS/Pkarr lookup while keeping direct Mainline DHT as a censorship-resistant fallback.
3. **Adopt `PKTap`'s Zero-Cloud Android UniFFI Pattern for `id`**: Keep all Ed25519/ECDH/XChaCha20-Poly1305 and `pkarr` record signing inside a Rust UniFFI library with explicit `zeroize` in Rust and `ByteArray` zeroing in Kotlin post-FFI ([`PKTap CLAUDE.md`](https://github.com/johnzilla/pktap/blob/main/CLAUDE.md)).

---

## 2. Protocol Stack (`BEP 5` / `42` / `43` / `44`) & Operational Failure Modes

- **Supported BitTorrent Enhancement Proposals (`dht 7.0.0` / `mainline 8`)**:
  - **`BEP_0005`**: Core Kademlia-based Mainline DHT routing table & RPC (`ping`, `find_node`, `get_peers`, `announce_peer`).
  - **`BEP_0042`**: DHT Security extension (binds node IDs to external IP via CRC32C to impede Sybil attacks).
  - **`BEP_0043`**: Read-only DHT client flag (prevents transient/NATed clients from polluting routing tables).
  - **`BEP_0044`**: Storing arbitrary immutable (SHA-1) and **Ed25519-signed mutable data** (≤ 1,000-byte payload + sequence number + optional salt), which `pkarr` uses to carry compressed DNS resource records.
- **Failure Modes & Hardening**:
  - **2-Hour DHT TTL & Republish Requirement**: `BEP_0044` items expire from Mainline DHT nodes if not periodically republished (~every 1–2 hours); offline mobile clients require either a background worker or a `pkarr-relay` / homeserver republisher.
  - **Post-Parse Rate-Limiting Gap in Server Mode**: When running dedicated bootstrap/routing nodes (`Dht::builder().server_mode()`), pin a known public IP (avoiding untrusted external-IP votes) and enforce `nftables`/XDP UDP per-IP rate limits _before_ packets reach the Bencode parser.

---

## 3. Comparison Matrix: Serverless Peer & Record Discovery Planes (2026)

| Discovery Plane                                | Backing Network                             | Mobile / Browser Usability                      | Privacy / Metadata Exposure                                | Fit for `id` & `fleet`                                                                                                                                                                                                   |
| :--------------------------------------------- | :------------------------------------------ | :---------------------------------------------- | :--------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`pkarr 8.1` + `mainline 8` (Direct UDP)**    | Public BitTorrent Mainline DHT (`BEP 44`)   | Android (UniFFI, client mode); **not** browsers | Public Ed25519 records; IP visible to DHT peers            | Censorship-resistant fallback & serverless contact/endpoint lookup                                                                                                                                                       |
| **`pkarr-relay 2` / Iroh DNS-Pkarr (`1.7.0`)** | HTTPS relay + DNS caching over Mainline DHT | **Excellent** (Android, iOS, Wasm/browsers)     | Relay sees lookup timing/IP (pair with OHTTP if sensitive) | **Default** low-latency `id` endpoint resolution                                                                                                                                                                         |
| **Iroh Local Swarm / mDNS**                    | LAN multicast                               | Local Wi-Fi / LAN only                          | LAN-local only                                             | Zero-latency LAN peer discovery for homelab & `fleet`                                                                                                                                                                    |
| **GNU Name System (`RFC 9498`)**               | GNUnet R5N DHT (blinded keys)               | Heavy daemon                                    | **Strongest** (blinded-key queries)                        | Reference privacy architecture ([sibling](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md)) |

---

## 4. Sources & References

1. [Lib.rs — `dht 7.0.0` (Aug 5, 2026, `nuhvi`, MIT)](https://lib.rs/crates/dht) — Verified `BEP_0005`/`0042`/`0043`/`0044` support, client vs. server mode, public-IP pinning, and post-parse rate-limiting limitation.
2. [Docs.rs — `pubky-testnet 0.18.0` (Nov 9, 2026)](https://docs.rs/crate/pubky-testnet/latest) — Verified late-2026 crate lineage (`mainline ^8`, `pkarr ^8.1`, `pkarr-relay ^2`, `http-relay ^0.7`, `pubky ^0.18`).
3. [Pubky Resources (Nov 30, 2026)](https://pubky.org/resources/) — Verified `pkdns`, `pubky-core-ffi`, `pkarr`, `mainline`, and ecosystem apps (`Ghostly`, `Chessky`).
4. [Docs.rs — `iroh 1.7.0`](https://docs.rs/crate/iroh/latest) — Verified `N0` preset DNS/Pkarr address lookup service.
5. [GitHub — `johnzilla/pktap` (`CLAUDE.md`)](https://github.com/johnzilla/pktap/blob/main/CLAUDE.md) — Verified Android NFC + Rust UniFFI + `pkarr` + `zeroize` zero-server contact exchange architecture.

### Related Sibling Catalog References

- [Iroh `pkarr` Mainline DHT Node & Content Discovery: Privacy & PQ Limits (2026)](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [Pubky Homeserver `0.2.0` & SDK (2026): `pkarr`, Mainline DHT & Credible Exit vs. Iroh & Willow](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)
- [Iroh `1.5`–`1.7` (2026): Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [GNUnet `0.25`–`0.26.2` & GNU Name System (`RFC 9498`): Blinded-Key Petnames & KEMTLS vs. Iroh/Pkarr](./gnunet-025-to-0262-and-gnu-name-system-rfc-9498-2025-2026-blinded-key-petnames-cake-kemtls-pils-mobility-privacy-and-vs-iroh-pkarr-arti-yggdrasil-for-id-and-fleet-2026.md)

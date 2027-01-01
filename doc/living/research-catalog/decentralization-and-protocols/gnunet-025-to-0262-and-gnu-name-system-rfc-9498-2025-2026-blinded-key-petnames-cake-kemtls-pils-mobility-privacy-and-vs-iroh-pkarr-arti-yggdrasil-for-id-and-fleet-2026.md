# GNUnet (`0.25.0` → `0.26.2`) & The GNU Name System (`GNS`, RFC 9498): Blinded-Key Petname Naming, CAKE (`KEMTLS`) & PILS Mobility Privacy vs. Iroh `pkarr`, Arti, Veilid, and Yggdrasil

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b201-v1`
- **Status**: `r2` deep-dive reference (verified against `gnunet.org` `0.25.0`–`0.26.2` release announcements and IETF RFC Editor `RFC 9498` as of December 2026)
- **Scope**: **GNUnet (`0.25.0` → `0.26.2`)** C-based P2P network stack (`CAKE` KEMTLS-style `CORE`, `PILS` context-derived peer IDs, `CADET`, `TRANSPORT`) and **The GNU Name System (`GNS`, Informational RFC 9498)** — blinded `EDKEY` zone resolution (`ZKDF` + `CTR-AES256`), `.gns.alt` (`RFC 9476`), petname delegation, and PoW revocation — contrasted against [Iroh `pkarr` / Mainline DHT](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md), [Pubky Homeserver](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md), [Arti (`1.4`–`2.9`)](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md), [I2P / Emissary](./i2p-210-to-2141-i2pd-300-and-rust-emissary-2025-2026-prop169-ml-kem-ntcp2-ssu2-garlic-routing-and-vs-arti-veilid-nym-iroh-for-id-and-fleet-2026.md), and [Yggdrasil](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md) for **`id`** and **`fleet`**.

---

## 1. Executive Summary & Architectural Verdict

**GNUnet** is a long-running GNU project building a privacy-preserving, censorship-resistant alternative network stack in C, best known for standardizing **The GNU Name System (`GNS`)** in **Informational RFC 9498** (November 20, 2023) ([RFC 9498](https://www.rfc-editor.org/info/rfc9498/)). Across late 2025 (`0.25.0` → `0.26.2`), GNUnet shipped major cryptographic upgrades—replacing its legacy link handshake with **`CAKE`** (a KEMTLS-inspired `X25519 + XChaCha20-Poly1305` channel) and introducing **`PILS`** (`LSD0014`) to derive context-specific Peer IDs that resist physical movement tracking ([GNUnet `0.25.0`](https://www.gnunet.org/en/news/2025-09-0.25.0.html); [GNUnet `0.26.0`](https://www.gnunet.org/en/news/2025-11-0.26.0.html)).

For **`id`**, **`fleet`**, and **`developing-today/code`**:

1. **Do NOT adopt GNUnet's C runtime (`TRANSPORT` / `CORE` / `CADET`) as a production transport**: Every `0.2x` major release breaks wire compatibility with prior peers, the project explicitly discloses **known major issues in `TRANSPORT`** and moderate performance limits in `CADET`, and the live peer set is too small for strong anonymity ([GNUnet `0.26.0`](https://www.gnunet.org/en/news/2025-11-0.26.0.html); [GNUnet 2025 News](https://www.gnunet.org/en/news/oldnews-2025.html)). Keep **Iroh** (Rust QUIC + relays) and **Arti** (Rust Tor) as our transport layers.
2. **Adopt RFC 9498 GNS's blinded-key DHT resolution model as a design blueprint for `id` discovery**: Unlike plaintext `pkarr` / Mainline DHT lookups that expose which public key is being resolved, GNS's `ZKDF` key blinding + `CTR-AES256` record encryption hides both the queried zone and label from DHT storage nodes.
3. **Adopt PILS-style context-scoped Peer ID rotation for mobile `id` clients**: Deriving distinct network-facing Peer IDs per Wi-Fi/cellular context prevents passive observers from correlating a user's laptop or Android phone across physical locations.

---

## 2. GNU Name System (`GNS`, RFC 9498): Architecture & Cryptography

Published via the Independent Submission Stream as **Informational RFC 9498** (74 pages, M. Schanzenbach, C. Grothoff, B. Fix; metadata updated May 20, 2026), **GNS** solves Zooko's Triangle by decoupling **globally unique cryptographic zone keys (`zTLDs`)** from **locally meaningful human petnames** ([RFC 9498](https://www.rfc-editor.org/info/rfc9498/); [IETF Datatracker](https://datatracker.ietf.org/doc/rfc9498/history/)):

- **Globally Unique `zTLDs` & `.gns.alt`**: A zone's cryptographic identity is encoded as `zTLD := Base32GNS-Encode(ztype || zkey)`. For **`EDKEY`** (Ed25519, RFC 8032 / Curve25519, RFC 7748), `ztype || zkey` is `4 + 32 = 36 bytes`, fitting cleanly inside a single DNS-compatible label. Examples use `.gns.alt` in compliance with **RFC 9476** to avoid colliding with ICANN DNS TLDs.
- **Query & Storage Privacy (`ZKDF` + `CTR-AES256`)**: Inspired by **Tor Proposal 224** (v3 onion services), GNS derives a blinded key per `(zkey, label)` pair (`zkey' := ZKDF(zkey, label)`) and encrypts resource records with `CTR-AES256`. DHT nodes store and verify signatures under `zkey'` without learning either the parent zone key or the plaintext label.
- **PoW-Protected Key Revocation**: Emergency zone revocations require `Z = 32` proofs-of-work with an average leading-zero difficulty `D = 22` (explicitly banning integer truncation when evaluating `D'`) to prevent revocation-flood DoS attacks on the DHT.
- **DNS Interoperability**: GNUnet `0.25.0` improved `NAMESTORE` performance and DNS zone import (`AXFR`), alongside NGI Zero Entrust work on GNS-to-DNS migration and a public test registrar (`fcfs.gnunet.org`) integrated with GNU Taler ([GNUnet 2025 News](https://www.gnunet.org/en/news/oldnews-2025.html)).

---

## 3. GNUnet `0.25.0` → `0.26.2` Runtime Evolution & Failure Modes

| Release               | Date                  | Key Changes & Breaking Boundaries                                                                                                                                                                                                                                                                                            |
| :-------------------- | :-------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.25.0`**          | Sep 17, 2025          | New **`CAKE`** `CORE` secure channel (KEMTLS variant, `X25519 + XChaCha20-Poly1305`, borrowing TLS/DTLS 1.3 RFC 8446/9147); **`PILS`** (`LSD0014`) context-derived Peer IDs; autotools removed; `gnunet-gtk` retired; wire-incompatible with `0.24.x` ([`0.25.0` Notes](https://www.gnunet.org/en/news/2025-09-0.25.0.html)) |
| **`0.26.0`–`0.26.2`** | Nov 13 – Dec 23, 2025 | Breaking cryptographic key-object misuse hardening across library APIs; wire-incompatible with `0.25.x`; bugfix patches `0.26.1` & `0.26.2` ([`0.26.0` Notes](https://www.gnunet.org/en/news/2025-11-0.26.0.html); [2025 News](https://www.gnunet.org/en/news/oldnews-2025.html))                                            |

### Documented Operational Limitations (Upstream Self-Disclosure)

GNUnet's maintainers are refreshingly candid in their `0.26.0` release notes:

- **Known major issues** in `TRANSPORT` and potential regressions in the rewritten `CORE` subsystem.
- **Moderate performance limitations** in `CADET` (end-to-end encrypted routing) and design/usability issues in `FS` (file sharing).
- **Critical mobile privacy gaps** and a small live peer set, explicitly classifying `0.26.x` as suitable only for early adopters.
- **No cross-minor wire compatibility**: Upgrades between `0.24.x`, `0.25.x`, and `0.26.x` partition the network.

---

## 4. Comparison Matrix: GNUnet / GNS vs. Iroh `pkarr`, Arti, Veilid, and Yggdrasil

| System                                 | Primary Strength                                         | Naming & Discovery                                                    | Transport & Language                    | Production Readiness (2026)                                                                                                               | Fit for `id` / `fleet`                                                         |
| :------------------------------------- | :------------------------------------------------------- | :-------------------------------------------------------------------- | :-------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **GNUnet `0.26.2` + GNS (`RFC 9498`)** | **Blinded-key petname naming** + `PILS` mobility privacy | `GNS` (`EDKEY` `ZKDF` + `CTR-AES256`, `.gns.alt`)                     | C (`CAKE` KEMTLS, `TRANSPORT`, `CADET`) | Research / early adopter (wire breaks per `0.2x`, `TRANSPORT` issues)                                                                     | **Borrow GNS blinding & `PILS` concepts**; skip C runtime                      |
| **Iroh + `pkarr` (Mainline DHT)**      | Fast QUIC hole-punching + relays + Rust ecosystem        | `pkarr` Ed25519 DNS packets on BitTorrent DHT (**unblinded queries**) | Rust (`quinn` QUIC + HTTP relays)       | Production-ready ([sibling](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md))                          | **Primary `id` transport**; pair with GNS-style blinding for private discovery |
| **Arti (`1.4`–`2.9`, Rust Tor)**       | Strongest deployed anonymity set & onion services        | `.onion` v3 (Tor Prop 224 blinded keys)                               | Rust (Tor onion routing, Conflux)       | Production client / maturing relay ([sibling](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)) | High-anonymity optional transport for `id`                                     |
| **Yggdrasil (`0.5.15`)**               | Compact IPv6 compact-routing overlay mesh                | Cryptographic `200::/7` IPv6 addresses                                | Go (`Ironwood` spanning tree + QUIC)    | Production homelab mesh ([sibling](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md))                  | Homelab / `fleet` IPv6 overlay                                                 |

---

## 5. Sources & References

1. [RFC Editor — RFC 9498: The GNU Name System (Nov 20, 2023)](https://www.rfc-editor.org/info/rfc9498/) — Verified `zTLD`, `EDKEY` (4+32 byte Ed25519), `ZKDF` (Tor Prop 224) blinding, `CTR-AES256` record encryption, `.gns.alt` (`RFC 9476`), and PoW revocation (`Z=32`, `D=22`).
2. [IETF Datatracker — RFC 9498 History](https://datatracker.ietf.org/doc/rfc9498/history/) — Verified Informational status, 74-page spec, and May 20, 2026 metadata update.
3. [GNUnet — `0.26.0` Release Announcement (Nov 13, 2025)](https://www.gnunet.org/en/news/2025-11-0.26.0.html) — Verified crypto key-object hardening, wire incompatibility with `0.25.x`, and explicit `TRANSPORT`/`CORE`/`CADET` known issues.
4. [GNUnet — `0.25.0` Release Announcement (Sep 17, 2025)](https://www.gnunet.org/en/news/2025-09-0.25.0.html) — Verified `CAKE` KEMTLS-style `CORE` (`X25519 + XChaCha20-Poly1305`), `PILS` (`LSD0014`), `NAMESTORE` updates, autotools removal, and `gnunet-gtk` retirement.
5. [GNUnet — 2025 News Archive](https://www.gnunet.org/en/news/oldnews-2025.html) — Verified `0.26.2` (Dec 23, 2025), `libgnunetchat 0.6.0`, and `fcfs.gnunet.org` + GNU Taler registrar testing.

### Related Sibling Catalog References

- [Iroh `pkarr` & Mainline DHT Node/Content Discovery: Privacy & PQ Limits](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [Pubky Homeserver `0.2.0` & SDK: `pkarr`, Grant/PoP Auth & Credible Exit](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md)
- [Arti `1.4`–`2.9` (2025–2026): Rust Tor, CGO, Conflux, Onion Services & Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
- [I2P `2.10`–`2.14.1`, `i2pd 3.0` & Rust Emissary vs. Arti, Veilid, Nym & Iroh](./i2p-210-to-2141-i2pd-300-and-rust-emissary-2025-2026-prop169-ml-kem-ntcp2-ssu2-garlic-routing-and-vs-arti-veilid-nym-iroh-for-id-and-fleet-2026.md)
- [Yggdrasil `0.5.15`: Ironwood IPv6 Mesh Routing, QUIC SNI & Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)

# Zigbee 4.0 & Suzi Sub-GHz and IETF CoAP / OSCORE / EDHOC (`RFC 9528` / `lakers`) (2025–2026): Constrained Mesh & End-to-End Object Security vs. Thread 1.4 / Matter 1.6.1 and Meshtastic

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
- **Scope**: Connectivity Standards Alliance (CSA) **Zigbee 4.0** & **Suzi** Sub-GHz (`2025`–`2026`), **IETF CoAP / OSCORE / EDHOC** (`RFC 7252`, `RFC 8613`, `RFC 9147`, `RFC 9528`, `RFC 9668`, `RFC 9853`, `RFC 9876`, plus active 2026 Group OSCORE / ACE / EST drafts), and pure-Rust `no_std` **`lakers`** (`github.com/lake-rs/lakers`) evaluated against Thread 1.4 / Matter 1.6.1, Meshtastic/LoRa, and Zenoh-Pico / Iroh for homelab and `developing-today/code` (`id`, `fleet`) edge architectures.

## 1. Executive Summary

By late 2026, constrained wireless networking has bifurcated cleanly across two complementary design axes that directly matter for local-first homelab telemetry and `id` / `fleet` edge gateways:

1. **Sub-GHz Mesh Expansion in the CSA Ecosystem (Zigbee 4.0 + Suzi)**: Announced on November 18, 2025, **Zigbee 4.0** modernizes Zigbee security and commissioning (BDB `3.1`, Zigbee PRO R23, Dynamic Link Keys, dynamic router/sleepy role switching, and Inter-PAN filtering) while preserving backward compatibility with Zigbee `3.0` (whose certification remains valid for at least 18 months). **Suzi**, the Sub-GHz extension of Zigbee, opened certification on **September 2, 2026**, adding `868 MHz` (`100 kbit/s` in Europe) and `915`–`921 MHz` (`500 kbit/s` in North America) with CSA-claimed **1 km+ single-hop range** (versus `10`–`30 m` indoors at `2.4 GHz`) and dual-band `2.4 GHz` + Sub-GHz bridge devices. Crucially, Zigbee devices still integrate with Matter only via a **bridge** rather than natively, and Thread Group answered Suzi on **December 16, 2026** with **Tweed 1.0** (`100 kbps` Sub-GHz commercial/industrial Thread).
2. **Proxy-Surviving End-to-End Object Security over Constrained Links (IETF CoAP + OSCORE + EDHOC + Rust `lakers`)**: Unlike link-layer mesh security (Zigbee) or hop-by-hop transport security (DTLS terminated at a border router or gateway), **OSCORE** (`RFC 8613`) encrypts and authenticates CoAP (`RFC 7252`) payloads and sensitive headers at the application object layer using COSE, surviving untrusted HTTP/CoAP proxies and store-and-forward relays. Paired with **EDHOC** (`RFC 9528`, March 2024) and its CoAP/OSCORE piggybacking profile (**`RFC 9668`**, November 2024), constrained microcontrollers can establish authenticated OSCORE contexts in a fraction of DTLS handshake bytes. Throughout 2026, IETF CoRE and ACE working groups advanced **Group OSCORE** (`draft-ietf-core-oscore-groupcomm-26`), **ACE Group OSCORE** (`draft-ietf-ace-group-oscore-profile-07`, Jul 2026), **EST over CoAP+EDHOC+OSCORE** (`draft-ietf-ace-coap-est-oscore-12`, Nov 2026), and **OSCORE-Capable Proxies** (`draft-ietf-core-oscore-capable-proxies-08`, Nov 2026), alongside **`RFC 9853`** (March 2026, DTLS `1.3` Connection ID return-routability checks). On the implementation side, **`lakers`** (`github.com/lake-rs/lakers`) provides a pure-Rust, `no_std`, zero-heap EDHOC + OSCORE implementation targeting ARM Cortex-M microcontrollers with formal-verification alignment.

For `developing-today/code`, the architectural takeaway is crisp: **do not conflate radio transport with end-to-end trust**. Zigbee `4.0` / Suzi is an economical commodity sensor/actuator fabric (~\$2.70 single-unit / ~\$1.75 at 1k qty for entry-level 802.15.4 + BLE modules, ~`5 mA` TX/RX at `0 dBm`, `< 1 µA` sleep) that terminates trust at a coordinator/bridge, whereas **CoAP + OSCORE + EDHOC (`lakers`)** is the cleanest IETF-standard pattern when constrained `no_std` Rust nodes (e.g., homelab rack power controllers or remote edge sensors) must authenticate and exchange end-to-end encrypted telemetry through untrusted relays before handing off to **Iroh** or **Zenoh** on the LAN/WAN backbone.

## 2. Zigbee 4.0 & Suzi Sub-GHz (2025–2026 Architecture)

### 2.1 CSA Release Timeline & Certification Boundaries

| Milestone | Date | Scope & Compatibility Notes |
| --- | --- | --- |
| **Zigbee 4.0 & Suzi Announcement** | Nov 18, 2025 | CSA unveils Zigbee `4.0` security/commissioning upgrades and the **Suzi** Sub-GHz brand; Zigbee `4.0` certification opens while Zigbee `3.0` certification remains valid for at least 18 months ([CSA Announcement](https://csa-iot.org/newsroom/the-connectivity-standards-alliance-announces-zigbee-4-0-and-suzi-empowering-the-next-generation-of-secure-interoperable-iot-devices/)). |
| **Silicon Labs Zigbee SDK `9.0`** | Jan 22, 2026 | Initial vendor SDK release implementing Zigbee `4.0`, BDB `3.1`, and Zigbee PRO R23 features. |
| **EmberZNet `9.0.2.0` (Prod Ready)** | May 4, 2026 | Production certification-ready stack supporting Dynamic Link Key joining, Trust Center extensions, dynamic router/sleepy switching, Inter-PAN filtering, and Series 3 boards ([zigpy Discussion #1708](https://github.com/zigpy/zigpy/discussions/1708)). |
| **Suzi Certification Opens** | Sep 2, 2026 | Sub-GHz Zigbee certification opens for `800 MHz` (EU) and `900 MHz` (NA) devices and dual-band `2.4 GHz` + Sub-GHz bridges ([CSA Announcement](https://csa-iot.org/newsroom/the-connectivity-standards-alliance-announces-zigbee-4-0-and-suzi-empowering-the-next-generation-of-secure-interoperable-iot-devices/)). |
| **Thread Group Tweed `1.0`** | Dec 16, 2026 | Thread Group's Sub-GHz commercial/industrial counterpart (`100 kbps`), establishing a direct Sub-GHz IPv6 mesh rival to Suzi ([zigpy Discussion #1708](https://github.com/zigpy/zigpy/discussions/1708)). |

### 2.2 Suzi RF Parameters, Power & Cost Profile

- **Regional Bands & Data Rates**: Suzi operates in the **`800 MHz` band in Europe** (`100 kbit/s` at `868 MHz`) and the **`900 MHz` band in North America** (`500 kbit/s` across `915`–`921 MHz`), preserving `127`-byte IEEE 802.15.4 frame sizes ([Nebula TechLab Dec 2026](https://www.nebula-techlab.com/blog/zigbee-protocol-pros-and-cons/)).
- **Range & Penetration**: CSA claims **1 km+ per hop** in Sub-GHz line-of-sight/outdoor or multi-wall deployments, compared to `10`–`30 m` typical indoor reach for `2.4 GHz` Zigbee (which competes directly with Wi-Fi and BLE).
- **Dual-Band Bridging**: Dual-band `2.4 GHz` + Sub-GHz bridge nodes connect legacy `2.4 GHz` Zigbee `3.0`/`4.0` meshes to long-range Suzi perimeter devices (outbuildings, meters, gates, exterior sensors) without breaking existing cluster semantics.
- **Hardware Economics (Dec 2026)**: Entry-level `802.15.4` + BLE radio modules cost roughly **\$2.70** in single-unit quantities and **\$1.75** at `1,000`-unit volume, drawing ~`5 mA` in TX/RX (`0 dBm`) and **`< 1 µA`** in deep sleep ([Nebula TechLab Dec 2026](https://www.nebula-techlab.com/blog/zigbee-protocol-pros-and-cons/)).

### 2.3 Security, Commissioning & Matter Interoperability Limits

- **Zigbee 4.0 Hardening**: Builds on **Zigbee PRO R23** and **Base Device Behavior (BDB) `3.1`** to replace static well-known link keys with **Dynamic Link Key** negotiation during joining, extends Trust Center security policies, adds **Inter-PAN frame filtering** to reduce out-of-network spoofing, and introduces **dynamic node-type switching** so mains-capable or hybrid devices can shift between routing and sleepy end-device roles.
- **Zigbee Direct vs. Matter Bridging**: **Zigbee Direct** enables direct BLE smartphone commissioning and local control without a dedicated hub, but remote access and multi-fabric smart-home integration still require a gateway. Critically, **Zigbee `4.0` / Suzi devices do not speak IPv6/Matter natively**—they remain exposed to Matter `1.4`–`1.6.1` fabrics exclusively through a **Matter Bridge** translator, which becomes the trust and availability chokepoint.

## 3. IETF CoAP, OSCORE, EDHOC & 2026 Draft Progression

Where Zigbee relies on a network-layer mesh key and coordinator trust center, the IETF CoRE/ACE/LAKE stack provides **RESTful, UDP-native, end-to-end object security** that works over any IP/6LoWPAN/Thread/Wi-Fi/cellular/proxy path.

### 3.1 Published Core RFC Stack

| Standard | Publication | Role in Constrained Security Architecture |
| --- | --- | --- |
| **CoAP (`RFC 7252`)** | Jun 2014 | Compact REST protocol with a **4-byte UDP header**, Confirmable/Non-confirmable messaging, **Observe** pub/sub, and **Block1 / Block2** block-wise transfers for payloads exceeding 6LoWPAN MTUs ([Safeguard CoAP/OSCORE Oct 2026](https://safeguard.sh/resources/blog/coap-explained-rfc-7252-dtls-and-oscore)). |
| **OSCORE (`RFC 8613`)** | Jul 2019 | End-to-end COSE object security encrypting CoAP payloads and sensitive options while leaving proxy-routing options readable, so **untrusted CoAP or HTTP-to-CoAP proxies cannot read or tamper with messages** ([Safeguard CoAP/OSCORE Oct 2026](https://safeguard.sh/resources/blog/coap-explained-rfc-7252-dtls-and-oscore)). |
| **DTLS `1.3` (`RFC 9147`) + `RFC 9853`** | Apr 2022 / Mar 2026 | Transport-layer UDP security; **`RFC 9853` (March 2026)** adds DTLS Connection ID (CID) return-routability checks to prevent amplification/spoofing when constrained nodes roam across NATs or IP addresses. |
| **EDHOC (`RFC 9528`)** | Mar 2024 | Ephemeral Diffie-Hellman Over COSE: ultra-compact 3-message authenticated key exchange (`CBOR`/`COSE`) specifically designed to derive **OSCORE security contexts** with minimal flash, RAM, and air-time overhead. |
| **EDHOC + CoAP/OSCORE (`RFC 9668`)** | Nov 2024 | Defines the combined **EDHOC + OSCORE** option so a constrained client piggybacks its final EDHOC message onto its **first OSCORE-protected CoAP request**, eliminating an entire round trip over high-latency/lossy links. |
| **CoAP Content-Format (`RFC 9876`)** | 2025/2026 | Updates CoAP Content-Format registry governance for compact CBOR/COSE media-type negotiation ([Safeguard CoAP/OSCORE Oct 2026](https://safeguard.sh/resources/blog/coap-explained-rfc-7252-dtls-and-oscore)). |

### 3.2 Active 2026 IETF Drafts Extending OSCORE & EDHOC

Four active 2026 drafts close the operational gaps that previously limited OSCORE in fleet deployments:

1. **Group OSCORE (`draft-ietf-core-oscore-groupcomm-26`)**: Extends OSCORE from unicast pairs to **one-to-many multicast / group CoAP communications** (both group-mode signed requests and pairwise-mode responses), enabling authenticated local multicast commands (e.g., lighting scenes, rack-wide emergency power-off) without per-device unicast storms ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-core-oscore-groupcomm/26/)).
2. **ACE Group OSCORE Profile (`draft-ietf-ace-group-oscore-profile-07`, Jul 6, 2026)**: Integrates Group OSCORE key distribution and membership authorization with the OAuth-derived ACE framework so an Authorization Server can issue scoped, expiring group credentials to constrained nodes ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-ace-group-oscore-profile/)).
3. **EST over CoAP with EDHOC & OSCORE (`draft-ietf-ace-coap-est-oscore-12`, Nov 2, 2026)**: Specifies Enrollment over Secure Transport (EST) certificate provisioning protected by **EDHOC + OSCORE** (instead of DTLS), mandating CoAP **Block1/Block2** fragmentation to avoid brittle 6LoWPAN IP-layer fragmentation during X.509/C509 certificate issuance ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-ace-coap-est-oscore/)).
4. **OSCORE-Capable Proxies (`draft-ietf-core-oscore-capable-proxies-08`, Nov 2, 2026)**: Formalizes nested OSCORE (inner client-to-server OSCORE + outer client-to-proxy OSCORE) so edge gateways can enforce rate-limiting or routing policies without ever seeing plaintext application payloads ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-core-oscore-capable-proxies/)).

### 3.3 Pure-Rust Embedded Implementation: `lakers` (`github.com/lake-rs/lakers`)

For Rust-first embedded systems, **`lakers`** (`github.com/lake-rs/lakers`) implements **EDHOC (`RFC 9528`) + OSCORE** in **pure Rust, `no_std`, with zero dynamic heap allocation**, specifically targeting **ARM Cortex-M** microcontrollers (and portable to RISC-V/ESP32 targets via Rust crypto traits) ([From RFC to Proof, William Takeshi Pereira](https://www.datocms-assets.com/98516/1794492359-williamtakeshipereira-from-rfc-to-proof.pdf)).

Key engineering advantages of `lakers` over traditional C DTLS stacks (e.g., `mbedTLS` / `wolfSSL`) on constrained MCUs:

- **Zero-heap determinism**: Eliminates allocator fragmentation and out-of-memory faults on `32`–`256 KiB` SRAM MCUs.
- **Memory safety + formal verification lineage**: Designed alongside formal verification workflows ("From RFC to Proof") to align Rust state machines directly with the `RFC 9528` state transitions and cryptographic key schedule.
- **End-to-end proxy traversal**: Because `lakers` produces OSCORE contexts rather than link-local transport sessions, an MCU behind a Thread Border Router, Wi-Fi NAT, or untrusted CoAP-to-HTTP relay maintains an unbroken cryptographic boundary straight to an `id` / `fleet` ingestion service.

## 4. Protocol Comparison Matrix (Late 2026)

| Dimension | Zigbee `4.0` + Suzi | CoAP + OSCORE + EDHOC (`lakers`) | Thread `1.4` / Matter `1.6.1` | Meshtastic (`2.6`–`2.8` LoRa) | Zenoh-Pico / Iroh |
| --- | --- | --- | --- | --- | --- |
| **OSI Layer & Transport** | Full IEEE `802.15.4` stack (non-IPv6 mesh) | Application + object security over UDP/IPv6/6LoWPAN | IPv6/6LoWPAN mesh (Thread) + CASE/TCP/UDP (Matter) | Sub-GHz LoRa chirp spread spectrum (non-IP) | IP/UDP/QUIC pub-sub & P2P streams |
| **Frequency & Hop Range** | `2.4 GHz` (`10`–`30 m`) + Suzi `868`/`915`–`921 MHz` (`1 km+` hop) | Transport-agnostic (runs over Thread, Wi-Fi, BLE, cellular) | `2.4 GHz` (`10`–`30 m`); Thread Tweed `1.0` adds `100 kbps` Sub-GHz | `868`/`915 MHz` (`2`–`20+ km` LoS, low bitrate) | Ethernet / Wi-Fi / WAN / cellular |
| **End-to-End Through Untrusted Proxies** | **No** (trust terminates at coordinator / Matter bridge) | **Yes** (native OSCORE object encryption + `draft-ietf-core-oscore-capable-proxies-08`) | Partial (Matter CASE is E2E on IP, but border/bridge translations vary) | Partial (PKI DMs in `2.5+`, channel PSK on broadcast) | **Yes** (Iroh QUIC TLS/PQ E2E over untrusted relays) |
| **MCU Footprint & Rust Story** | C vendor SDKs (EmberZNet `9.0.2.0`), Python host (`zigpy`) | **`no_std`, no-heap Rust (`lakers`)** on Cortex-M | OpenThread C++ + `rs-matter` Rust | C++ firmware (ESP32/nRF52) | `zenoh-pico` (C) / `iroh` (std Rust) |
| **Best Fit** | Low-cost battery sensors, switches, long-range Sub-GHz home/yard devices | Custom `no_std` Rust MCUs needing E2E authenticated REST/telemetry through relays | Mainstream consumer smart-home multi-admin ecosystems | Off-grid text/GPS emergency & outdoor mesh | High-throughput LAN/WAN telemetry, P2P sync, and `id` / `fleet` services |

## 5. Architectural Guidance for Homelab & `developing-today/code` (`id`, `fleet`)

1. **Separate Commodity Home Automation from Trusted Infrastructure Control**:
   - Use **Zigbee `4.0` / Suzi** (via `zigpy` / Home Assistant or a dedicated Matter bridge) for off-the-shelf environmental sensors, contact switches, and long-range outbuilding/perimeter monitors where ~\$1.75–\$2.70 modules and `< 1 µA` sleep matter. Keep Zigbee coordinators on an isolated IoT VLAN and never rely on Zigbee network keys as an authorization boundary for rack or server control.
   - Use **CoAP + OSCORE + EDHOC (`lakers`)** for **custom Rust `no_std` firmware** (such as homelab ESP32/Cortex-M ATX power controllers, rack environmental watchdogs, or remote field nodes) where commands must remain cryptographically authenticated end-to-end even when routed through an untrusted gateway or store-and-forward CoAP proxy.
2. **Adopt `RFC 9668` Piggybacking + `draft-ietf-ace-coap-est-oscore-12` Patterns for Edge Provisioning**:
   - When bootstrapping new `fleet` edge microcontrollers, follow the `RFC 9668` single-trip EDHOC+OSCORE request pattern for wake-sleep battery nodes and enforce CoAP Block1/Block2 chunking (per `draft-ietf-ace-coap-est-oscore-12`) for credential/certificate rotation so 6LoWPAN/Sub-GHz links never drop oversized packets.
3. **Bridge Constrained OSCORE Telemetry into `id` / `fleet` Backbones Cleanly**:
   - Terminate **radio framing** (Thread / 6LoWPAN / Wi-Fi) at a local homelab gateway while preserving **OSCORE ciphertext** or translating verified OSCORE sender identities into **Iroh** (`NodeId`) / **Zenoh** topics with **BLAKE3** content digests—avoiding cleartext MQTT brokers as implicit trust anchors.
4. **Watch the 2027 Sub-GHz Convergence (Suzi vs. Thread Tweed `1.0`)**:
   - With Suzi certification open since September 2026 and Thread Group's Tweed `1.0` announced in December 2026, avoid locking custom hardware PCBs into single-protocol `2.4 GHz`-only radios if Sub-GHz range is required; favor dual-band `802.15.4` silicon capable of running either IPv6/6LoWPAN (for OSCORE/Thread) or Zigbee `4.0`/Suzi.

## 6. Related Research Catalog Entries

- [Meshtastic `2.6`–`2.7.26` & `2.8`-alpha (2025–2026): LoRa Next-Hop Routing, X25519 PKI CVEs, and MeshCore vs. Reticulum](./meshtastic-26-to-2726-and-28-alpha-2025-2026-lora-next-hop-routing-x25519-pki-cves-and-meshcore-vs-reticulum-2026.md)
- [Eclipse Zenoh `1.5`–`1.7` (2025–2026): Rust Pub/Sub, Queryables, Zero-Copy SHM, Mixed Reliability, QUIC, and `zenoh-pico`](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
- [Iroh `1.5`–`1.7` Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [BLAKE3 `1.8.0`–`1.8.9` and Bao Tree (2025–2026): Hazmat API, Wasm SIMD, Supply-Chain, and AVX-512 Hardening](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [Hickory DNS `0.26.0`–`0.26.4` (Dec 2026): DoQ, DoH3, RFC 9539, Android DNS, Cloudflare H3 GREASE, and DNSSEC CVE Hardening for `id` & `fleet`](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Automerge `3.6` / Repo `3.0` GA, Keyhive, Padme Zeroization, Keyline, Subduction, Hyper-Iroh `1.0`, and Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

## 7. Primary Sources

| Source | Focus | URL |
| --- | --- | --- |
| Connectivity Standards Alliance (CSA) | Zigbee `4.0` & Suzi announcement, Nov 2025–Sep 2026 certification timeline | https://csa-iot.org/newsroom/the-connectivity-standards-alliance-announces-zigbee-4-0-and-suzi-empowering-the-next-generation-of-secure-interoperable-iot-devices/ |
| Nebula TechLab (Dec 2026) | Suzi `868`/`915`–`921 MHz` specs, `1 km+` range, BOM cost & power profile | https://www.nebula-techlab.com/blog/zigbee-protocol-pros-and-cons/ |
| `zigpy` GitHub Discussion #1708 | Silicon Labs SDK `9.0` / EmberZNet `9.0.2.0`, BDB `3.1`, PRO R23, Tweed `1.0` | https://github.com/zigpy/zigpy/discussions/1708 |
| Safeguard Engineering (Oct 2026) | CoAP `RFC 7252`, OSCORE `RFC 8613`, DTLS `1.3` / `RFC 9853`, `RFC 9876`, EDHOC `RFC 9528` / `RFC 9668` | https://safeguard.sh/resources/blog/coap-explained-rfc-7252-dtls-and-oscore |
| IETF Datatracker (`core-oscore-groupcomm-26`) | Group OSCORE multicast/group CoAP end-to-end security | https://datatracker.ietf.org/doc/draft-ietf-core-oscore-groupcomm/26/ |
| IETF Datatracker (`ace-group-oscore-profile-07`) | ACE Group OSCORE authorization profile (Jul 2026) | https://datatracker.ietf.org/doc/draft-ietf-ace-group-oscore-profile/ |
| IETF Datatracker (`ace-coap-est-oscore-12`) | EST enrollment over CoAP + EDHOC + OSCORE with Block1/Block2 (Nov 2026) | https://datatracker.ietf.org/doc/draft-ietf-ace-coap-est-oscore/ |
| IETF Datatracker (`core-oscore-capable-proxies-08`) | OSCORE-capable proxy nested security model (Nov 2026) | https://datatracker.ietf.org/doc/draft-ietf-core-oscore-capable-proxies/ |
| William Takeshi Pereira (*From RFC to Proof*) | Pure-Rust `no_std`, no-heap `lakers` EDHOC + OSCORE for Cortex-M | https://www.datocms-assets.com/98516/1794492359-williamtakeshipereira-from-rfc-to-proof.pdf |

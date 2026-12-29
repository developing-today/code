# OpenThread / Thread 1.4 & Matter 1.4–1.6.1 (2025–2026): TREL, Credential Sharing, WebRTC Cameras, Full TCP, Joint Fabric, Groupcast & `rs-matter` for Homelab and `id`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Series Slug**: `research-library-lane2-b134-v1`
- **Status**: Completed (`2026-12-28`)
- **Next Refresh**: `2027-04-01` (Matter `1.6.x` Joint Fabric & Groupcast controller adoption across Apple/Google/Home Assistant; `rs-matter` official CSA certification milestone)
- **Tracking Refs**: `Refs #20785`

## Executive Summary

Across 2025–2026, the **Thread 1.4** IPv6 low-power mesh specification and the Connectivity Standards Alliance's **Matter `1.4` → `1.6.1`** application layer closed several foundational local-first gaps that previously fractured home and edge-device networks into vendor silos:

- **Thread 1.4 & OpenThread SDK `3.1.2` (mandatory certification standard since January 1, 2026)**: Standardized **Thread Credential Sharing** (ephemeral "Thread Administrator Passcode" for unifying multi-vendor border routers into one mesh), **TREL (Thread Radio Encapsulation Link / Thread over Infrastructure)** to bridge Thread partitions across Wi-Fi/Ethernet, standard **TCP bulk transfer**, **NAT64 / IPv4-IPv6 public internet connectivity**, **TLS/TCP DNS-SD subscriptions**, and **Network Diagnostics**. OpenThread SDK `3.1.0`–`3.1.2` (October 14, 2026) added Thread `1.4` OTBR qualification in both RCP and NCP modes, Host/NCP NAT64 + TREL, and Android 15 OTBR CPC Spinel proxy support.
- **Matter `1.4.1` → `1.5.1` → `1.6.1` (May 2025 – September 2026)**:
  - **`1.4.2` (Aug 11, 2025)**: Wi-Fi-only commissioning (no BLE), Vendor ID verification, **Certificate Revocation Lists (CRLs)**, quieter battery reporting, and **mandatory Thread 1.4 certification** for Home Router/Access Point (HRAP) border routers.
  - **`1.5` (Nov 20, 2025; 1,006 certified models by Dec 2026) & `1.5.1` (Mar 31, 2026; 189 models)**: Standardized **cameras & video doorbells** over **WebRTC** (live video, two-way audio, PTZ, privacy zones) and **Push-AV / CMAF Interface-2 HLS & DASH** recording uploads, **HEIC snapshots**, unified **Closures**, soil sensors, utility energy tariffs/grid carbon intensity, and **full TCP transport** for bulk data and OTA firmware updates.
  - **`1.6` (Jun 17, 2026; 48 certified models by Dec 2026) & `1.6.1` (Sep 2026)**: **Offline bi-directional NFC commissioning** (prior to power-on), **Joint Fabric** (multiple authorized controllers sharing a single Matter fabric rather than duplicating fabrics via Multi-Admin), **Partitioned CRLs** (splitting revocation lists for constrained networks), and **certifiable Groupcast** multicast (`1.6.1`).
- **Embedded Rust (`rs-matter` & `matter-peek`, Nov 2026)**: The pure-Rust, `no_std`, no-alloc, async-first **`rs-matter`** stack reached Matter `1.6` feature completeness (~60 KB `.bss`, ~20 KB stack; ~600–650 KB flash with Thread + BLE Coex on nRF52840; supports ESP32XX via `rs-matter-embassy` and `esp-idf-matter` `0.1.0`, plus a reproducible `flake.nix`). Sysgrok also open-sourced **`matter-peek`** (MIT/Apache-2.0, Linux/Windows/Android), a local-only Matter diagnostics and multi-admin CLI/app built on `rs-matter`.
- **Relevance to `developing-today/code` (`id`, `fleet`, Homelab)**: Thread `1.4` + Matter `1.6.1` Joint Fabric and Partitioned CRLs offer concrete, battle-tested patterns for **constrained-device federation, partitioned revocation, and multi-admin LAN control**—directly relevant to Drew's ESP32 homelab controllers and `id`'s local-first capability/revocation architecture—while remaining strictly complementary to Iroh/QUIC/NATS/Zenoh rather than a replacement for wide-area P2P sync.

---

## 1. Thread 1.4 & OpenThread Architecture (`2025`–`2026`)

Thread is an IEEE 802.15.4-based, IPv6-native (6LoWPAN) wireless mesh protocol with no single point of failure, automatic leader/router election (up to 32 Mesh Extenders/routers, with automatic promotion below 16), and native IPv6 addressing that avoids proprietary Zigbee application-layer translation bridges.

### 1.1 Mandatory Thread 1.4 Border Router Capabilities

Effective **January 1, 2026**, Thread `1.4.0` became the Thread Group's sole certified standard ([Matter Homelab 2026](https://matterhomelab.com/posts/best-thread-border-router-for-a-large-house/)), and Matter `1.4.2` mandates Thread `1.4` certification for HRAP border routers ([Matter & Thread 2026](https://datawiresolutions.com/blog/matter-thread-explained-2026)). Key Border Router capabilities documented in Silicon Labs OpenThread SDK `2.4.7.0`–`2.4.8.0` and `3.1.0`–`3.1.2` ([SiLabs OpenThread 2.4.8.0](https://www.silabs.com/documents/public/release-notes/open-thread-release-notes-2.4.8.0.pdf), [SiLabs OpenThread 3.1.2](https://docs.silabs.com/sisdk-release-notes/latest/sisdk-ot-release-notes/sisdk-ot-sdk-release-notes)):

1. **Thread Credential Sharing**: Standardizes administrator authentication to a Thread Border Router using a short ephemeral **"Thread Administrator Passcode"**, allowing multi-vendor border routers (e.g., Apple `tvOS 27`, Samsung SmartThings firmware `0.58.10`, Google Home, and Home Assistant OTBR) to join a single unified mesh instead of spawning competing isolated Thread networks.
2. **Thread over Infrastructure (TREL — Thread Radio Encapsulation Link)**: Encapsulates Thread frames over Ethernet and Wi-Fi LAN links so physically separated 802.15.4 islands (e.g., detached garages or multi-floor concrete buildings) merge into one logical Thread partition over wired/Wi-Fi backbones.
3. **Standard TCP Bulk Transfer & TLS/TCP DNS-SD**: Promotes TCP to a standard Thread stack component to fix UDP fragmentation/throughput bottlenecks for OTA firmware and bulk payloads, and runs DNS-SD service subscriptions over TLS/TCP where large service lists exceed UDP packet sizes.
4. **Public Internet Connectivity (IPv4/IPv6 + NAT64)** and **Network Diagnostics**: Enables structured enumeration of transient mesh roles and state reconstruction, plus NAT64 bridging for IPv4-only endpoints.
5. **Commercial TCAT (Thread over Authenticated TLS)**: Provides certificate-authenticated commissioning over TLS for commercial/enterprise fleets (present in SDKs, with enterprise adoption still ramping).
6. **OpenThread SDK `3.1.0`–`3.1.2` (Oct 14, 2026)**: Added Thread `1.4` qualification for OTBR in **NCP** mode alongside **RCP** mode, NAT64 + TREL for Host/NCP, bare-metal/FreeRTOS SoC empty FTD templates, upstream DNS forwarding fixes on NCP, and **Android 15 OTBR** with CPC Spinel proxy support.

---

## 2. Matter `1.4` → `1.6.1` Protocol Evolution (`2024`–`2026`)

Matter runs over IPv6 (Thread, Wi-Fi, Ethernet) with **PASE** (Passcode-Authenticated Session Establishment) for commissioning, **CASE** (Certificate-Authenticated Session Establishment) for operational sessions, **mDNS/DNS-SD** discovery, **TLV** encoding, and **BDX** (Bulk Data Exchange) for OTA updates.

| Version          | Release Date | Key Protocol & Device Additions                                                                                                                                                                             | Certified Footprint (Dec 2026)                                                                                      |
| :--------------- | :----------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| **Matter 1.4**   | Nov 7, 2024  | HRAP (routers/APs), Enhanced Multi-Admin, Long Idle Time (LIT) & Check-In, solar/batteries/heat pumps/water heaters                                                                                         | Broad baseline                                                                                                      |
| **Matter 1.4.1** | May 7, 2025  | NFC onboarding tags (tag read only; BLE still finishes setup), multi-device setup QR codes, Enhanced Setup Flow                                                                                             | Intermediate                                                                                                        |
| **Matter 1.4.2** | Aug 11, 2025 | **Wi-Fi-only commissioning** (no BLE), Vendor ID verification, **CRLs**, quieter battery reporting, **Thread 1.4 required for HRAP TBRs**                                                                   | Intermediate                                                                                                        |
| **Matter 1.5**   | Nov 20, 2025 | **WebRTC cameras & doorbells** (live video, 2-way audio, PTZ, privacy zones, Push-AV), **full TCP transport**, unified **Closures**, soil sensors, energy tariffs & grid carbon                             | **1,006 models** / 1,018 certs ([MatterCatalog 1.5](https://mattercatalog.com/matter-versions/1-5))                 |
| **Matter 1.5.1** | Mar 31, 2026 | Multi-stream camera delivery, **HEIC snapshots**, **HLS & DASH upload (CMAF Interface-2)**, chime/intercom fixes, ESP TCP & ICE fixes                                                                       | **189 models** ([MatterDevices 1.5](https://matterdevices.io/wiki/matter-1-5/))                                     |
| **Matter 1.6**   | Jun 17, 2026 | **Offline bi-directional NFC commissioning**, **Joint Fabric** shared multi-controller administration, **Partitioned CRLs**, Device Capability/Limits, Security Sensor Event History, unmounted alarm state | **48 models** (44 Wi-Fi, 2 Thread, 2 Ethernet) ([MatterCatalog 1.6](https://mattercatalog.com/matter-versions/1-6)) |
| **Matter 1.6.1** | Sep 2026     | **Certifiable Groupcast** (single-message multicast group control + auxiliary ACLs), optional chime volume/mute                                                                                             | SDK `v1.6.1.0` tagged Sep 25, 2026 ([MatterDevices 1.6](https://matterdevices.io/wiki/matter-1-6/))                 |

### 2.1 Architectural Highlights of `1.5`–`1.6.1`

- **Joint Fabric vs. Legacy Multi-Admin**: Legacy Multi-Admin forced every controller ecosystem (Apple, Google, Home Assistant) to commission its own separate operational fabric on each constrained device, multiplying flash/RAM fabric-table pressure and diverging ACLs. **Matter 1.6 Joint Fabric** lets authorized controllers share a **single Matter fabric**—also enabling industrial handover (contractors commission offline via NFC, then transfer administrative control to internal IT) ([CSA Matter 1.6](https://csa-iot.org/newsroom/matter-1-6-enables-more-intuitive-setup-multi-ecosystem-experiences-and-context-driven-control/), [Edison Smart](https://edisonsmart.com/matter-1-6-standardises-joint-fabric-network-administration/)).
- **Partitioned CRLs (`1.6`)**: Monolithic Certificate Revocation Lists introduced in `1.4.2` scale poorly over low-bandwidth 802.15.4 meshes. `1.6` splits revocation state into independently updatable partitions.
- **Controller Rollout Reality (Late 2026)**: **Home Assistant** supports Matter `1.5.1` (Matter Server `9.0`) and `1.6.1` + WebRTC camera API (`9.3.0`); **Samsung SmartThings** launched Matter cameras on November 20, 2026 (Aqara, Eve, Xthings) and reported `1.6` support in December 2026; **Amazon Echo** remains on the `1.5.1` SDK; **Homey** is certified on `1.5` ([MatterDevices 1.6](https://matterdevices.io/wiki/matter-1-6/), [MatterAlpha Timeline](https://www.matteralpha.com/matter-timeline)).

---

## 3. Pure-Rust Embedded Stack: `rs-matter` & `matter-peek` (Nov 2026)

Historically, Matter required Google/CSA's sprawling C++ `connectedhomeip` SDK. By November 2026, **`rs-matter`** reached Matter **`1.6` feature completeness** in pure Rust (`no_std`, no-alloc, async-first) ([crates.io/rs-matter](https://crates.io/crates/rs-matter), [Sysgrok](https://sysgrok.com/)):

- **Modular Crate Architecture**: Splits `rs-matter-tlv`, `rs-matter-crypto`, `rs-matter-cert`, `rs-matter-dm-core`, `rs-matter-dm-clusters` (IDL-generated), `rs-matter-transport` (MRP, UDP, TCP, BTP, mDNS), `rs-matter-sc` (PASE, CASE, Check-In), `rs-matter-bdx`, `rs-matter-onboard` (commissioner over IP/BLE), and `rs-matter-stack` to keep incremental Rust type-checking fast.
- **Resource Footprint (Verified Upstream Metrics)**:
  - Targets bare-metal MCUs down to **1 MB flash / 256 KB RAM**.
  - Minimal configuration sits at **~60 KB `.bss` and ~20 KB stack**; a minimal `rs-matter-embassy` firmware with Thread + BLE Coex on nRF52840 weighs **~600–650 KB flash**.
  - Targets **ESP32XX** (via `rs-matter-embassy` or `esp-idf-matter` `0.1.0`, Sep 20, 2026, supporting Wi-Fi/Thread/Ethernet + Bluedroid BLE commissioning — [docs.rs/esp-idf-matter](https://docs.rs/crate/esp-idf-matter/latest)), **nRF52840**, **RP2040/Pico W**, and ARM embedded Linux.
  - Ships a **`flake.nix`** pinning `nixpkgs` and the Rust toolchain for reproducible builds and runs official `connectedhomeip` YAML/Python integration suites via `cargo xtask itest`.
- **mDNS Reality Check**: `rs-matter` exposes **five** mDNS backends because cross-platform mDNS remains fragile (`avahi` and `systemd-resolved` recommended on Linux, `astro-dnssd` on macOS, `builtin` on Windows/MCUs).
- **`matter-peek` (Nov 2026, MIT/Apache-2.0)**: Local-only, account-free Rust diagnostic companion built on `rs-matter` (Linux, Windows, Android) that joins alongside Apple/Google/HA as an additional admin to inspect device uptime, Wi-Fi/Thread mesh links, free heap/stack, crash logs, full data models, and OTA updates.

---

## 4. Protocol Comparison: Thread 1.4 / Matter 1.6.1 vs. Meshtastic, Zenoh-Pico & Iroh

| Dimension                           | Thread `1.4` + Matter `1.6.1`                                           | Meshtastic `2.7` / LoRa            | Eclipse Zenoh `1.7` / `zenoh-pico`  | Iroh `1.x` (QUIC + PQ)            |
| :---------------------------------- | :---------------------------------------------------------------------- | :--------------------------------- | :---------------------------------- | :-------------------------------- |
| **PHY / Transport**                 | 802.15.4 (2.4 GHz) / Wi-Fi / Ethernet; IPv6, UDP/MRP, **TCP**, WebRTC   | Sub-GHz LoRa (long range, low bps) | UDP, TCP, QUIC, SHM, serial         | QUIC / UDP + relay v3 (WAN)       |
| **Topology & Range**                | Local LAN / building mesh (~10–30 m/hop, TREL over LAN)                 | Off-grid multi-km LoRa mesh        | LAN, WAN, and embedded `zenoh-pico` | Global NAT-traversed P2P          |
| **Identity & AuthZ**                | X.509 NOCs, PASE/CASE, **Joint Fabric**, **Partitioned CRLs**, ACLs     | X25519 PKI per-node keys           | TLS / mTLS / ACL router rules       | Ed25519 NodeID + X25519MLKEM768   |
| **MCU Footprint (`rs-matter` / C)** | ~60 KB `.bss`, ~600–650 KB flash (ESP32-C6 / nRF52840)                  | ~100–250 KB RAM (ESP32 / nRF52)    | `zenoh-pico` C (~tens of KB RAM)    | Too heavy for bare-metal MCUs     |
| **Primary Niche**                   | Standardized local-first smart devices, sensors, cameras, LAN actuators | Off-grid text/telemetry over km    | Robotics/homelab pub-sub + SHM      | Encrypted global P2P sync & blobs |

---

## 5. Failure Modes, Caveats & Operational Reality

1. **Vendor Rollout Lag vs. Spec Versions**: Even though Thread `1.4` became the only certified standard on January 1, 2026, retail border routers still ship mixed `1.3` and `1.4` firmware, and **only 48 models** held Matter `1.6` certificates as of December 2026 (only 2 of those over Thread). Do not assume multi-vendor Thread Credential Sharing or Joint Fabric works without checking exact firmware versions.
2. **mDNS & VLAN Traversal Fragility**: Matter discovery and TREL rely heavily on multicast mDNS/DNS-SD and IPv6 Router Advertisements (`SLAAC` / `RIO`). Across segmented homelab VLANs, broken mDNS reflectors or dropped IPv6 RAs cause intermittent "device offline" loops.
3. **Cloud Lock-In Above the Spec**: Matter `1.5`/`1.5.1` standardizes local WebRTC live view and CMAF HLS/DASH upload, but AI object detection, cloud clip history, and branded notification pipelines remain vendor-proprietary.
4. **Certification Cost for Commercial Hardware**: While `rs-matter` is MIT/Apache-2.0 and Sysgrok is running official Matter Test Harness suites toward commercial certification, official CSA certification fees and Vendor ID (VID) membership still apply for retail shipping (personal homelab devices can use test VIDs freely).

---

## 6. Concrete Relevance to `developing-today/code` (`id`, `fleet`, Homelab)

1. **ESP32 Homelab Integration (`rs-matter` + `esp-idf-matter` + Nix)**: For Drew's ESP32 homelab hardware (e.g., ESP32-C6 RISC-V with Wi-Fi 6 + 802.15.4 Thread), `rs-matter` + `rs-matter-embassy` / `esp-idf-matter` provides a **pure-Rust, Nix-flake-backed, local-first control plane** with zero cloud dependency—and `matter-peek` gives an instant Linux/Android diagnostic CLI for heap, crash logs, and Thread link health.
2. **Protocol Lessons for `id` & `fleet`**:
   - **Partitioned CRLs (Matter `1.6`)**: Directly applicable to `id-sync` key revocation—partitioning revocation lists by epoch/scope avoids forcing low-bandwidth mobile or edge peers to fetch monolithic revocation tables.
   - **Joint Fabric vs. Multi-Admin**: Mirrors `id`'s multi-device/multi-authority capability model—sharing a single cryptographic fabric with scoped ACLs beats duplicating entire per-controller state tables on constrained nodes.
   - **Groupcast + Auxiliary ACLs (`1.6.1`)**: Clean pattern for atomic multi-node LAN broadcast commands (e.g., coordinated homelab power/telemetry actions) without N-way unicast storms.
3. **Distinguishing Verified Facts vs. Vendor/Project Claims**:
   - _Verified facts_: CSA release dates (`1.4` through `1.6.1`), Dec 2026 CSA ledger certified model counts (`1,006` for `1.5`, `189` for `1.5.1`, `48` for `1.6`), Thread `1.4` Jan 1, 2026 certification cutoff, OpenThread SDK `3.1.2` Oct 14, 2026 capabilities, and `rs-matter` / `esp-idf-matter` `0.1.0` / `matter-peek` open-source releases.
   - _Project/vendor claims_: `rs-matter` ~60 KB `.bss` / 600–650 KB flash figures (from crate README) and SmartThings' "first global platform to fully support Matter cameras" claim.

---

## 7. Cross-Linked Catalog & Primary Sources

### Related Catalog Entries

- [Meshtastic 2.6–2.7.26 & 2.8-alpha — LoRa Next-Hop Routing, X25519 PKI CVEs & MeshCore vs. Reticulum](./meshtastic-26-to-2726-and-28-alpha-2025-2026-lora-next-hop-routing-x25519-pki-cves-and-meshcore-vs-reticulum-2026.md)
- [Eclipse Zenoh 1.5–1.7 — Rust Pub-Sub, Queryables, Zero-Copy SHM, QUIC & `zenoh-pico`](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
- [Iroh 1.5–1.7 — Post-Quantum X25519MLKEM768, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`async-nats` 0.45–0.53, `orbit-rs` & 2027 NATS Release Policy for Fleet & Super](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)
- [Hickory DNS 0.26.0–0.26.4 — DoQ, DoH3, RFC 9539, Android DNS & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & Iroh 1.0 (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

### Primary References

- Silicon Labs OpenThread SDK `2.4.8.0` GA Release Notes (Aug 19, 2026): https://www.silabs.com/documents/public/release-notes/open-thread-release-notes-2.4.8.0.pdf
- Silicon Labs OpenThread SDK `3.1.2` Release Notes (Oct 14, 2026): https://docs.silabs.com/sisdk-release-notes/latest/sisdk-ot-release-notes/sisdk-ot-sdk-release-notes
- CSA Matter `1.6` Announcement (Jun 17, 2026): https://csa-iot.org/newsroom/matter-1-6-enables-more-intuitive-setup-multi-ecosystem-experiences-and-context-driven-control/
- Matter `1.5` & `1.6` Certified Device Ledger (Dec 2026): https://mattercatalog.com/matter-versions/1-5 | https://mattercatalog.com/matter-versions/1-6
- Matter `1.5` & `1.6` Technical Breakdown & Controller Matrix (Dec 23, 2026): https://matterdevices.io/wiki/matter-1-5/ | https://matterdevices.io/wiki/matter-1-6/
- Matter Release Timeline (`1.0`–`1.6.1`): https://www.matteralpha.com/matter-timeline
- `rs-matter` Crate (Nov 29, 2026) & `esp-idf-matter` `0.1.0`: https://crates.io/crates/rs-matter | https://docs.rs/crate/esp-idf-matter/latest
- Sysgrok (`rs-matter` & `matter-peek` open-source announcement, Nov 2026): https://sysgrok.com/
- Thread Border Router Multi-Vendor & TREL Analysis (2026): https://matterhomelab.com/posts/best-thread-border-router-for-a-large-house/

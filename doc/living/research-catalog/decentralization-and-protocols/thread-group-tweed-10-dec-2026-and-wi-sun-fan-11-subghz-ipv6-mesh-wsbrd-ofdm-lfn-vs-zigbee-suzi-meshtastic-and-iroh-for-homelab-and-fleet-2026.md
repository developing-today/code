# Thread Group Tweed 1.0 (Dec 2026) & Wi-SUN FAN 1.1 (`wsbrd`, OFDM, LFN): Sub-GHz IPv6 Mesh Networking vs. Zigbee Suzi, Meshtastic, and Iroh/Zenoh for Homelab & `fleet`

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
- **Scope**: **Tweed by Thread Group** (introduced Dec 15, 2026 — `100 kbps` IEEE 802.15.4 O-QPSK Sub-GHz IPv6 mesh) and **Wi-SUN FAN `1.1`** (`2024`–`2026` — `IEEE 802.15.4g` FSK/OFDM up to `2.4 Mbps`, Low Function Nodes / RUL, Silicon Labs `wsbrd` Linux border router & Wi-SUN SDK `2.9.2`) compared against **Zigbee `4.0` Suzi**, **Meshtastic/LoRa**, and **Iroh / Zenoh-Pico** for `developing-today/code` (`id`, `fleet`) and homelab edge infrastructure.

## 1. Executive Summary

December 2026 marked a decisive inflection point for **open, native-IPv6 Sub-GHz mesh networking**. Until 2026, developers wanting Sub-GHz building penetration or kilometer-scale outdoor reach had to accept either non-IP proprietary/mesh stacks (Zigbee Suzi, LoRa/Meshtastic, Z-Wave) or utility-grade Wi-SUN deployments. That landscape now has two complementary IPv6/6LoWPAN Sub-GHz standards:

1. **Tweed by Thread Group (Introduced Dec 15, 2026 — Certification Targeted Late 2027)**: Thread Group unveiled **Tweed**, bringing Thread's application-agnostic **IPv6 / 6LoWPAN / UDP** mesh stack to Sub-GHz over a single common **`100 kbps` IEEE 802.15.4 O-QPSK (`1:8` spreading)** physical layer spanning both European ETSI (`868`/`915 MHz`, `+14 dBm`) and U.S. FCC (`915 MHz`, `+30 dBm`, `21` channels, `100%` duty cycle) domains ([Thread Group Press Release, Dec 15, 2026](https://www.threadgroup.org/newsroom/press-release/thread-group-introduces-tweed-to-bring-open-low-latency-ip-mesh-networking-to-sub-ghz); [Tweed Technical Overview](https://www.threadgroup.org/tweed-by-thread-group)). Backed from day one by **Nordic Semiconductor** and **Silicon Labs**, Tweed doubles the data rate of typical `50 kbps` FSK Sub-GHz radios while keeping comparable link budget—halving airtime and transmit energy—and runs independently of `2.4 GHz` Thread via dedicated Tweed Border Routers (no dual-band radio required).
2. **Wi-SUN FAN `1.1` (Production-Certified `2024`–`2026`, Open-Source Linux `wsbrd`)**: While Tweed certification will not open until late 2027, **Wi-SUN FAN `1.1`** (`300+` member Wi-SUN Alliance) is shipping in certified silicon today with backward compatibility to FAN `1.0`, **FSK + OFDM modulations from `50 kbps` up to `2.4 Mbps`** (with link-based mode negotiation), **Low Function Nodes (LFNs)** using sampled listening and **RPL Unaware Leaf (RUL)** mode for multi-year battery life, and `0.5`–`1 mile` urban / `6+ mile` outdoor single-hop reach ([Digi Nov 2025](https://www.digi.com/blog/post/digis-end-to-end-wi-sun-solution); [Exegin FAN 1.1 Certifications](https://exegin.com/about/news/)). Crucially for Linux homelab and `fleet` gateways, **Silicon Labs `wsbrd`** (`github.com/SiliconLabs/wisun-br-linux`) provides an open-source Linux border router with a **Rust `wsbrd_cli`** D-Bus client, Transparent IPv6 Proxy, and optional **CPCd Dynamic MultiProtocol (DMP)** sharing a single RCP across BLE, Zigbee, OpenThread, and Wi-SUN.

For `developing-today/code`, the strategic takeaway is clear: **IPv6-native Sub-GHz meshes (`Wi-SUN FAN 1.1` today, `Tweed` in late 2027+) let constrained edge sensors speak standard UDP/CoAP/OSCORE (`RFC 9528` / `lakers`) directly to `fleet` gateways without a Zigbee/Matter protocol-translation chokepoint**.

## 2. Tweed by Thread Group (Dec 2026 Specification Deep Dive)

### 2.1 RF & Regulatory Design

| Parameter | Tweed by Thread Group (Sub-GHz) | Thread (`2.4 GHz`) |
| --- | --- | --- |
| **PHY Modulation & Rate** | **`100 kbps`** IEEE 802.15.4 O-QPSK (`1:8` spreading) | `250 kbps` IEEE 802.15.4 O-QPSK |
| **ETSI (Europe)** | `+14 dBm` max TX; up to `10%` duty cycle (Border Routers), `2.8%` (nodes); `4` channels at `868 MHz` + `3` channels at `915 MHz` | Global `2.4 GHz` ISM |
| **FCC (United States)** | **`+30 dBm`** max TX; **`100%` duty cycle** for all devices; **`21` channels at `915 MHz`** | Global `2.4 GHz` ISM |
| **Network & Transport** | IPv6 / 6LoWPAN / Thread mesh / UDP (application-layer agnostic via Tweed Border Routers) | IPv6 / 6LoWPAN / Thread mesh / UDP |
| **Dual-Band Requirement** | **None** (operates independently of `2.4 GHz` Thread) | Single-band `2.4 GHz` |
| **Target Verticals & Status** | Commercial buildings, hospitals, lighting, industrial safety/security; **working draft (Dec 2026), certification targeted late 2027** ([Tweed Technical Page](https://www.threadgroup.org/tweed-by-thread-group)) | Smart homes, commercial interiors; shipping (`Thread 1.4`) |

### 2.2 Engineering Trade-Offs vs. `50 kbps` FSK & Zigbee Suzi

- **Airtime & Latency Advantage**: Using `1:8` O-QPSK spreading at `100 kbps`, Tweed achieves comparable link budget and wall penetration to conventional `50 kbps` FSK Sub-GHz radios while **cutting packet airtime roughly in half**, reducing contention and active TX current ([Thread Group Dec 15, 2026](https://www.threadgroup.org/newsroom/press-release/thread-group-introduces-tweed-to-bring-open-low-latency-ip-mesh-networking-to-sub-ghz)).
- **Ecosystem Silicon Momentum**: Both **Nordic Semiconductor** (following its November 2026 Sub-GHz expansion) and **Silicon Labs** explicitly endorsed Tweed in December 2026, advising developers to prototype on existing Sub-GHz hardware and carry Thread IPv6 software forward ([Nordic Semi Dec 15, 2026](https://www.nordicsemi.com/Nordic-news/2026/12/Nordic-supports-Tweed-an-open-standard-that-brings-Threads-IP-based-mesh-networking-to-Sub-GHz)).
- **Timeline Reality**: Because Tweed certification is targeted for **late 2027**, it is a **roadmap target**, not a 2026 drop-in deployment—unlike Zigbee Suzi (certification opened Sep 2, 2026) or Wi-SUN FAN `1.1` (shipping now).

## 3. Wi-SUN FAN 1.1 (`2024`–`2026`) & Open-Source Linux `wsbrd`

### 3.1 FAN 1.1 Architecture: OFDM High Performance + LFN Low Energy

- **Multi-Rate Modulation (`50 kbps` → `2.4 Mbps`)**: Wi-SUN FAN `1.1` extends FAN `1.0` (`IEEE 802.15.4g` FSK) with **OFDM** modulations supporting bit rates up to **`2.4 Mbps`** and dynamic **link-based mode negotiation** between FSK (long range) and OFDM (high throughput), certified across `902`–`928 MHz` (NA/BZ), `920`–`928 MHz` (JP), and `863`–`876 MHz` (EU/IN/SG) ([Exegin News](https://exegin.com/about/news/)).
- **Low Function Nodes (LFN) & RPL Unaware Leaf (RUL)**: FAN `1.1` Low Energy adds battery/energy-harvesting leaf nodes that synchronize **sampled listening** windows with parent beacons and run in **RUL mode** (offloading RPL mesh routing state to mains-powered routers), enabling multi-year battery life alongside mains-powered street/campus routers ([Silicon Labs LFN Blog](https://www.silabs.com/blog/advantages-of-adding-lfn-nodes-to-wi-sun-networks)).
- **Measured Reliability**: Published Wi-SUN Alliance technical papers report `>= 95%` continuous 12-hour transmission success for `200`-byte UDP packets at `100 kbps` (150 s intervals) and near-`1.0` success rates at `<= 0.1` packets/sec per node ([Wi-SUN Technical Papers](https://wi-sun.org/wi-sun-technical-papers/)).

### 3.2 Linux Border Router (`wsbrd`) & Operational Gotchas

Silicon Labs' open-source **`wsbrd`** (`github.com/SiliconLabs/wisun-br-linux`) paired with **Wi-SUN SDK `2.9.2`** (Feb 18, 2026, adding explicit PHY channel masks for regional compliance and reduced supplicant RAM/Flash) is the primary Linux gateway stack ([wsbrd GitHub](https://github.com/SiliconLabs/wisun-br-linux); [Wi-SUN SDK 2.9.2 Release Notes](https://docs.silabs.com/sisdk-release-notes/2025.6.3/sisdk-wisun-release-notes/)):

- **Host-RCP Split & Rust CLI**: `wsbrd` runs on Linux talking to an RCP over UART (`/dev/ttyACMx`) or encrypted SPI via **CPCd** (enabling **Dynamic MultiProtocol (DMP)** sharing across BLE, Zigbee, OpenThread, and Wi-SUN), and ships a **Rust `wsbrd_cli`** (`tools/wsbrd_cli/Cargo.toml`) talking to `wsbrd` over D-Bus.
- **IPv6 Host Integration**: Supports built-in DHCPv6 or external `ISC DHCP`/`dnsmasq` relay plus **Transparent IPv6 Proxy** so Wi-SUN nodes appear as native IPv6 hosts on the LAN. Operators must disable Linux SLAAC/auto link-local generation on `tun0` (`net.ipv6.conf.tun0.accept_ra=0`, `addr_gen_mode=1`) because Wi-SUN requires EUI64-matched link-local addresses.
- **Critical Failure Mode — Border Router Restart Drops LFN Timing**: Because `wsbrd` does **not** persist frequency-hopping timing state across process restarts, restarting `wsbrd` causes battery LFN nodes to assume their parent vanished and trigger a **full rejoin storm** (and RCP queue backpressure logs `congestion detected: frame spent 5 sec in RCP`).

## 4. Sub-GHz Mesh Protocol Comparison Matrix (Late 2026)

| Dimension | Tweed `1.0` (Thread Group) | Wi-SUN FAN `1.1` | Zigbee `4.0` Suzi | Meshtastic (`2.6`–`2.8` LoRa) |
| --- | --- | --- | --- | --- |
| **Native IPv6 / 6LoWPAN** | **Yes** (Thread IPv6 mesh) | **Yes** (6LoWPAN + RPL + DHCPv6) | **No** (Zigbee clusters; Matter requires bridge) | **No** (Protobuf over LoRa) |
| **PHY & Max Data Rate** | `802.15.4` O-QPSK (`100 kbps`) | `802.15.4g` FSK / **OFDM (`50 kbps`–`2.4 Mbps`)** | `802.15.4` Sub-GHz (`100` EU / `500 kbit/s` NA) | LoRa CSS (`~0.3`–`22 kbps`) |
| **Single-Hop Range** | Building/campus Sub-GHz (comparable to `50 kbps` FSK) | `0.5`–`1 mi` urban, **`6+ mi` outdoor** | `1 km+` CSA claim | `2`–`20+ km` LoS |
| **Certification Status (Dec 2026)** | Working draft (**late 2027** target) | **Certified & shipping** (HP + LFN) | **Certified** (opened Sep 2, 2026) | Community open-source |
| **End-to-End Object Security Fit** | Native **CoAP + OSCORE + EDHOC (`lakers`)** over UDP/IPv6 | Native **CoAP + OSCORE + EDHOC** + `802.1X`/`EAP-TLS` | Coordinator / Matter bridge trust boundary | X25519 PKI DMs / channel PSK |

## 5. Concrete Relevance to Homelab & `developing-today/code` (`id`, `fleet`)

1. **Standardize on IPv6 + CoAP/OSCORE (`lakers`) Above the Sub-GHz Radio**: Because both **Wi-SUN FAN `1.1`** (today) and **Tweed** (late 2027+) deliver native IPv6/UDP to constrained Sub-GHz nodes, building `fleet` edge telemetry around **CoAP + OSCORE + EDHOC** lets hardware migrate between `2.4 GHz` Thread, Wi-SUN FAN `1.1`, and future Tweed silicon without rewriting application or security layers.
2. **Use `wsbrd` + Transparent IPv6 Proxy for Long-Range Homelab/Campus Prototyping**: On a Linux homelab gateway (e.g., Raspberry Pi or Threadripper host with a Silicon Labs USB RCP), `wsbrd` + `wsbrd_cli` (Rust) exposes Wi-SUN nodes directly as IPv6 addresses that a local **Iroh** or **Zenoh** bridge can forward into `fleet`—while pinning `wsbrd` behind a resilient systemd unit (with `accept_ra=0`) to avoid unnecessary LFN rejoin storms.
3. **Avoid Single-Protocol RF Lock-In Before Late 2027**: For custom PCB designs or campus sensor rollouts in 2027, favor Silicon Labs / Nordic Sub-GHz silicon that supports **Wi-SUN FAN `1.1` / `CPCd` DMP today** with a clean software upgrade path to **Tweed `1.0`** once certification opens.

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
| Thread Group Press Release (Dec 15, 2026) | Introduction of Tweed (`100 kbps` O-QPSK Sub-GHz IPv6 mesh, ETSI/FCC, Tweed Border Routers) | https://www.threadgroup.org/newsroom/press-release/thread-group-introduces-tweed-to-bring-open-low-latency-ip-mesh-networking-to-sub-ghz |
| Thread Group Technical Overview (Dec 25, 2026) | Tweed PHY (`1:8` spreading), ETSI `+14 dBm` / FCC `+30 dBm` channels & duty cycles, late-2027 cert target | https://www.threadgroup.org/tweed-by-thread-group |
| Nordic Semiconductor (Dec 15, 2026) | Nordic Sub-GHz expansion & support for Tweed open standard | https://www.nordicsemi.com/Nordic-news/2026/12/Nordic-supports-Tweed-an-open-standard-that-brings-Threads-IP-based-mesh-networking-to-Sub-GHz |
| Exegin Technologies News (2024–2025) | Wi-SUN FAN `1.1` PHY, High Performance (`2.4 Mbps` OFDM/FSK), and Low Energy (LFN) certifications | https://exegin.com/about/news/ |
| Silicon Labs LFN Technical Blog | Wi-SUN FAN `1.1` Low Function Nodes, sampled listening, RPL Unaware Leaf (RUL) | https://www.silabs.com/blog/advantages-of-adding-lfn-nodes-to-wi-sun-networks |
| Digi International (Nov 19, 2025) | Wi-SUN `802.15.4g` Sub-GHz mesh architecture, `0.5`–`6+ mile` range, `50 kbps`–`2.4 Mbps` | https://www.digi.com/blog/post/digis-end-to-end-wi-sun-solution |
| Wi-SUN Alliance Technical Papers (2025–2026) | FAN `1.0`/`1.1` OFDM & multi-hop transmission reliability benchmarks | https://wi-sun.org/wi-sun-technical-papers/ |
| Silicon Labs `wisun-br-linux` (`wsbrd`, GitHub) | Open-source Linux border router, Rust `wsbrd_cli`, Transparent IPv6 Proxy, CPCd DMP, LFN restart caveat | https://github.com/SiliconLabs/wisun-br-linux |
| Silicon Labs Wi-SUN SDK `2.9.2` (Feb 18, 2026) | Explicit PHY channel mask, supplicant RAM/Flash reduction, RCP MAC traces | https://docs.silabs.com/sisdk-release-notes/2025.6.3/sisdk-wisun-release-notes/ |

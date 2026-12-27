# MQTT 5.0, MQTT over QUIC, EMQX 6.0–6.3 LTS & Rust `rumqtt` / `rmqtt` (2025–2026): NATS Gateway, Durable Message Queues & Trade-Offs vs. NATS JetStream and Eclipse Zenoh for `fleet` and Homelab

- **Category:** Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `fleet` (edge/device telemetry ingestion & NATS bridging), homelab (ESP32 microcontrollers & off-the-shelf IoT hardware), `id` (mobile/constrained-network transport comparison)

## 1. Executive Summary

Between mid-2025 and December 2026, the MQTT ecosystem pushed aggressively beyond simple brokered TCP pub/sub toward **durable message queues**, **native NATS/database bridging**, and **QUIC transport**—while exposing clear boundaries between commercial Erlang/OTP brokers, immature Rust brokers, and natively decentralized transports like **NATS JetStream** and **Eclipse Zenoh**:

1. **EMQX 5.10 -> 6.0 -> 6.3 LTS (2025–2026):** EMQX Enterprise 5.10.0 (June 2025, EOL Dec 8, 2026) introduced a native **NATS Gateway** and S3 Tables integration; **EMQX 6.0.0 (Sep 30, 2025; patches through 6.0.5 on Dec 4, 2026)** unified **MQTT + durable Message Queues** with RocksDB memory reductions, ASN.1 default serialization, and AlloyDB/CockroachDB/Gemini integrations; and **EMQX 6.3 LTS (Sep 3, 2026)** became the latest 36-month LTS (EOL Sep 2, 2029) while 4.4 LTS hit EOL on Dec 21, 2026 ([EMQX EOL Policy](https://docs.emqx.com/en/emqx/latest/release-notes/eol-ee.html), [EMQX 6.0.0 Release Notes](https://www.emqx.com/en/blog/emqx-enterprise-6-0-0-release-notes)).
2. **MQTT over QUIC (RFC 9000) Remains Non-Standard & Experimental Outside EMQX:** Replacing TCP+TLS with IETF QUIC brings 0-RTT/1-RTT handshakes, stream-level HOL-blocking avoidance, and NAT-rebinding resilience on flaky cellular/Wi-Fi links (with EMQX/NanoSDK offering QUIC-to-TCP/TLS fallback). However, as of late 2026, **MQTT over QUIC has no finalized OASIS MQTT standard** and cloud providers such as Tencent Cloud still flag it as experimental without full connection migration ([EMQX MQTT over QUIC](https://www.emqx.com/en/blog/mqtt-over-quic), [Tencent Cloud MQTT over QUIC](https://www.tencentcloud.com/document/product/1294/76756)).
3. **Rust MQTT Ecosystem Gaps (`rumqtt` vs. `rmqtt`):** While `rumqttc` (`0.25.1`, Nov 2025) is a widely adopted Rust MQTT client (requiring manual `EventLoop` polling), its companion broker **`rumqttd` lacks full MQTT 5.0 support**, `$`-prefix shared subscriptions, and rich ACLs; **`rmqtt`** is the most complete open-source Rust MQTT 3.1/3.1.1/5.0 broker with pluggable auth/storage, yet lags far behind EMQX and NATS in battle-tested clustering ([MQTT Statistics 2026](https://mqttviewer.app/learn/mqtt-statistics/), [RMQTT Evaluation](https://github.com/rmqtt/rmqtt/discussions/347)).
4. **Architecture Verdict for `fleet` & Homelab:** Do not run an MQTT broker as a primary core backbone when **NATS 2.15 (JetStream + PQ ML-DSA/X-Wing)** and **Eclipse Zenoh 1.7 (`zenoh-pico` for ESP32 + native QUIC + zero-copy SHM)** already cover server-to-server and embedded microcontroller messaging cleanly. Use MQTT 5.0 strictly as an **edge compatibility adapter** for off-the-shelf IoT firmware that speaks only MQTT.

## 2. Protocol & Broker Evolution (2025–2026)

### 2.1 EMQX 5.8 LTS -> 6.0 -> 6.3 LTS Lifecycle & Architecture

EMQX (Erlang/OTP distributed broker) follows a structured 18-month Feature Release / 36-month LTS schedule ([EMQX Version Lifecycle](https://docs.emqx.com/en/emqx/latest/release-notes/eol-ee.html), [EMQX All Changes](https://docs.emqx.com/en/emqx/latest/release-notes/all-changes-ee.html)):

- **Active LTS lines (Dec 2026):** **6.3 LTS** (released Sep 3, 2026; EOL Sep 2, 2029) and **5.8 LTS** (released Aug 28, 2024; EOL Aug 27, 2027). **4.4 LTS** reached EOL on Dec 21, 2026, and **5.10** reached EOL on Dec 8, 2026 (`5.10.6` reduced idle MQTT connection memory).
- **EMQX 6.0 Message Queues & Storage (Sep 2025):** Unified pub/sub with durable **Message Queues**, tuned RocksDB memory ceilings, switched default message storage serialization to **ASN.1**, and added data sinks for **CockroachDB, AlloyDB, BigQuery, S3 Tables**, and LLM-based flow processing (Gemini, OpenAI, Claude).
- **NATS Gateway (introduced in 5.10.0):** Allows MQTT devices to bridge directly into NATS subjects without writing custom glue daemons—useful when a homelab or `fleet` edge needs to ingest legacy MQTT sensors into a NATS JetStream core.

### 2.2 MQTT over QUIC: Benefits vs. Interop Reality

MQTT 5.0 requires an ordered, lossless bidirectional byte stream—which IETF QUIC (RFC 9000) provides per stream ([EMQX MQTT over QUIC](https://www.emqx.com/en/blog/mqtt-over-quic)):

- **Advantages over TCP+TLS:** Faster 1-RTT/0-RTT reconnects (materially lower p95 connect latency once RTT reaches ~30ms), independent per-stream congestion/retransmission (avoiding TCP head-of-line blocking across multiplexed topics), and native connection IDs designed for NAT rebinding and Wi-Fi-to-cellular handoffs.
- **2026 Reality Check:**
  - **No OASIS standard:** Stream-to-packet mapping, ALPN identifiers, and 0-RTT replay policy are vendor-defined (primarily EMQX + NanoSDK), creating client-broker lock-in.
  - **Incomplete cloud support:** Managed brokers (e.g., Tencent Cloud as of Apr 2026) still warn against production use and lack full connection migration ([Tencent Cloud](https://www.tencentcloud.com/document/product/1294/76756)).
  - **UDP middlebox blocking:** Enterprise/carrier firewalls frequently drop UDP/443 or arbitrary UDP ports, forcing every production client to implement automatic **QUIC -> TCP/TLS fallback**.

### 2.3 Rust MQTT Landscape (`rumqtt`, `rmqtt` & Alternatives)

- **`rumqttc` (`0.25.1`, Nov 2025):** Mature, lightweight Rust MQTT client (sync + async Tokio), but requires explicit `EventLoop` polling by the caller and offers minimal built-in auth beyond basic credentials ([MQTT Statistics 2026](https://mqttviewer.app/learn/mqtt-statistics/)).
- **`rumqttd`:** Lacks full **MQTT 5.0** compliance and `$`-topic shared subscriptions, ruling it out for modern MQTT 5.0 deployments ([RMQTT Discussion #347](https://github.com/rmqtt/rmqtt/discussions/347)).
- **`rmqtt`:** Open-source Rust broker targeting full MQTT 3.1/3.1.1/5.0 with pluggable auth, storage, and bridges—strongest pure-Rust candidate for lightweight self-hosted MQTT, though far younger than EMQX and lacking EMQX's QUIC/NATS/cluster ecosystem.

## 3. Protocol Comparison: MQTT 5.0 (EMQX / `rmqtt`) vs. NATS JetStream 2.15 vs. Eclipse Zenoh 1.7

| Dimension                 | MQTT 5.0 + EMQX 6.3 LTS / `rmqtt`                                       | NATS Server 2.15 (JetStream)                                | Eclipse Zenoh 1.7 (`zenoh-pico`)                     |
| :------------------------ | :---------------------------------------------------------------------- | :---------------------------------------------------------- | :--------------------------------------------------- |
| **Topology**              | Centralized / clustered broker                                          | Clustered mesh + **Leaf Nodes** + Superclusters             | **Peer-to-peer**, brokered, or routed mesh           |
| **Transport & QUIC**      | TCP/TLS standard; **QUIC experimental/vendor-specific**                 | TCP/TLS + WebSockets; **PQ ML-DSA / X-Wing** auth           | **Native QUIC**, TCP, UDP, serial, **zero-copy SHM** |
| **Embedded / ESP32**      | Universal off-the-shelf IoT firmware support                            | Thin TCP clients; heavier for tiny MCUs                     | **`zenoh-pico`** (C, designed for ESP32 / RTOS)      |
| **Durability & Queues**   | QoS 0/1/2 + EMQX 6.0 durable Message Queues                             | **JetStream** Raft streams, KV, Object Store, CRDT counters | Queryables + pluggable storage backends              |
| **Licensing & Footprint** | EMQX Enterprise commercial features (OSS Apache-2.0 subset); Erlang/OTP | **Apache-2.0** single Go binary                             | **EPL-2.0 / Apache-2.0** Rust core + C pico          |
| **Best Fit**              | Bridging off-the-shelf IoT/MQTT sensors                                 | `fleet` & `super` control-plane & event backbone            | Robotics, homelab ESP32/SHM & peer-to-peer edge      |

## 4. Failure Modes & Operational Traps

1. **Vendor lock-in on MQTT over QUIC:** Adopting EMQX's QUIC transport ties embedded firmware to NanoSDK and breaks interoperability with standard Mosquitto, HiveMQ, or Rust MQTT brokers until OASIS finalizes a transport binding.
2. **QoS 2 illusion of end-to-end exactly-once:** MQTT QoS 2 guarantees 4-step handshake delivery only between client and broker—not across downstream consumers or database sinks—while quadrupling packet overhead on constrained links.
3. **Rust `rumqttd` MQTT 5.0 gap:** Assuming `rumqttd` matches `rumqttc`'s MQTT 5.0 client support leads to missing properties, broken shared subscriptions, and absent ACL enforcement in production.
4. **Enterprise feature gating in EMQX:** Key capabilities highlighted in EMQX 5.10/6.0–6.3 LTS (NATS Gateway, CockroachDB/AlloyDB sinks, advanced message queues) live in **EMQX Enterprise** rather than the open-source edition.

## 5. Concrete Relevance to `fleet`, Homelab & `id`

- **Homelab (ESP32 ATX Power Controllers & Hardware):** Prefer **`zenoh-pico`** (native QUIC/UDP, tiny C footprint) or direct **NATS** over running a full MQTT broker for custom ESP32 firmware. Only deploy a lightweight MQTT-to-NATS bridge (or `rmqtt` / Mosquitto) if integrating commercial off-the-shelf smart-home/UPS hardware that cannot be reflashed.
- **`fleet`:** Keep **NATS 2.15 JetStream** as the canonical messaging backbone (single Apache-2.0 binary, leaf nodes, PQ auth); treat MQTT strictly as an optional edge ingress protocol.
- **`id`:** For mobile/unreliable-network peer transport, **Iroh (QUIC + Multipath RFC 10069)** and **Reticulum** solve connection migration and end-to-end encryption natively without MQTT's centralized broker bottleneck.

## 6. Related Catalog Entries

- [NATS Server 2.15.4: Post-Quantum ML-DSA-44, X-Wing Auth Callout, JetStream Durability & Jan 2027 Release Policy](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
- [Eclipse Zenoh 1.5 to 1.7 (2025–2026): Rust Pub/Sub, Queryables, Zero-Copy SHM, Mixed Reliability, QUIC & zenoh-pico](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
- [Reticulum RNS 1.5–1.6.2 & LXMF 1.3.2 (Dec 2026): SQLite Storage, Universal Network Stamps & Wire Spec Interop](./reticulum-rns-15-to-162-and-lxmf-132-dec-2026-sqlite-storage-universal-network-stamps-memory-rework-and-wire-spec-interop-2026.md)
- [RFC 10069 Multiple Paths for QUIC (2026): Path IDs, Per-Path PN Spaces & Mobile Handoff for `id` and Iroh](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [Iroh 1.5 to 1.7: Post-Quantum X25519MLKEM768, Relay v3 & noq Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [rustls 0.23 to 0.24 & ECH (RFC 9849) (2025–2026): PQ X25519MLKEM768, ML-DSA, Split-Mode & CRL CVEs](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)

## 7. Primary Sources

- [EMQX Version Lifecycle & EOL Dates (6.3 LTS, 5.8 LTS, 4.4/5.10 EOL)](https://docs.emqx.com/en/emqx/latest/release-notes/eol-ee.html)
- [What's New in EMQX 6.0.0: Unifying MQTT and Message Queuing (Sep 30, 2025)](https://www.emqx.com/en/blog/emqx-enterprise-6-0-0-release-notes)
- [EMQX Enterprise Release Notes Index (through 6.0.5, Dec 2026)](https://docs.emqx.com/en/emqx/latest/release-notes/all-changes-ee.html)
- [EMQX: MQTT over QUIC Architecture & Benchmarks](https://www.emqx.com/en/blog/mqtt-over-quic)
- [Tencent Cloud: MQTT over QUIC (RFC 9000 Experimental Status, Apr 2026)](https://www.tencentcloud.com/document/product/1294/76756)
- [RMQTT Discussion #347: Evaluating Rust MQTT Brokers (`rmqtt` vs. `rumqttd` & FlashMQ)](https://github.com/rmqtt/rmqtt/discussions/347)
- [MQTT Statistics 2026 (`rumqttc 0.25.1` Release Tracking)](https://mqttviewer.app/learn/mqtt-statistics/)

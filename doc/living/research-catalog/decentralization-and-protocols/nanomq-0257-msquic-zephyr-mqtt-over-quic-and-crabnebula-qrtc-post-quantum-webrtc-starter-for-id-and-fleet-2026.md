# NanoMQ `0.25.7` (`MsQuic` + Zephyr MQTT-over-QUIC) and CrabNebula `qrtc` (Starter) for `id` and `fleet` (2026)

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`#20785`)
- **Batch:** `research-library-lane2-b231-v1`
- **Snapshot date:** 2027-01-01
- **Scope:** Edge MQTT-over-QUIC bridging with [NanoMQ `0.25.7`](https://github.com/nanomq/nanomq/releases) (and the EMQX `5.9+` BSL 1.1 license split), plus a **starter tracking entry** for CrabNebula's pure-Rust post-quantum WebRTC engine `qrtc`.

## 1. NanoMQ `0.25.7`: Pure-C Edge MQTT-over-QUIC (`MsQuic`) & Zephyr Support

[`nanomq/nanomq`](https://github.com/nanomq/nanomq) (`0.25.7`, latest release Oct 21, 2026; 62 contributors) is an ultra-lightweight MQTT `3.1.1` / `5.0` broker written in pure C on top of **NNG** asynchronous I/O with a multi-threaded Actor Model and native POSIX portability (x86_64, ARM, MIPS, RISC-V).

### What Changed / Verified Capabilities

- **Prebuilt `MsQuic` packages:** Release artifacts include `nanomq-0.25.7-linux-amd64-msquic.deb` (with SHA-256 checksums), pairing NanoMQ with Microsoft's `MsQuic` stack for **MQTT-over-QUIC** (`mqtt-quic://`, default EMQX port `14567`).
- **Automatic TCP/TLS fallback:** When bridging edge sensors/gateways to upstream cloud brokers via `NanoSDK` / NanoMQ (`nanomq.conf`), NanoMQ falls back automatically from QUIC to standard MQTT over TCP/TLS if UDP/QUIC is blocked on a hostile network — see EMQ's [MQTT-over-QUIC guide](https://www.emqx.com/en/blog/getting-started-with-mqtt-over-quic-from-scratch).
- **Zephyr RTOS support:** The `0.25.7` release notes announce initial **Zephyr** support, extending NanoMQ beyond Linux/POSIX gateways toward constrained microcontroller deployments.
- **Brokerless bridging:** Supports bridging alongside DDS, ZeroMQ, and nanomsg/SP without mandatory clustering overhead.

### Open-Source MQTT Broker Comparison (2026)

| Broker                                                | Language / Model                           | Licensing Boundary (2026)                                                               | MQTT-over-QUIC                            | Key Fit / Trade-Off                                                                                                               |
| ----------------------------------------------------- | ------------------------------------------ | --------------------------------------------------------------------------------------- | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| [NanoMQ (`0.25.7`)](https://github.com/nanomq/nanomq) | Pure C (NNG async I/O, multi-thread Actor) | Open source                                                                             | **Yes** (`MsQuic`, auto TCP/TLS fallback) | Lightweight edge bridge; **no clustering**, smaller docs/integration ecosystem                                                    |
| Mosquitto                                             | C/C++ (single-threaded)                    | Open source                                                                             | No                                        | Tiny ~200K boot footprint; limited single-node scale (`<100k`), no clustering                                                     |
| EMQX (`5.9+` / `6.3` LTS)                             | Erlang/OTP (core/replicant cluster)        | **BSL 1.1** from Apr 2025 (`5.9.0+`; 4-yr Apache 2.0 conversion; clustering commercial) | **Yes** (port `14567`)                    | `$q/` durable queues (`6.0`), `$s/` replayable streams (`6.1`), hardened profile (`6.3`); **source-available** license constraint |

_Sources: [EMQX 2026 broker comparison](https://www.emqx.com/en/blog/a-comprehensive-comparison-of-open-source-mqtt-brokers-in-2023), [Gappsy EMQX 2026 review](https://www.gappsy.com/tools/emqx/), [FAUN Aedes vs. EMQX](https://faun.dev/toolbox/aedes-vs-emq-technologies/)._

### Relevance to `fleet` & Homelab

- For edge/IoT telemetry bridging across flaky Wi-Fi/cellular links (without taking on EMQX `5.9+`'s BSL 1.1 restrictions or Erlang cluster ops), **NanoMQ `0.25.7` + `MsQuic`** gives a compact POSIX/Zephyr gateway with clean `mqtt-quic://` → TCP/TLS fallback.
- Note that **NATS JetStream** and **Zenoh** remain our primary backplane candidates; NanoMQ fits specifically where legacy MQTT `3.1.1`/`5.0` endpoints must bridge over QUIC.

## 2. Starter Entry: CrabNebula `qrtc` (Pure-Rust WebRTC + Hybrid Post-Quantum Key Agreement)

- **Verified facts (as of Dec 29, 2026):**
  - Listed on the [CrabNebula GitHub org](https://github.com/crabnebula-dev) as `crabnebula-dev/qrtc` — a **Rust WebRTC engine with hybrid post-quantum key agreement**, actively updated in late December 2026.
  - A downstream fork ([`nanoya-biz/qrtc`](https://git.rkd.nanoya.biz/nanoya-biz/qrtc)) mirrors sections covering post-quantum key agreement, vendored crates, and licensing compliance, and notes carrying a `rusty-opus 1` bump pending upstream PR `crabnebula-dev/qrtc#16`.
- **Gaps to close in a follow-up deep dive:** Direct inspection of the `crabnebula-dev/qrtc` repository README/Cargo workspace was unavailable during this run; verify exact license, exact hybrid PQ cipher suite (e.g., X25519 + ML-KEM), `no_std`/Wasm/Android support, and head-to-head comparison against `webrtc-rs 0.21` / `rtc-core` and `str0m` + `dimpl` DTLS.

## Related Lane 2 Research

- [Rust sans-I/O WebRTC Late 2026: `webrtc-rs 0.21` / `rtc-core` vs. `str0m` and `dimpl` DTLS](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)
- [RabbitMQ 4.0–4.4.2 and Native AMQP 1.0 vs. NATS JetStream, MQTT, and Zenoh](./rabbitmq-40-to-442-and-native-amqp-10-2024-2026-khepri-mnesia-removal-quorum-queues-9month-eol-cve-2026-67421-and-vs-nats-jetstream-mqtt-zenoh-for-fleet-and-homelab-2026.md)
- [OpenThread / Thread 1.4 and Matter 1.4–1.6.1 (2025–2026)](./openthread-thread-14-and-matter-14-to-161-2025-2026-trel-credential-sharing-webrtc-cameras-tcp-joint-fabric-and-rs-matter-for-homelab-and-id-2026.md)
- [RFC 10069: Multiple Paths for QUIC (2026)](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [Verkle Trees (EIP-6800) vs. Partitioned Binary Trees (Dec 2026) and Post-Quantum Proofs](./verkle-trees-eip-6800-vs-partitioned-binary-trees-eip-8297-eip-8347-dec-2026-blake3-post-quantum-stateless-proofs-and-live-state-migration-for-id-and-fleet-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Complete a full source-level deep dive of `crabnebula-dev/qrtc` (hybrid PQ cipher suite, license, `rusty-opus 1` status, Wasm/Android buildability) compared with `str0m` and `webrtc-rs 0.21`.
- Evaluate NanoMQ `0.25.7` (`MsQuic` build) for homelab MQTT-to-QUIC bridging where constrained ESP32/Zephyr nodes require automatic TCP/TLS fallback.

## Sources

- GitHub — [`nanomq/nanomq`](https://github.com/nanomq/nanomq) and [Releases (`0.25.7`)](https://github.com/nanomq/nanomq/releases)
- GitHub — [`emqx/NanoSDK`](https://github.com/emqx/NanoSDK)
- EMQX Blog — [Get Started with MQTT over QUIC](https://www.emqx.com/en/blog/getting-started-with-mqtt-over-quic-from-scratch) and [Open Source MQTT Brokers 2026](https://www.emqx.com/en/blog/a-comprehensive-comparison-of-open-source-mqtt-brokers-in-2023)
- Gappsy — [EMQX Review 2026](https://www.gappsy.com/tools/emqx/)
- FAUN — [Aedes vs. EMQ Technologies (2026)](https://faun.dev/toolbox/aedes-vs-emq-technologies/)
- GitHub — [CrabNebula Ltd. org page](https://github.com/crabnebula-dev) (`crabnebula-dev/qrtc`)
- Mirror fork — [`nanoya-biz/qrtc`](https://git.rkd.nanoya.biz/nanoya-biz/qrtc) (`crabnebula-dev/qrtc#16`)

# Reticulum (`RNS 1.0.0`) & `LXMF` Rust Ecosystem (2025–2026): Cryptographic Zero-Config Mesh, 500-Byte MTU, and Four Independent Rust Engines

- **Status**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [reticulum-lxmf-rs-delay-tolerant-mesh-transport-for-id-and-homelab.md](./reticulum-lxmf-rs-delay-tolerant-mesh-transport-for-id-and-homelab.md)
  - [eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
  - [../protocols-standards/dtn-bundle-protocol-rfc9171-sneakernet.md](../protocols-standards/dtn-bundle-protocol-rfc9171-sneakernet.md)

## 1. Protocol Architecture & Wire Primitives

**Reticulum Network Stack (`RNS`)** is a cryptography-based networking stack designed to run unmodified over anything from 500 bps LoRa/packet radio and serial links to Wi-Fi, Ethernet, TCP/UDP, and I2P—with zero IP addresses, zero DNS, and zero central coordination ([Reticulum Manual](https://reticulum.network/manual/Reticulum%20Manual.pdf); [Ratspeak Protocol Architecture](https://docs.ratspeak.org/docs/concepts/protocol-architecture)).

- **Destination-Based Cryptographic Addressing**: Every Reticulum `Identity` is a 64-byte keypair (`32`-byte `X25519` key agreement + `32`-byte `Ed25519` signing key) ([Reticulum Wire Spec](https://salemdata.net/public/reticulum/SPEC.html); [Reticulum Glossary](https://www.reticulumnet.nl/en/glossary/)). Addresses are 16-byte (`128`-bit) truncated hashes derived from both application aspect and identity:
  - `name_hash = SHA-256("lxmf.delivery")[:10]`
  - `identity_hash = SHA-256(identity_public_keys)[:16]`
  - `destination_hash = SHA-256(name_hash + identity_hash)[:16]`
- **Compact 500-Byte MTU Wire Format**: Packets follow `[HEADER: 2B] [ADDRESSES: 16B or 32B] [CONTEXT: 1B] [DATA]` with a default network **MTU of `500` bytes** and a plain-packet **MDU of `464` bytes**, enabling single-packet delivery across constrained RF/LoRa links ([Ratspeak Protocol Architecture](https://docs.ratspeak.org/docs/concepts/protocol-architecture)).
- **Announces, Proofs & Transport Primitives**: Destinations advertise reachability via signed **Announces** (carrying X25519/Ed25519 public keys, optional ratchet key, and Ed25519 signature) that transport nodes cache and re-broadcast under airtime/duplicate budgets. Destinations prove receipt via signed packet hashes (`Ed25519`), and higher-level reliability layers provide **Links** (forward-secret encrypted sessions), **Channels** (ordered messaging), and **Resources** (chunked reliable transfer) ([Ratspeak Protocol Architecture](https://docs.ratspeak.org/docs/concepts/protocol-architecture)).
- **LXMF (Lightweight Extensible Message Format)**: Built atop RNS, `LXMF` provides delay-tolerant, store-and-forward messaging via **Propagation Nodes** plus **Proof-of-Work stamps** for spam resistance (the propagation node strips its 32-byte internal propagation stamp on fetch) ([Reticulum Wire Spec](https://salemdata.net/public/reticulum/SPEC.html); [Reticulum Changelog](https://github.com/markqvist/Reticulum/blob/master/Changelog.md)).

## 2. 2025–2026 Governance Inflection & The Four Rust Implementations

A defining 2025–2026 shift turned Reticulum from a single-implementation Python stack into a multi-engine Rust ecosystem:

- **Dec 2025 – Jan 2026 Inflection (Verified)**: `RNS 1.0.0` shipped in December 2025, followed by creator Mark Qvist's license change and January 2026 "Carrier Switch" (withdrawal from public engagement). As documented at the **FOSDEM 2026 Reticulum Community Meetup**, the license restriction blocks upstream Python `RNS` from Debian, F-Droid, Alpine `main`, and standard open-source grants—while the **protocol specification itself remains public domain** ([FOSDEM 2026 Reticulum Slides](https://archive.fosdem.org/2026/events/attachments/9NCWUR-reticulum_community_meetup_implementations_migration_and_future/slides/267005/reticulum_dimz1j8.pdf)).
- **Four Independent Rust Implementations (Sep 2026 Survey)**: By late 2026, four distinct Rust engines emerged ([One Protocol, Many Engines — Leo Gaggl, Sep 2026](https://gaggl.com/blogs/2026-09-01-one-protocol-many-engines/); [FreeTAKTeam/LXMF-rs](https://github.com/FreeTAKTeam/LXMF-rs)):

| Implementation                        | License             | Architecture & `no_std`                                  | LXMF & PoW Stamps                           | Primary Target / Notes                                                                         |
| :------------------------------------ | :------------------ | :------------------------------------------------------- | :------------------------------------------ | :--------------------------------------------------------------------------------------------- |
| **`FreeTAKTeam/LXMF-rs`** (`v0.16.1`) | `EPL-2.0`           | Modular workspace (`std` + `rns-embedded-core` `no_std`) | Full (`lxmf`, `lxmf-sdk`) + PoW             | 22 crates, 1,655/1,655 RNS & 202/202 LXMF Python callable parity; TAK/CoT & Android/HIL tested |
| **`Leviculum`**                       | `AGPL-3.0-or-later` | Modular (`no_std + alloc`)                               | Full (`leviculum-lxmf`) + multithreaded PoW | Protocol-first universal engine; automated CI interop vs Dockerized Python; `leviculum-ffi`    |
| **`rsReticulum` (`Ratspeak`)**        | `AGPL-3.0`          | Project crates (`rsLXMF`, `rsLXST`, `nomadnet-rs`)       | Full + PoW                                  | Consumer MCUs (M5Stack Cardputer, LilyGo T-Deck, `ratkey`); found upstream BZ2 bomb bug        |
| **`Beechat Reticulum-rs`**            | `MIT`               | Modular (`std`-centric)                                  | Minimal / external; no PoW                  | Commercial/embedded radio; permissive MIT; Android C bindings                                  |

## 3. Measured Benchmarks & Footprint

- **`LXMF-rs` vs. Python Reference (Verified from Repo Benchmarks)**: On matched workloads in `FreeTAKTeam/LXMF-rs` (Rust `>= 1.88`), native Rust achieves **`2.14x`–`2.71x` lower p50 latency** ([FreeTAKTeam/LXMF-rs](https://github.com/FreeTAKTeam/LXMF-rs)):
  - LXMF message decode + verify: **`33.00 µs`** (Rust) vs **`89.44 µs`** (Python) — **`2.71x`**
  - LXMF message encode + sign: **`13.83 µs`** (Rust) vs **`37.22 µs`** (Python) — **`2.69x`**
  - LXMF large message decode + verify: **`36.59 µs`** (Rust) vs **`94.59 µs`** (Python) — **`2.59x`**
  - LXMF large message encode + sign: **`21.18 µs`** (Rust) vs **`45.26 µs`** (Python) — **`2.14x`**
- **Memory & Mobile Footprint**: Native Rust Reticulum engines run in roughly **`2–6 MB` RAM** versus **`35–60 MB`** for an embedded CPython runtime, and cross-compile directly via `cargo-ndk` / `cargo-zigbuild` to Android `.so` and iOS `.dylib` without an intermediate Python daemon ([One Protocol, Many Engines](https://gaggl.com/blogs/2026-09-01-one-protocol-many-engines/)).

## 4. Design Trade-Offs & Failure Modes

- **Strengths**: Survives complete Internet/DNS/BGP loss; works across LoRa/BLE/serial/LAN/WAN with identical addressing; native Rust eliminates Python packaging & license blockers.
- **Failure Modes & Constraints**:
  1. **License Fragmentation**: `Leviculum` and `rsReticulum` are `AGPL-3.0`, `LXMF-rs` is `EPL-2.0`, and only `Beechat Reticulum-rs` is `MIT` (lacking full LXMF/PoW)—requiring careful license compatibility checks for permissively licensed repos.
  2. **Peer Interop & Soak Gaps**: Even `LXMF-rs` (`v0.16.1`) notes that while software parity and bounded RNode/LoRa/Columba/Sideband field tests pass, permanent HIL, full hardware matrices, and long-duration soak/retention acceptance remain open ([FreeTAKTeam/LXMF-rs](https://github.com/FreeTAKTeam/LXMF-rs)).
  3. **500-Byte MTU Throughput Ceiling**: RNS is engineered for resilient low-bandwidth signaling, telemetry, and store-and-forward messages—not high-throughput multi-gigabyte blob streaming (where Iroh/QUIC excels).

## 5. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: 64-byte `X25519 || Ed25519` identity, 16-byte destination hash derivation, 500-byte MTU / 464-byte MDU, Dec 2025 `RNS 1.0.0` + Jan 2026 license/engagement shift (FOSDEM 2026), `LXMF-rs v0.16.1` crate list and p50 microsecond benchmarks, and the 4-engine license/feature matrix.
- **Project Claims**: `2–6 MB` vs `35–60 MB` RAM comparison is reported in Leo Gaggl's Sep 2026 ecosystem analysis; exact RSS depends on interface count, announce cache size, and propagation storage quotas.
- **Speculation / Open Questions**: Whether `LXMF-rs` and `Leviculum` will converge around a shared conformance test suite now that upstream Python governance is non-interactive.

## 6. Relevance to `id`, `Fleet`, and Homelab (`ESP32` / `Threadripper`)

- **Out-of-Band Homelab Control Plane**: Reticulum + `LXMF-rs` (`no_std` `rns-embedded-core`) is a natural fit for resilient, zero-IP out-of-band homelab management (e.g. `ESP32` ATX power control / rack telemetry fallback when LAN/DNS/Tailscale is down).
- **Offline / Sneakernet Transport for `id`**: Complements Iroh/Willow by providing an RF/BLE/LAN store-and-forward fallback for tiny signed state announcements and urgent messages when Internet relays are unreachable.
- **Next Step**: Scope a bounded `LXMF-rs` vs `Leviculum` feasibility spike for homelab OOB telemetry and `id` offline alerts in [reticulum-lxmf-rs-delay-tolerant-mesh-transport-for-id-and-homelab.md](./reticulum-lxmf-rs-delay-tolerant-mesh-transport-for-id-and-homelab.md).

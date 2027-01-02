# `dtn7-rs`, `bp7-rs` & IETF BPv7 (`RFC 9171`, `RFC 9172` BPSec, `RFC 9174` TCPCLv4, `RFC 9713` 2025 Update): Rust/Wasm Store-and-Forward DTN Daemons, Convergence Layers & Epidemic Routing vs. Reticulum, Willow & Iroh for `id` & `fleet`

- **Status**: Living research catalog entry (Lane 2 — Decentralization & Protocols, Batch `b247`)
- **Last verified**: 2027-01-02
- **Tracking issue**: `Refs #20785`
- **Primary references**: [`dtn7/dtn7-rs`](https://github.com/dtn7/dtn7-rs), [`dtn7/bp7-rs`](https://github.com/dtn7/bp7-rs), [DTN7 Project Hub (`dtn7-go` / `dtn7-rs` / `dtn7-kotlin`)](https://dtn7.github.io/), [`RFC 9171` (BPv7)](https://www.rfc-editor.org/info/rfc9171/), [`draft-ietf-dtn-eid-pattern-04` (Nov 2025)](https://www.ietf.org/archive/id/draft-ietf-dtn-eid-pattern-04.html), [IETF DTN / `RFC 9713` (Jan 2025) overview](https://en.wikipedia.org/wiki/Delay-tolerant_networking)
- **Related catalog entries**:
  - [DTN Bundle Protocol (`RFC 9171`) Sneakernet Overview](../protocols-standards/dtn-bundle-protocol-rfc9171-sneakernet.md)
  - [Willow '25, Meadowcap Final, Drop Format, LCMUX & Rust/Go Interop](./willow-25-meadowcap-final-drop-format-lcmux-and-willow-rs-go-interop-2025-2026.md)
  - [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & Iroh 1.0](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
  - [BLAKE3 1.8.9, NATS Server 2.15.4 & Automerge 3.6 Refresh](./blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md)
  - [Eclipse Zenoh 1.9–1.10.2: `io_uring`, QUIC Multistream & `zenoh-pico`](./eclipse-zenoh-19-to-1102-mucalinda-io-uring-quic-multistream-prebindgen-jni-and-zenoh-pico-cve-2026-130603-2026.md)
  - [Yggdrasil 0.5.15 vs. Reticulum & KubeSpan for Homelab](./yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter.md)

## Executive Summary

**IETF Bundle Protocol Version 7 (BPv7)**—standardized across **`RFC 9171`** (core CBOR bundle format), **`RFC 9172`** (Bundle Protocol Security / BPSec), **`RFC 9173`** (default BPSec security contexts), and **`RFC 9174`** (TCP Convergence Layer v4), and updated in **January 2025 by `RFC 9713`** alongside ongoing **EID Patterns** work ([`draft-ietf-dtn-eid-pattern-04`, Nov 2025](https://www.ietf.org/archive/id/draft-ietf-dtn-eid-pattern-04.html))—is the Standards Track successor to experimental `RFC 5050` for store-and-forward **Disruption-Tolerant Networking (DTN)**.

Within the Rust ecosystem, **`dtn7-rs`** ([`dtn7/dtn7-rs`](https://github.com/dtn7/dtn7-rs), dual-licensed **MIT / Apache-2.0**) and its standalone wire-codec crate **`bp7-rs`** ([`dtn7/bp7-rs`](https://github.com/dtn7/bp7-rs)) provide a modular, low-footprint BPv7 daemon (`dtnd`), CLI toolchain, FFI bridge (C/C++, Node.js, Flutter), and first-class **`wasm32-*` WebAssembly** bindings (`wasm-pack`).

**Bottom-line fit for `developing-today/code`**: Do **not** replace **Iroh + Willow / Automerge** with BPv7 for `id`'s primary interactive sync—BPv7 is a message/bundle courier, not a range-based set reconciliation or CRDT state-sync protocol, and `dtn7-rs` carries an explicit WIP stability warning. However, **`bp7-rs` (CBOR bundle framing + Wasm/FFI)** and **`dtn7-rs`'s pluggable Convergence Layer Adapter (CLA) + external-process routing pattern** are directly relevant when `id` or `fleet` needs **standards-compliant, multi-hop store-and-forward bundle custody** across intermittently connected sneakernet, HTTP-pull, UDP, or disaster-recovery links—especially compared with Reticulum/LXMF.

## Standards Landscape (`RFC 9171`–`9174`, `RFC 9713` & EID Patterns)

| Standard / Draft                    | Publication | Scope & Wire Contract                                                                                                                                                                                                                                                    |
| ----------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`RFC 9171`** (BPv7)               | Jan 2022    | Standards Track CBOR-encoded bundle structure; immutable primary block (`source EID`, `destination EID`, creation timestamp, lifetime, control flags, CRC-16/CRC-32); `dtn://` and `ipn:` URI Endpoint IDs; bundle retention constraints & administrative status reports |
| **`RFC 9172` & `RFC 9173`** (BPSec) | Jan 2022    | Per-block integrity (BIB) and confidentiality (BCB) security blocks with EID security-source identity and default cryptographic contexts                                                                                                                                 |
| **`RFC 9174`** (TCPCLv4)            | Jan 2022    | Bidirectional TCP Convergence Layer with EID peer identity, session negotiation, and TLS support                                                                                                                                                                         |
| **`RFC 9713`**                      | Jan 2025    | IETF Standards Track update to `RFC 9171`                                                                                                                                                                                                                                |
| **`draft-ietf-dtn-eid-pattern-04`** | Nov 2025    | Standardized Endpoint ID pattern matching for routing, ACLs, and BPSec policy rules across `dtn:` and `ipn:` schemes                                                                                                                                                     |

### Core BPv7 Wire Properties (`RFC 9171`)

- **Immutable primary block**: Every bundle's primary block CBOR bytes MUST remain unchanged from creation to final delivery, enabling cryptographic verification across untrusted store-and-forward hops.
- **Retention constraints & lifetime**: A bundle node cannot discard a bundle while any retention constraint is active; explicit deletion strips all retention constraints, and bundle lifetime bounds stale queue growth.
- **Fragmentation & administrative records**: Control flags govern fragmentation (`is fragment`, `must not be fragmented`), user-app acknowledgment requests, and optional status reports (reception, forwarding, delivery, deletion).

## Architecture of `dtn7-rs` & `bp7-rs`

### 1. `bp7-rs` — Pure-Rust CBOR Codec, FFI & WebAssembly

[`dtn7/bp7-rs`](https://github.com/dtn7/bp7-rs) decouples `RFC 9171` CBOR serialization/deserialization from daemon networking so applications can embed BPv7 framing without running `dtnd`:

- **Cross-language FFI**: Exposes C/C++, Node.js, and Flutter bindings alongside a CLI debug helper (`bp7`) for hex/raw encode/decode, payload export, and DTN time conversion.
- **First-class `wasm32-*` (`wasm-pack`)**: Automatically builds JS/Wasm bindings (`--target web` or `--target nodejs`) exporting `new_std_bundle_now`, `encode_to_cbor`, `decode_from_cbor`, `bid_from_cbor`, `valid_cbor`, and metadata extractors (`sender`, `recipient`, `timestamp`, `payload`, `is_administrative_record`), enabling browser-native DTN agents (originating from the `B-DTN7` ICT-DM 2019 research lineage).

### 2. `dtn7-rs` (`dtnd`) — Modular Bundle Protocol Agent

[`dtn7/dtn7-rs`](https://github.com/dtn7/dtn7-rs) implements the full Bundle Protocol Agent (`dtnd`) plus Unix-composable helper binaries (`dtnquery`, `dtnrecv`, `dtnsend`, `dtntrigger` for invoking external scripts on bundle arrival, plus `dtnecho2`/`dtnping` examples):

- **Addressing**: Supports both human-readable `dtn://node1/incoming` and compact numeric `ipn:23.42` EIDs.
- **Convergence Layer Adapters (CLAs)**: Ships **TCPCLv4 (`RFC 9174`)**, **Minimal TCP (`mtcp`)**, **HTTP push & HTTP pull** CLAs, **minimal UDP** (without extensions), and **IP neighborhood discovery**, plus an **external-process CLA interface** for custom transports (e.g., LoRa, BLE, or Iroh streams).
- **Routing & Security**: Supports pluggable routing strategies (including **`epidemic`** flooding via `-r epidemic` and external-process routing plugins) and configurable **BPSec (`RFC 9172`)** integrity/confidentiality policies.
- **Application Agent API**: Exposes both a **WebSocket interface** for local/remote application agents and a simple web status UI.
- **Multi-language interop ecosystem**: Interoperates with **`dtn7-go`** (Go research daemon) and **`dtn7-kotlin`** (Kotlin/Android implementation with BPSec support from Nodle.io), as well as space/enterprise C/C++ stacks (`μD3TN`, NASA `BPLib-C`, `DTNME` on the ISS).

## Comparison Against Cataloged Offline / P2P Protocols

| Dimension                  | BPv7 + `dtn7-rs` / `bp7-rs`                               | Reticulum (`RNS 1.6.2`) + `LXMF`                      | Willow '25 + Meadowcap                              | Iroh + Automerge / Subduction             |
| -------------------------- | --------------------------------------------------------- | ----------------------------------------------------- | --------------------------------------------------- | ----------------------------------------- |
| **Primary model**          | Store-and-forward message bundles (`RFC 9171`)            | Delay-tolerant crypto mesh + propagation nodes        | 3D range-based set reconciliation + capability ACLs | Direct QUIC P2P + CRDT document sync      |
| **Wire format & crypto**   | CBOR + optional BPSec (`RFC 9172`)                        | Compact binary + mandatory E2E crypto & stamps        | Verifiable slices (`BAB` / `Meadowcap`)             | QUIC/TLS 1.3 + `BLAKE3` / `Keyhive`       |
| **Transport independence** | Pluggable CLAs (TCPCLv4, HTTP-pull, UDP, external)        | Link-agnostic (LoRa, packet radio, serial, IP)        | Transport-agnostic (`LCMUX`, drop format, Iroh)     | QUIC + HTTP/relay fallback                |
| **Rust / Wasm / Android**  | Rust (`MIT`/`Apache-2.0`), Wasm (`bp7-rs`), `dtn7-kotlin` | Python reference (+ Rust ports); Android via Sideband | Rust (`willow-rs`) + Go (`gomobile`)                | Native Rust, Wasm, Android UniFFI         |
| **Maturity / Governance**  | IETF Standards Track (`RFC 9171`/`9713`); `dtn7-rs` WIP   | Active community OSS; non-IETF spec                   | Spec-first OSS (`Codeberg`)                         | Production Rust OSS (`n0` / Ink & Switch) |

## Failure Modes, Operational Risks & Limitations

1. **Epidemic routing storage amplification**: Default `-r epidemic` replicates bundles to every encountered peer until bundle lifetime expires. Without bounded storage quotas, TTL discipline, or smarter forwarding (e.g., Spray-and-Wait / PRoPHET / external router), constrained Android or edge nodes quickly exhaust disk and bandwidth.
2. **BPSec key distribution is out-of-band**: `RFC 9172` defines block encryption and signing, but does not provide decentralized key discovery or revocation; unlike Willow's Meadowcap capabilities or Keyhive, operators must layer their own PKI or pre-shared EID key mapping.
3. **Upstream crate cadence & WIP warning**: `dtn7-rs` explicitly warns that its codebase is work-in-progress and subject to breaking changes (crates.io `dtn7` releases have been infrequent compared to rapidly moving Iroh/Automerge releases), requiring `cargo install --locked` and careful dependency pinning.
4. **No built-in state reconciliation or CRDT merge**: BPv7 moves opaque Application Data Units (ADUs) reliably across disruptions, but duplicate delivery, out-of-order arrival, and state convergence must still be solved at the application layer (e.g., carrying Automerge patches or Willow drops inside BPv7 payloads).

## Actionable Recommendations for `developing-today/code`

- **Use `bp7-rs` only as an optional sneakernet/DTN envelope, not a sync replacement**: If `id` ever needs IETF-compliant store-and-forward courier transport (e.g., exporting offline Willow drops or Automerge sync deltas across disconnected HTTP-pull or USB/radio relays), wrap them in `bp7-rs` CBOR bundles (leveraging its built-in `wasm32` + FFI support) rather than building a custom envelope.
- **Evaluate `dtn7-rs`'s external-process CLA pattern for `fleet` edge relays**: `dtnd`'s decoupled CLA and `dtntrigger` CLI hooks make it easy to prototype an Iroh-over-DTN or HTTP-pull-CLA bridge for intermittently connected homelab/field nodes without touching core daemon internals.
- **Prefer Reticulum/LXMF for ultra-low-bandwidth radio vs. BPv7 for IP/space/institutional interop**: Reticulum's mandatory E2E encryption and LoRa-optimized framing beat BPv7 on tiny radio MTUs, while BPv7 wins whenever IETF Standards Track interop (`RFC 9171`/`9713`), Wireshark dissectors, or `dtn7-kotlin`/`μD3TN` compatibility is required.

## Primary Sources

- [`dtn7/dtn7-rs` GitHub Repository (Rust BPv7 Daemon, CLAs, BPSec & CLI Helpers)](https://github.com/dtn7/dtn7-rs)
- [`dtn7/bp7-rs` GitHub Repository (Standalone Rust BPv7 CBOR Codec, FFI & `wasm-pack` Bindings)](https://github.com/dtn7/bp7-rs)
- [DTN7 Project Hub (`dtn7-go`, `dtn7-rs`, `dtn7-kotlin`)](https://dtn7.github.io/)
- [IETF `RFC 9171`: Bundle Protocol Version 7](https://www.rfc-editor.org/info/rfc9171/)
- [IETF `draft-ietf-dtn-eid-pattern-04` (Nov 7, 2025) — Bundle Protocol Endpoint ID Patterns](https://www.ietf.org/archive/id/draft-ietf-dtn-eid-pattern-04.html)
- [`dtn7` Crate on crates.io](https://crates.io/crates/dtn7)
- [Delay-Tolerant Networking Overview (`RFC 9171`–`9174`, `RFC 9713` Jan 2025, `μD3TN`, `DTNME`)](https://en.wikipedia.org/wiki/Delay-tolerant_networking)

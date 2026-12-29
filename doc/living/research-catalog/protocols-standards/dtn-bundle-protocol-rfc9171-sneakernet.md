# DTN Bundle Protocol v7 (RFC 9171), BPSec (RFC 9172) & Store-and-Forward Sneakernet

- **Status:** `r2` (Deep Dive)
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#13926`, `#13929`, `#28444`
- **Related Entries:** [`../topics-concepts/multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`p2panda-local-first-sync-stack.md`](p2panda-local-first-sync-stack.md)
- **Last Updated:** `2026-12-27`
- **Next Refresh:** `2027-03-27`

## 1. Executive Summary

**Bundle Protocol version 7 (BPv7, [RFC 9171](https://www.rfc-editor.org/rfc/rfc9171))** and **Bundle Protocol Security (BPSec, [RFC 9172](https://www.rfc-editor.org/info/rfc9172/))** standardize a CBOR-encoded, store-and-forward overlay network engineered for asymmetric, intermittent, and air-gapped links—spanning orbital relays, LoRa/BLE meshes, and USB/QR sneakernet drops. Because BPv7 cleanly separates bundle custody from underlying **Convergence-Layer Adapters (CLAs)** (such as TCPCLv4 in [RFC 9174](https://www.rfc-editor.org/info/rfc9174/)), its wire envelope aligns closely with `developing-today/code`'s `Carrier` adapter architecture (`#13929`). However, recent formal verification of BPSec ([`draft-gupthaa-dtn-bpsec-source-binding-00`, Oct 2026](https://www.ietf.org/archive/id/draft-gupthaa-dtn-bpsec-source-binding-00.html)) demonstrates that naive BPSec deployments remain vulnerable to insider substitution and cross-bundle splice attacks unless acceptors enforce strict source binding and primary-block integrity scope—and for large `id` private archives (`#27943`), pairing a minimal BPv7 CBOR envelope with **BLAKE3/Bao verified streaming** is far safer and simpler than BPv7's hop-by-hop reactive fragmentation.

## 2. Architecture, History & Evolution

BPv7 ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171), published January 2022) replaced the experimental RFC 5050 (BPv6) specification developed by the IRTF Delay-Tolerant Networking Research Group. Key architectural shifts in BPv7 include:

- **CBOR Wire Encoding**: Replaced BPv6's custom SDNV encoding with standard CBOR arrays, allowing compact parsing on constrained nodes and straightforward schema tooling across Rust, Go, Kotlin, and WebAssembly ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171)).
- **Late Binding of Endpoint IDs (EIDs)**: Bundles address logical URI-structured endpoints (`<scheme>:<SSP>`, encoded as `[scheme_code, cbor_ssp]`), deferring resolution to physical transport addresses until each relay selects a next-hop CLA ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171); [IETF EID Pattern Draft](https://www.ietf.org/archive/id/draft-ietf-dtn-eid-pattern-00.html)).
- **Decoupled Security (`RFC 9172`) & Transport (`RFC 9174`)**: Security moved into modular extension blocks (**BIB** for integrity, **BCB** for confidentiality), while reliable TCP framing was standardized separately as **TCPCLv4** ([RFC 9174](https://www.rfc-editor.org/info/rfc9174/)).
- **Bundle-in-Bundle Encapsulation (Tunneling)**: Any serialized bundle byte array can be encapsulated as the Application Data Unit (ADU) payload of an outer bundle traversing a different convergence layer ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171)).

## 3. Mechanics, Protocols & State Models

### Bundle Structure & Control Flags

Every BPv7 bundle is a CBOR indefinite-length array containing a **Primary Block**, zero or more **Canonical Extension Blocks** (identified by unique block numbers), and a **Payload Block** ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171)). Integrity checks use optional CBOR byte-string CRCs (16-bit for CRC type `1`, 32-bit for CRC type `2`). Primary-block processing control flags govern:

- Fragmentation (`is fragment`, `must not be fragmented`).
- Administrative records (`payload is administrative record`), which force `"Transmit status report if block can't be processed"` to zero on all canonical blocks to prevent report storms.
- Lifecycle status reporting (reception, forwarding, delivery, deletion, plus status timestamps) and application acknowledgment requests.

### BPSec (`RFC 9172`) Security Operations & Block Ordering

BPSec applies cryptographic services per target block (`OP(service, target)`):

- **Block Integrity Block (BIB)**: Authenticates one or more target blocks (e.g., payload or primary block). A BIB **MUST NOT** target another security block (BIB or BCB) and **MUST NOT** be verified if its target is also encrypted by a BCB ([RFC 9172](https://www.rfc-editor.org/info/rfc9172/)).
- **Block Confidentiality Block (BCB)**: Encrypts target block-type-specific data **in-place** and provides ciphertext integrity. When both plaintext integrity and encryption are required, `RFC 9172` Section 3.9 mandates a BCB whose security context produces an integrity result rather than stacking a separate BIB and BCB on the same target ([RFC 9172](https://www.rfc-editor.org/info/rfc9172/)).
- **Mandatory Decryption & Fail-Closed Discard**: Receiving nodes that are security acceptors (or the bundle destination) must decrypt BCBs and strip satisfied operations; if an encrypted payload block fails authentication/decryption, the entire bundle **MUST be discarded** ([RFC 9172](https://www.rfc-editor.org/info/rfc9172/)).

### Store-and-Forward vs. Content-Addressed Sync Comparison

| Dimension                | BPv7 (`RFC 9171`) + BPSec (`RFC 9172`)                 | `id` Private Archive (`BLAKE3`/`Bao` + `Carrier`)     | `p2panda` / `Iroh` Local-First Sync           |
| :----------------------- | :----------------------------------------------------- | :---------------------------------------------------- | :-------------------------------------------- |
| **Unit of Transfer**     | Self-contained CBOR bundle (EID + TTL + blocks)        | Content-addressed blob / Merkle-verified Bao stream   | Signed operation log / CRDT delta stream      |
| **Transport Decoupling** | Native CLAs (TCPCLv4, UDP, BLE, LoRa, USB drop)        | Pluggable `Carrier` adapters (`#13929`)               | QUIC (`Iroh`) + relay / local mDNS            |
| **Partial Verification** | Reactive/proactive bundle fragmentation (offset-based) | Incremental 16 KiB Bao outboard/inboard Merkle proofs | Per-operation signature verification          |
| **Security Model**       | Per-block BIB/BCB (requires acceptor source binding)   | End-to-end AEAD + Ed25519/MLS capability envelopes    | Capability/group encryption (Keyhive/p2panda) |
| **TTL & Eviction**       | Built-in creation timestamp + lifetime eviction        | Explicit retention / pin policy                       | Log compaction / shallow snapshots            |

## 4. Failure Modes & Security Gotchas

1. **BPSec Insider Substitution & Cross-Bundle Splice Attacks**: Formal analysis in the Tamarin prover ([`draft-gupthaa-dtn-bpsec-source-binding-00`, Oct 2026](https://www.ietf.org/archive/id/draft-gupthaa-dtn-bpsec-source-binding-00.html)) proved that accepting a BCB/BIB from _any_ authorized node allows a compromised intermediate source to strip and re-secure a forged payload under its own keys, even under `RFC 9172` Section 8.2.2's mitigation. Furthermore, placing a separate BIB on the primary block does not bind it to the payload, allowing blocks from two genuine bundles by the same sender to be spliced together. Mitigations require **Acceptor Rules R1–R5**: pin authoritative security sources per flow/block (treating the ASB `Security Source` field as an untrusted hint), fail closed when missing, and enforce primary-block bit `0` in the payload BIB's `RFC 9173` integrity scope flags.
2. **Fragmentation vs. Verified Streaming**: BPv7 fragmentation splits payloads at arbitrary byte offsets without per-chunk cryptographic trees, meaning corrupted or reordered sneakernet fragments cannot be verified independently until reassembly. Setting the `must not be fragmented` flag and chunking large payloads at the application layer with `BLAKE3`/`Bao` avoids unverified partial buffering.
3. **Clock Skew & Premature TTL Eviction**: BPv7 lifetime checks depend on creation timestamps (DTN time since 2000-01-01). Air-gapped microcontrollers or drifted mobile devices without NTP can accidentally mint expired bundles or evict valid sneakernet drops prematurely unless `creation_timestamp = 0` (with Age extension block) is used.
4. **Codec vs. Daemon Scope Gap in Rust**: [`dtn7/bp7-rs`](https://github.com/dtn7/bp7-rs) implements BPv7 CBOR encoding/decoding and validation only—it does **not** include BPSec cryptography, routing, or CLAs (which live separately in `dtn7-rs` or `dtn7-kotlin` for BPSec; [DTN7 Project](https://dtn7.github.io/)).

## 5. Benchmarks, Footprint & Cross-Platform (Wasm / Android / Embedded) Implications

- **Rust + WebAssembly (`bp7-rs`)**: `dtn7/bp7-rs` compiles cleanly to `wasm32-*` via `wasm-pack build --target web` or `--target nodejs`, exporting browser-ready JS functions (`new_std_bundle_now`, `encode_to_cbor`, `decode_from_cbor`, `valid_cbor`) alongside C/C++, Node.js, and Flutter FFI bindings ([`bp7-rs` GitHub](https://github.com/dtn7/bp7-rs)). The DTN7 authors report that the Rust + Wasm implementation handles high bundle workloads with minimal memory/storage footprint ([DTN7 Project](https://dtn7.github.io/)).
- **Android & Sneakernet Carriers**: Pairing `bp7-rs` (via `UniFFI` / `cargo-ndk` with 16 KB ELF alignment) or `dtn7-kotlin` (which includes BPSec draft support) enables offline Android-to-Android bundle drops over USB-C mass storage, SD cards, BLE, or animated QR codes.
- **LoRa / Microcontroller Profile**: Because BPv7 uses compact CBOR and optional 16-bit CRCs, a `no_std` subset carrying small control/metadata bundles (<200 bytes) fits LoRaWAN/Meshtastic MTU budgets when `must not be fragmented` is set and BPSec is replaced or supplemented by compact AEAD envelopes.

## 6. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `RFC 9171` (BPv7), `RFC 9172` (BPSec), and `RFC 9174` (TCPCLv4) were published in January 2022, specifying CBOR bundle encoding, EID late binding, BIB/BCB in-place security operations, and TCP convergence framing ([RFC 9171](https://www.rfc-editor.org/rfc/rfc9171); [RFC 9172](https://www.rfc-editor.org/info/rfc9172/); [RFC 9174](https://www.rfc-editor.org/info/rfc9174/)).
  - `draft-gupthaa-dtn-bpsec-source-binding-00` (Oct 27, 2026) documented Tamarin-verified insider substitution and primary/payload splice attacks in BPSec and proposed Acceptor Rules R1–R5 ([IETF Draft](https://www.ietf.org/archive/id/draft-gupthaa-dtn-bpsec-source-binding-00.html)).
  - `dtn7/bp7-rs` implements BPv7 CBOR encoding/decoding with native `wasm32-*` (`wasm-pack`) and C/C++/Node.js/Flutter FFI support, without bundling daemon transport logic ([`bp7-rs` GitHub](https://github.com/dtn7/bp7-rs)).
- **Vendor / Author Claims**:
  - The DTN7 project's statement that `dtn7-rs` and WebAssembly provide "enough performance for even higher bundle workloads, while at the same time leaving only a minimal memory/storage footprint" is an author evaluation summary without standardized byte/throughput tables in the landing page ([DTN7 Project](https://dtn7.github.io/)).
- **Speculation / Open Validation**:
  - Exact `no_std` flash/RAM footprint of a stripped CBOR BPv7 + Ed25519/ChaCha20-Poly1305 profile on ESP32/LoRa nodes, and throughput overhead of wrapping `id` Bao-verified archive chunks inside BPv7 envelopes vs. raw `id` `Carrier` frames.

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Offline Private Archives & `Carrier` Adapters, `#13926`, `#13929`, `#27943`)**: Treat **BPv7 (`RFC 9171`) as an optional interoperability `Carrier` envelope** for external DTN/mesh/sneakernet bridges rather than replacing `id`'s native content-addressed `BLAKE3`/`Bao` framing. Always set `must not be fragmented`, keep cryptographic authenticity end-to-end inside `id`'s signed capability envelope (or enforce BPSec R1–R5 source binding), and use `bp7-rs` in Wasm/Rust for lightweight bundle inspection.
- **`Fleet` & `Super` (Air-Gapped Relay & Edge Telemetry)**: BPv7's store-and-forward lifecycle and TCPCLv4 (`RFC 9174`) provide a clean pattern for intermittent homelab/edge sites syncing encrypted telemetry or patch bundles back to `Fleet` when WAN links drop.
- **`Launchpad` & `Roc`**: `Launchpad` browser clients can inspect or export sneakernet `.bp7` drop files directly in-browser via `bp7-rs` Wasm (`wasm-pack --target web`) without a server; `Roc` arcade runtimes do not need DTN framing in gameplay loops, though offline cartridge distribution over sneakernet mirrors the same chunked-archive pattern.

## 8. Primary Citations

1. [IETF RFC 9171 — Bundle Protocol Version 7 (Jan 2022)](https://www.rfc-editor.org/rfc/rfc9171)
2. [IETF RFC 9172 — Bundle Protocol Security (BPSec, Jan 2022)](https://www.rfc-editor.org/info/rfc9172/)
3. [IETF RFC 9174 — Delay-Tolerant Networking TCP Convergence-Layer Protocol Version 4 (TCPCLv4, Jan 2022)](https://www.rfc-editor.org/info/rfc9174/)
4. [IETF Internet-Draft — Acceptor Source Binding for Bundle Protocol Security (`draft-gupthaa-dtn-bpsec-source-binding-00`, Oct 27, 2026)](https://www.ietf.org/archive/id/draft-gupthaa-dtn-bpsec-source-binding-00.html)
5. [dtn7/bp7-rs — Rust BPv7 Codec, FFI & WebAssembly Bindings (GitHub)](https://github.com/dtn7/bp7-rs)
6. [DTN7 Project — Open-Source BPv7 Implementations (`dtn7-rs`, `dtn7-go`, `dtn7-kotlin`)](https://dtn7.github.io/)

# n0 QUIC NAT Traversal (`draft-01`, Dec 2026), IETF QUIC Address Discovery (`draft-01`), and Multipath `qlog` (`draft-00`) for `iroh`, `noq`, `id`, and `fleet`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Series**: `research-library-lane2-b179-v1` (Refs #20785)
- **Date**: 2026-12-29
- **Status**: Living architecture & standards synthesis (grounded in Dec 2026 IETF QUIC WG drafts and IANA QUIC provisional registrations)

## Executive Summary

With **RFC 10069** (_Multiple Paths for QUIC_, Nov 2026) now published as a Proposed Standard, the final missing pieces for standardized, encrypted, in-band peer-to-peer connectivity over QUIC are crystallizing around three tightly coupled IETF Internet-Drafts:

1. **`draft-bruynooghe-n0-quic-nat-traversal-01`** (_n0 QUIC NAT Traversal_, Floris Bruynooghe / n0, **2026-12-22**, 9 pages, with IANA provisional QUIC frame registrations dated **2026-12-19**) — documents n0's production implementation of QUIC NAT traversal in `noq` / `iroh`, combining RFC 10069 Multipath QUIC orthogonally with QUIC Address Discovery while introducing strictly directional wire frames (`ADD_ADDRESS` `0x3d7f90..0x3d7f91`, `REACH_OUT` `0x3d7f92..0x3d7f93`, and `REMOVE_ADDRESS` `0x3d7f94`).
2. **`draft-ietf-quic-address-discovery-01`** (_QUIC Address Discovery_, Marten Seemann & Christian Huitema, **2026-08-15**, 7 pages, QUIC WG Document) — replaces unencrypted STUN with the `address_discovery` (`0x9f81a176`) transport parameter and encrypted `OBSERVED_ADDRESS` (`0x9f81a6..0x9f81a7`) probing frames inside the QUIC application-data envelope, eliminating STUN packet-multiplexing fingerprints (`RFC 7983`) and preserving QUIC bit greasing (`RFC 9287`).
3. **`draft-huitema-quic-qlog-multipath-00`** (_QLOG extensions for Multiple Paths in QUIC_, Christian Huitema, Yanmei Liu, Altanai Bisht & Noriyuki Kurosu, **2026-12-01**, 16 pages) — extends the `qlog` QUIC namespace (`urn:ietf:params:qlog:events:quic#multipath-00`) with first-class `path_id` event headers (explicitly decoupled from network 4-tuples) and Base-importance lifecycle events (`QUICPathCreated`, `QUICPathAbandoned`, `QUICPathStatusUpdated`).

For **`developing-today/code`** (`id` peer-to-peer relays/direct paths, `fleet` multi-node control/data meshes, and `iroh` / `noq` upgrades), this triad replaces ad-hoc out-of-band holepunching and unencrypted STUN probing with an end-to-end encrypted, auditable, multipath-native connectivity pipeline.

---

## 1. Architecture of the Orthogonal Triad

Earlier P2P QUIC designs coupled address discovery, candidate exchange, and holepunching into bespoke application protocols (or legacy STUN/ICE side-channels). The late-2026 n0 + IETF QUIC WG design deliberately decomposes these concerns into three orthogonal layers:

| Layer                          | Specification                                        | Date / Status                                            | Wire Primitives                                                                                                | Architectural Responsibility                                                                                              |
| :----------------------------- | :--------------------------------------------------- | :------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ |
| **Address Discovery**          | `draft-ietf-quic-address-discovery-01`               | 2026-08-15 (QUIC WG Document)                            | TP `0x9f81a176` (`address_discovery`); Frame `0x9f81a6..0x9f81a7` (`OBSERVED_ADDRESS`)                         | Encrypted, in-band observation of reflexive external IPv4/IPv6 + UDP port on every path (including handshake path).       |
| **NAT Traversal Signaling**    | `draft-bruynooghe-n0-quic-nat-traversal-01`          | 2026-12-22 (Individual I-D; IANA provisional 2026-12-19) | Frames `0x3d7f90..0x3d7f91` (`ADD_ADDRESS`), `0x3d7f92..0x3d7f93` (`REACH_OUT`), `0x3d7f94` (`REMOVE_ADDRESS`) | Directional candidate advertisement and round-synchronized holepunch coordination between QUIC client and server.         |
| **Path Execution & Telemetry** | `RFC 10069` + `draft-huitema-quic-qlog-multipath-00` | 2026-11 (RFC) / 2026-12-01 (I-D)                         | Per-path PN spaces, `PATH_ACK`, `urn:ietf:params:qlog:events:quic#multipath-00`, `path_id` headers             | Concurrent direct + relayed path establishment, seamless migration/fallback, and structured path-lifecycle observability. |

A defining design principle of `draft-bruynooghe-n0-quic-nat-traversal-01` is **application-level candidate control**: addresses learned via `OBSERVED_ADDRESS` (or local interface enumeration) are propagated up to the application layer, which decides which candidates to filter, prioritize, or pass back down into the QUIC stack for NAT traversal. This keeps privacy policy (e.g., withholding LAN/VPN addresses or enforcing relay-only modes in `id` and `fleet`) strictly in application code rather than hardcoded inside `noq`.

---

## 2. `draft-bruynooghe-n0-quic-nat-traversal-01` (Dec 22, 2026)

### 2.1 Evolution from `draft-seemann-quic-nat-traversal` and `-00`

The July 2026 `-00` draft documented n0's initial deployment of Marten Seemann & Eric Kinnear's QUIC NAT traversal model inside `noq` (n0's Quinn fork powering Iroh). The **December 22, 2026 `-01` revision** (accompanied by IANA provisional QUIC frame registrations on **2026-12-19**) sharpens the wire format and role enforcement:

- **Explicit Frame Rename & Provisional Codepoints**: Instead of the earlier `PUNCH_ME_NOW` naming from `draft-seemann-quic-nat-traversal`, n0's `-01` spec standardizes on **`REACH_OUT`** (`0x3d7f92..0x3d7f93`), paired with **`ADD_ADDRESS`** (`0x3d7f90..0x3d7f91`) and **`REMOVE_ADDRESS`** (`0x3d7f94`).
- **Strict Role Directionality (`PROTOCOL_VIOLATION`)**:
  - **Server -> Client only**: `ADD_ADDRESS` (`0x3d7f90` IPv4 / `0x3d7f91` IPv6, carrying `Sequence Number (i)` and address/port) and `REMOVE_ADDRESS` (`0x3d7f94`). If a server receives an `ADD_ADDRESS` or `REMOVE_ADDRESS` frame, it **MUST close the connection with `PROTOCOL_VIOLATION`**.
  - **Client -> Server only**: `REACH_OUT` (`0x3d7f92` IPv4 / `0x3d7f93` IPv6, carrying `round (i)` and one of the client's address candidates). If a server sends a `REACH_OUT` frame, the client **MUST close the connection with `PROTOCOL_VIOLATION`**.
- **Multipath-First Holepunching**: Rather than tearing down or migrating a single-path relayed connection prematurely, the client and server keep the initial relayed path (e.g., an Iroh Relay v3 path) alive as Path 0 while opening candidate direct paths concurrently under RFC 10069 Multipath QUIC. Once a direct path validates via synchronized `REACH_OUT` rounds and QUIC `PATH_CHALLENGE`/`PATH_RESPONSE`, traffic shifts seamlessly with zero handshake interruption.

### 2.2 Operational Implications for `noq` & `iroh`

- **Relay-Backed Bootstrap**: A peer initially dials over an Iroh relay, establishes a fully authenticated TLS 1.3 / QUIC connection (with post-quantum `X25519MLKEM768` where enabled), and immediately exchanges `OBSERVED_ADDRESS` and `ADD_ADDRESS`/`REACH_OUT` frames inside that encrypted tunnel—eliminating any separate cleartext signaling channel for candidate coordinates.
- **No Unbounded Candidate Churn**: Because `ADD_ADDRESS` uses monotonic `Sequence Number (i)` and explicit `REMOVE_ADDRESS` frames, long-lived `fleet` control sessions that roam across Wi-Fi, 5G, and WireGuard interfaces can cleanly retire stale NAT mappings without forcing a full reconnect.

---

## 3. `draft-ietf-quic-address-discovery-01` (Aug 15, 2026)

### 3.1 Why Replace STUN Inside QUIC?

Section 1 of `draft-ietf-quic-address-discovery-01` enumerates five concrete engineering reasons to move address discovery into QUIC itself:

1. **Encryption by Default**: STUN requires pre-provisioned shared keys for encryption and is typically sent in cleartext; QUIC wraps address observations inside TLS 1.3.
2. **Resistance to On-Path Tampering**: Encrypted observations cannot be read or forged by middleboxes.
3. **Elimination of P2P Fingerprinting**: STUN's packet format is designed for UDP port demultiplexing (`RFC 7983`), which lets network observers trivially detect STUN and infer P2P traffic. In-band `OBSERVED_ADDRESS` frames are indistinguishable from ordinary QUIC packets.
4. **Simplified Load-Balancer Routing**: Behind CID-routing L4 load balancers, removing STUN avoids dual-protocol demux paths.
5. **QUIC Bit Greasing Compatibility**: Without STUN demultiplexing constraints, endpoints can freely enable QUIC fixed-bit greasing (`RFC 9287`).

### 3.2 Wire Format, 0-RTT Rules, and Security Controls

- **Transport Parameter**: `address_discovery` (`0x9f81a176`), carrying a variable-length integer:
  - `1`: Endpoint wants to **receive** address observations, but will **not provide** them.
  - `2`: Endpoint wants to **receive** address observations **and is willing to provide** them.
  - _(0-RTT Constraint)_: Both endpoints **MUST** remember the parameter value for 0-RTT resumption so `OBSERVED_ADDRESS` frames can be sent in 0-RTT packets; if the server accepts 0-RTT data, it **MUST NOT** disable the extension or alter its value on the resumed connection.
- **`OBSERVED_ADDRESS` Frame (`0x9f81a6..0x9f81a7`)**:
  - Layout: `Type (i) = 0x9f81a6..0x9f81a7`, `Sequence Number (i)`, `[IPv4 (32)]` (when LSB = `0`) or `[IPv6 (128)]` (when LSB = `1`), `Port (16)` (network byte order).
  - Semantics: Application-data packet number space only; classified as a **probing frame** (`RFC 9000` Section 9.1); ack-eliciting and retransmitted **on the same path** if lost.
  - Monotonic Ordering: `Sequence Number` is monotonically increasing per connection; receivers **SHOULD** ignore an incoming `OBSERVED_ADDRESS` if they already received one for the same path with an equal or higher sequence number.
  - Enforcement: Sending `OBSERVED_ADDRESS` to a peer that did not request observations triggers **`PROTOCOL_VIOLATION`**.
- **Anti-Spoofing & Rate Limiting (Section 6)**:
  - Requesters **cannot blindly trust** reported addresses (a malicious peer could lie to steer holepunching or trigger amplification elsewhere).
  - Providers **MAY rate-limit** `OBSERVED_ADDRESS` emission (mirroring NAT-rebinding / spoofed-packet defenses in Section 6.2) so an attacker spoofing source IP/ports cannot force a flood of `OBSERVED_ADDRESS` frames.

---

## 4. `draft-huitema-quic-qlog-multipath-00` (Dec 1, 2026)

When `id` or `fleet` nodes run concurrent relayed and direct paths via `noq` + RFC 10069 + n0 QNT, diagnosing why a direct path failed to promote or why packet loss spiked during a handoff requires path-aware telemetry. `draft-huitema-quic-qlog-multipath-00` fills this gap cleanly on top of the `qlog` `draft-16` main schema:

- **Schema Identification**:
  - Final RFC URN: `urn:ietf:params:qlog:events:quic#multipath`
  - Draft-00 URI: `urn:ietf:params:qlog:events:quic#multipath-00` (mandatory during pre-RFC interop).
- **Decoupling `path_id` from Network 4-Tuples (Section 4)**:
  - Adds an explicit `path_id` field to event headers.
  - **Critical invariant**: Implementations **MUST NOT** infer `path_id` from a network `tuple` identifier (`quic:tuple_assigned`), because multiple logical `path_id`s can share the same 4-tuple and a single `path_id` can migrate to a new 4-tuple after NAT rebinding.
- **Three Base-Importance Path Lifecycle Events (Section 5)**:
  - `ProtocolEventData /= QUICPathCreated / QUICPathAbandoned / QUICPathStatusUpdated`
  - Every event carries its corresponding `path_id` in the event header; `error_code` and `sequence_number` use `uint64` constrained to `0..2^62 - 1` (matching RFC 10069 varint bounds).
- **Cross-Path Frame Logging**:
  - Frames carry the on-wire `path_id` explicitly (e.g., a `PATH_ACK` transmitted on Path 0 acknowledging packets received on Path 1 logs `"path_id": 1` inside the frame object). Unknown error codes log `"error": "unknown"` alongside the numeric `error_code`.

---

## 5. Concrete Recommendations for `developing-today/code` (`id`, `fleet`, `iroh`, `noq`)

1. **Adopt Application-Controlled Candidate Filtering in `id` and `fleet`**: Mirror `draft-bruynooghe-n0-quic-nat-traversal-01`'s layering boundary—consume `OBSERVED_ADDRESS` events from `noq` into an explicit policy filter (stripping private/link-local/CGNAT ranges when traversing untrusted relays, or prioritizing LAN/Tailnet addresses inside trusted `fleet` clusters) before feeding candidates into `ADD_ADDRESS`/`REACH_OUT`.
2. **Harden Against `OBSERVED_ADDRESS` Spoofing & Rate-Limit Relay Providers**: Any `id` relay or `fleet` edge node acting as an `address_discovery` provider (`value = 2`) should enforce per-connection rate limits on `OBSERVED_ADDRESS` generation and require path validation before trusting any peer-advertised candidate.
3. **Wire `urn:ietf:params:qlog:events:quic#multipath-00` Into Debug/Canary Captures**: Pair the `qlog` `draft-16` JSON-SEQ pipeline with `path_id`-tagged `QUICPathCreated` / `QUICPathAbandoned` / `QUICPathStatusUpdated` events so direct-vs-relay promotion latency, `REACH_OUT` round success rates, and NAT-rebinding migrations can be audited without conflating logical paths with UDP 4-tuples.
4. **Track Provisional IANA Codepoint Graduation**: Pin `0x3d7f90..0x3d7f94` (`ADD_ADDRESS`, `REACH_OUT`, `REMOVE_ADDRESS`) and `0x9f81a176` / `0x9f81a6..0x9f81a7` (`address_discovery` / `OBSERVED_ADDRESS`) behind explicit versioned feature flags in `noq` upgrades so future IETF WG adoption/revisions do not break mixed-version `fleet` rollouts.

---

## 6. Related Research in This Catalog

- [IETF `qlog` `draft-16` (Dec 2026) & `iroh`/`noq`/`quiche` Telemetry](./ietf-qlog-draft-16-dec-2026-main-schema-quic-h3-events-json-seq-cddl-uri-versioning-and-iroh-noq-quiche-telemetry-for-id-and-fleet-2026.md)
- [RFC 10069 Multiple Paths for QUIC (2026): Path IDs, Per-Path PN Spaces & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [Draft IETF QUIC Multipath (RFC 10069) & Rust QUIC Implementations](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md)
- [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [Iroh 0.15 to 0.17: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [HTTP/3 MASQUE (RFC 9298 / RFC 9484) QUIC Proxy vs Iroh Relays](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- [`rust-libp2p` 0.55–0.57: AutoNAT, DCUtR, Gossipsub & Iroh Tradeoffs](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md)

## 7. Primary Sources

- [IETF Datatracker: `draft-bruynooghe-n0-quic-nat-traversal-01` (n0 QUIC NAT Traversal, Dec 22, 2026)](https://datatracker.ietf.org/doc/draft-bruynooghe-n0-quic-nat-traversal/)
- [IETF HTML Draft: `draft-bruynooghe-n0-quic-nat-traversal-01`](https://datatracker.ietf.org/doc/html/draft-bruynooghe-n0-quic-nat-traversal-01)
- [IANA QUIC Registry (Provisional Frame Types `0x3d7f90..0x3d7f94`, Dec 19, 2026)](https://www.iana.org/assignments/quic)
- [IETF Datatracker: `draft-ietf-quic-address-discovery-01` (QUIC Address Discovery, Aug 15, 2026)](https://datatracker.ietf.org/doc/draft-ietf-quic-address-discovery/)
- [IETF Archive HTML: `draft-ietf-quic-address-discovery-01`](https://www.ietf.org/archive/id/draft-ietf-quic-address-discovery-01.html)
- [IETF Datatracker: `draft-huitema-quic-qlog-multipath-00` (QLOG extensions for Multiple Paths in QUIC, Dec 1, 2026)](https://datatracker.ietf.org/doc/draft-huitema-quic-qlog-multipath/)
- [IETF QUIC Working Group Active Documents](https://datatracker.ietf.org/wg/quic/)

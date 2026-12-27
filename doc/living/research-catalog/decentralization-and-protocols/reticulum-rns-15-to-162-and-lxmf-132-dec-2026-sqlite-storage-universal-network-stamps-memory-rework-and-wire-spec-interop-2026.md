# Reticulum (`RNS`) 1.5.0–1.6.2 & `LXMF` 1.0–1.3.2 (Dec 2026): SQLite Default Storage, Universal Network Stamps, Memory Rework, and Wire-Spec Interop

- **Category**: Decentralization & Protocols — Delay-Tolerant Cryptographic Mesh & Off-Grid Transport
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [`markqvist/Reticulum` Releases & Changelog](https://github.com/markqvist/Reticulum/releases), [`Changelog.md`](https://github.com/markqvist/Reticulum/blob/master/Changelog.md), [`lxmf` on PyPI (`1.3.2`)](https://pypi.org/project/lxmf/), [`thatSFguy/reticulum-specifications`](https://github.com/thatSFguy/reticulum-specifications)
- **Related Program**: Research Library (`#20785`), `id` Offline/Delay-Tolerant Sync, Homelab & Off-Grid Mesh
- **Companion Catalog Entries**:
  - [Reticulum (`RNS 1.0`) and `LXMF` Rust Ecosystem: Cryptographic Mesh, 500-Byte MTU, and Four Rust Engines](./reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md)
  - [Reticulum `lxmf-rs` Delay-Tolerant Mesh Transport for `id` and Homelab](./reticulum-lxmf-rs-delay-tolerant-mesh-transport-for-id-and-homelab.md)
  - [Meshtastic 2.6–2.7.26 & 2.8-alpha: LoRa Next-Hop Routing, X25519 PKI CVEs, and MeshCore vs. Reticulum](./meshtastic-26-to-2726-and-28-alpha-2025-2026-lora-next-hop-routing-x25519-pki-cves-and-meshcore-vs-reticulum-2026.md)
  - [Meshtastic 2.7 vs. Reticulum and MeshCore for Homelab and Off-Grid Mesh](./meshtastic-27-vs-reticulum-and-meshcore-for-homelab-and-offgrid-mesh-2026.md)
  - [Yggdrasil 0.5.15: Ironwood IPv6 Mesh Routing, QUIC SNI, and Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
  - [Iroh 1.5–1.7: Post-Quantum X25519MLKEM768, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)

## Executive Summary

In November–December 2026, **Reticulum (`RNS`)** shipped its largest operational and anti-spam transition since `1.0`: **`1.6.0` → `1.6.1` → `1.6.2`** (Nov 7 – Dec 2, 2026), moving default persistence to **SQLite**, overhauling memory management for constrained appliances, and rolling out **Universal Network Stamps** from opt-in verification (`1.6.0`) to default emission (`1.6.1`) to **full default enforcement (`1.6.2`)** ([`Reticulum` Changelog](https://github.com/markqvist/Reticulum/blob/master/Changelog.md)). In parallel, **`LXMF`** graduated from `1.0.0` (May 28, 2026) to **`1.3.2`** (Dec 2, 2026), standardizing interaction fields and introducing an 8-element propagation-node announce format that breaks strict 7-element parsers ([PyPI `lxmf`](https://pypi.org/project/lxmf/), [`reticulum-specifications`](https://github.com/thatSFguy/reticulum-specifications)).

For `developing-today/code`, this refresh matters directly for any Rust/Swift/Go Reticulum client or homelab off-grid relay: pre-`1.6.x` nodes can no longer communicate directly with stamp-enforcing `1.6.2` nodes, and non-Python implementations must track both universal stamp workblocks and `LXMF 1.3`'s 8-element propagation-node announces while accounting for `LXMF`'s continued lack of an external security audit.

## Release Timeline (May – Dec 2026)

| Release | Date | Key Verified Changes |
| :--- | :--- | :--- |
| **`LXMF 1.0.0`–`1.0.1`** | 2026-05-28 – 2026-06-01 | Graduated `1.0`; standardized interaction fields (`0x30`/`0x31` replies, `FIELD_REACTION = 0x40`, `0x41` comments, `0x42` continuations) and 3-element delivery announces (`[display_name, stamp_cost, [SF_COMPRESSION]]`) ([PyPI](https://pypi.org/project/lxmf/), [Spec Audit](https://salemdata.net/public/reticulum/README.html)). |
| **`RNS 1.5.0`–`1.5.5`** | 2026-08 – 2026-10-02 | Priority-based ingress queue backend; live `rnstatus --attach`/`--detach`/`--reload`; auto-connect interface discovery on Windows/macOS; author-reported **~5.7x HKDF** and **~90x large-frame IFAC** speedups ([Releases](https://github.com/markqvist/Reticulum/releases), [`Changelog.md`](https://github.com/markqvist/Reticulum/blob/master/Changelog.md)). *(Author-reported figures; not independently benchmarked here.)* |
| **`RNS 1.6.0`** | 2026-11-07 | **SQLite default storage backend**; memory management overhaul (author-reported **~50%** reduction on transport nodes, **up to 80%** on standalone/appliance nodes); core **Network Stamp** primitives landed with verification exercised and enforcement off by default ([Releases](https://github.com/markqvist/Reticulum/releases)). |
| **`RNS 1.6.1`** | 2026-11-18 | Network stamp generation/emission enabled by default (expect first-run CPU load generating destination stamps); destination-type hash filtering; global/per-interface hop limiters; `BackboneInterface` `client_limit` (default `500`); `blocked_ips` file; direct remote transport-node blackholing; configurable stamp worker caps & niceness ([`Changelog.md`](https://github.com/markqvist/Reticulum/blob/master/Changelog.md)). |
| **`RNS 1.6.2` & `LXMF 1.3.2`** | 2026-12-02 | **Full network stamp enforcement enabled by default**; all stamp types unified onto one universal workblock format (legacy format temporary); explicit `static_transport_identity` required for discoverable non-transport interfaces; `LXMF 1.3` emits 8-element propagation-node announces (`element [7]` fractional costs) and raises `PN_STAMP_THROTTLE` from `180 s` to `300 s` ([Releases](https://github.com/markqvist/Reticulum/releases), [`reticulum-specifications`](https://github.com/thatSFguy/reticulum-specifications)). |

## Architectural Deep Dive

### 1. Three-Phase Universal Network Stamps (`1.6.0` → `1.6.2`)

Reticulum `1.6.x` addresses announce-flooding and link-exhaustion spam passively—without inter-node coordination or new consensus protocols—by embedding proof-of-work stamps across all four core primitives ([Releases](https://github.com/markqvist/Reticulum/releases)):

- **Identities**: Carry an embedded stamp inside the Reticulum Identity keyset with zero extra wire bytes or identity-format changes.
- **Destinations**: One-time persistent stamp generation embedded in announces alongside required link-request cost (backwards-compatible with older relays, though generating high-target stamps spikes CPU on first startup under `1.6.1+`).
- **Path Requests & Link Requests**: Stamped transparently (link requests embed stamps inside the ephemeral link-request keyset according to the destination's announced cost).
- **Enforcement Boundary (`1.6.2`)**: Starting Dec 2, 2026, `1.6.2` nodes **drop** destination announces, path requests, and link requests that fail stamp requirements. Pre-`1.6.x` nodes cannot communicate directly with stamp-enforcing nodes, though legacy transport nodes still forward stamped packets transparently for `1.6.x` peers.

### 2. SQLite Storage, Memory Rework & Operator Controls (`1.6.0`–`1.6.1`)

- **SQLite Default Backend**: Replaces legacy flat-file persistence with SQLite by default, paired with reworked memory management that the author reports cuts RAM by **~50%** on long-running transport nodes and **up to 80%** on standalone/appliance instances ([`Changelog.md`](https://github.com/markqvist/Reticulum/blob/master/Changelog.md)). *(Author-reported figures; validate on target ARM/ESP32/homelab hosts.)*
- **Operational Guardrails**: `1.6.1` adds `BackboneInterface` `client_limit` (default `500`), static `blocked_ips` files, direct blackholing of remote transport nodes, per-interface hop limiters, and configurable stamp worker limits + process niceness to prevent stamp generation from starving low-power hosts.

### 3. Wire-Spec Traps, Audit Status & Polyglot Ecosystem

- **`LXMF 1.3` Wire-Format Interop Trap**: Per [`thatSFguy/reticulum-specifications`](https://github.com/thatSFguy/reticulum-specifications) (verified Dec 3, 2026 against upstream Python), `LXMF 1.3` propagation-node announces emit **8 elements** (`element [7]` carries fractional costs). Any Rust/Go/Swift parser asserting `len(data) == 7` instead of `len(data) >= 7` rejects every `LXMF 1.3` propagation node. Likewise, `transient_id` is a full 32-byte hash (not 16 bytes), and `PN_STAMP_THROTTLE` rose from `180 s` (`1.2.1`) to `300 s` (`1.3`).
- **Security Audit & Provenance Gap**: The `lxmf 1.3.2` PyPI listing explicitly warns that `LXMF` remains beta/experimental and **has not undergone an external security audit**, and its Dec 2, 2026 wheels/sdists were uploaded without PyPI Trusted Publishing provenance ([PyPI `lxmf`](https://pypi.org/project/lxmf/)).
- **Polyglot Parity**: `ReticulumSwift` tracks `RNS 1.6.2` interoperability ([`SullivanPrell/ReticulumSwift`](https://github.com/SullivanPrell/ReticulumSwift), Dec 20, 2026), while `go-reticulum` tracks `LXMF 1.1.0` ([`gmlewis/go-reticulum`](https://github.com/gmlewis/go-reticulum)). Non-Python Rust engines must be audited against `1.6.2` universal stamp enforcement before assuming mesh interoperability.

## Actionable Recommendations for `developing-today/code`

1. **Pin Minimum Homelab/Relay Baseline to `RNS >= 1.6.2` & `LXMF >= 1.3.2`**: Upgrade any Reticulum transport nodes to `1.6.2+` so they satisfy default universal network stamp enforcement, inherit the SQLite backend + `BackboneInterface` `client_limit=500`, and configure explicit stamp worker caps on constrained homelab nodes.
2. **Gate Any Rust/Non-Python Reticulum Integration on `1.6.2` Stamp + `LXMF 1.3` 8-Element Announce Tests**: Before adopting any Rust Reticulum/LXMF crate for `id` off-grid transport, run wire-level interoperability checks for universal stamp workblocks and `len(data) >= 7` propagation-node announce parsing (using `thatSFguy/reticulum-specifications` verifiers as reference).
3. **Keep `LXMF` Behind a Non-Critical / Experimental Boundary**: Because `LXMF 1.3.2` remains externally unaudited, treat it as an experimental delay-tolerant side-channel for homelab/off-grid experimentation rather than replacing Iroh (`1.7`, X25519MLKEM768) or audited MLS/Noise layers in `id`.

## Primary Sources

- [`markqvist/Reticulum` Releases & `Changelog.md`](https://github.com/markqvist/Reticulum/releases) / [`Changelog.md`](https://github.com/markqvist/Reticulum/blob/master/Changelog.md) — `1.5.0`–`1.6.2` (through Dec 2, 2026): SQLite default backend, 50–80% author-reported memory reduction, 3-phase universal network stamp rollout and enforcement, `BackboneInterface` `client_limit=500`, `blocked_ips`, hop limiters, and HKDF/IFAC optimizations.
- [`lxmf 1.3.2` on PyPI (Dec 2, 2026)](https://pypi.org/project/lxmf/) — `1.0.0`–`1.3.2` release timeline, unaudited beta warning, and lack of Trusted Publishing provenance.
- [`thatSFguy/reticulum-specifications`](https://github.com/thatSFguy/reticulum-specifications) & [Spec Audit Log](https://salemdata.net/public/reticulum/README.html) — Byte-level verification against upstream Python: `LXMF 1.3` 8-element propagation-node announce change, `PN_STAMP_THROTTLE` (`300 s`), `FIELD_REACTION = 0x40`, 32-byte `transient_id`, and `RNS` transport wire verifiers.
- [`SullivanPrell/ReticulumSwift`](https://github.com/SullivanPrell/ReticulumSwift) & [`gmlewis/go-reticulum`](https://github.com/gmlewis/go-reticulum) — Polyglot ecosystem tracking `RNS 1.6.2` (Swift, Dec 20, 2026) and `LXMF 1.1.0` (Go).

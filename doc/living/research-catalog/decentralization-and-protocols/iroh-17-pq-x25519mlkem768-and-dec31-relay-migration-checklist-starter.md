# Iroh `v1.7.0` Post-Quantum (`X25519MLKEM768`) & Dec 31, 2026 Relay Migration Checklist

- **Slug**: `iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter`
- **Category**: P2P Transport & Modular Protocols
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Article**: [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- **Related Items**:
  - [RFC 10069 Multipath QUIC & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
  - [Backstitch, Subduction & Bijou64 (2026)](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
  - [Matrix `matrix-sdk-crypto` + `vodozemac` vs. OpenMLS & `p2panda-encryption` for `id`](./matrix-sdk-crypto-vodozemac-vs-openmls-and-p2panda-encryption-for-id-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Public n0 relay support for legacy **`iroh 0.35.x`** endpoints ends on **December 31, 2026** (following the September 30, 2026 sunset for `0.9x` and `1.0.0-rcX` canaries) ([Iroh 1.0 Blog](https://www.iroh.computer/blog/v1)). Any `0.35.x` client relying on n0's public relays for NAT traversal will lose fallback connectivity after that date unless upgraded to `iroh >= 1.0` or pointed at self-hosted relays.

Simultaneously, **`iroh v1.7.0`** (released December 10, 2026, paired with **`noq v1.7.0`**) enables hybrid post-quantum key exchange (**`X25519MLKEM768`**) **by default** across `iroh`, `iroh-relay`, and `iroh-dns-server` via a pure-Rust `ring` + RustCrypto `ml-kem` integration (`tls-ring-ml-kem`), removing the previous requirement to pull in `aws-lc-rs` and a C toolchain ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0), [n0-computer/iroh Releases](https://github.com/n0-computer/iroh/releases)). Upgrading directly to `v1.7.0` resolves the December 31 relay cliff, hardens against harvest-now-decrypt-later (HNDL) traffic capture, adopts **Relay Protocol v3** (`X-Iroh-Endpoint-Id`), fixes a `noq` two-packet ClientHello rejection hang (`noq#892` / `noq#943`), fixes a 0-RTT `Connection::handshake_completed()` false-positive (`#4742`), and rolls in `RUSTSEC-2026-0346..0349`, `RUSTSEC-2026-0385`, and `RUSTSEC-2026-0386`.

## 2. Architecture & Release Evolution (`0.35.x` -> `1.7.0` -> `2.0`)

Iroh establishes direct QUIC connections (`noq`) keyed by 32-byte `EndpointId`s, using HTTPS/WebSocket relays (`iroh-relay`) and pkarr DNS servers (`iroh-dns-server`) for initial hole-punching and fallback transport ([Iroh PQ Handshakes](https://www.iroh.computer/blog/iroh-post-quantum-handshakes), [iroh-relay on crates.io](https://crates.io/crates/iroh-relay)).

| Milestone         | Release Date | Key Transport, Crypto & Relay Changes                                                                                                                    | Operational Impact                                                  |
| :---------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------ |
| `0.35.x` (Legacy) | 2025         | Pre-multipath architecture; legacy `X-Iroh-NodeId` relay header                                                                                          | **Public n0 relay support ends Dec 31, 2026**                       |
| `1.0.0`           | 2026-06-15   | Decoupled core QUIC multipath (`noq`) from `iroh-blobs`/`gossip`/`docs`                                                                                  | Stable 1.x wire baseline; `0.9x`/`rcX` relays ended Sep 30, 2026    |
| `1.4.0`–`1.4.2`   | Oct–Nov 2026 | `X-Iroh-Endpoint-Id` header, LAN-only address refresh, `RUSTSEC-2026-0346..0349`, `0385`, `0386`                                                         | Mandatory security baseline; deprecates `X-Iroh-NodeId`             |
| `1.5.0`           | 2026-11-18   | `noq::SendStream::set_affinity` and path wait helpers                                                                                                    | Improved mobile Wi-Fi/cellular handoff control                      |
| `1.6.0`           | 2026-12-02   | **Relay Protocol v3** (URL-bound handshake), IPv6 `/64` pkarr rate limits, non-stalling relay queue drops                                                | Prevents single slow relay from stalling peer datagrams             |
| `1.7.0`           | 2026-12-10   | Default **`X25519MLKEM768`** (`tls-ring-ml-kem`), `noq 1.7.0` close fix, 0-RTT `handshake_completed()` fix (`#4742`), `aws-lc-rs` precedence over `ring` | Zero-extra-RTT hybrid PQ default across native and Wasm             |
| `2.0` (Planned)   | Upcoming     | Post-quantum `EndpointId` (likely 32-byte hash of Ed25519 + ML-DSA)                                                                                      | Breaking identity change only; other planned 2.0 items moved to 3.0 |

## 3. Mechanics, Protocols & State Models

### 3.1 Hybrid `X25519MLKEM768` Handshake & Backwards Compatibility

- **Dual key-share offer**: A `v1.7.0` endpoint advertises both `X25519MLKEM768` and classical `X25519` in its TLS 1.3 `ClientHello` ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)). Peers, relays, and DNS servers on `1.7.0` negotiate hybrid PQ with zero extra round trips; older `1.x` endpoints fall back to `X25519` seamlessly.
- **Multi-packet `ClientHello` & `noq 1.7.0` close fix**: Because the `X25519MLKEM768` key share adds roughly **1 KiB** in each direction, every `ClientHello` spans two UDP/QUIC packets ([Iroh PQ Handshakes](https://www.iroh.computer/blog/iroh-post-quantum-handshakes)). Earlier `noq` versions failed to emit a QUIC close frame when rejecting a two-packet `ClientHello` (e.g., on ALPN mismatch), causing clients to hang until idle timeout; `noq 1.7.0` fixes this (`noq#892`, `noq#943`).
- **Strict PQ-only enforcement**: Operators can forbid classical fallback by injecting a custom `rustls::crypto::CryptoProvider` whose `kx_groups` contains only `noq::crypto::rustls::X25519MLKEM768` (or `aws_lc_rs::kx_group::X25519MLKEM768`). This policy applies uniformly to peer, relay, and DNS TLS handshakes—any un-upgraded peer or relay will fail to connect ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).

### 3.2 Crypto Backend Feature Precedence (`tls-ring-ml-kem` vs. `tls-aws-lc-rs`)

- `tls-ring-ml-kem` is now **on by default** and implies `tls-ring` (`#4757`). Disabling default features and enabling only `tls-ring` reverts to classical `X25519`.
- **Precedence inversion in `v1.7.0`**: When both `tls-ring` and `tls-aws-lc-rs` are enabled in a workspace (e.g., via Cargo feature unification across transitive crates), `iroh`, `iroh-relay`, and `iroh-dns-server` now **prefer `aws-lc-rs` over `ring`** (`#4760`). Previously, `ring` won.

### 3.3 0-RTT Completion State & Relay Protocol v3 Auth

- **0-RTT state soundness (`#4742`)**: Prior to `v1.7.0`, `IncomingZeroRttConnection::handshake_completed()` could return `Ok` on a resumed session even if the connection dropped before handshake completion, erroneously invoking `EndpointHooks::after_handshake`. In `v1.7.0`, incomplete 0-RTT handshakes return an error and skip `after_handshake` ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).
- **Relay auth webhook & header (`X-Iroh-Endpoint-Id`)**: Self-hosted `iroh-relay` instances configured with `access.http.url` send an empty-body `POST` carrying `X-Iroh-Endpoint-Id` (and optional `Authorization: Bearer <token>`), expecting HTTP `200` with body `true`. The deprecated `X-Iroh-NodeId` header is still emitted temporarily for backwards compatibility but slated for removal ([iroh-relay on crates.io](https://crates.io/crates/iroh-relay)).

## 4. Actionable Migration Checklist & Rollout Runbook

1. **Audit `Cargo.lock` across `id`, `fleet`, `super`, and `launchpad`**:
   - Confirm zero crates resolve `iroh 0.35.x`, `0.9x`, or `1.0.0-rcX` (search `Cargo.lock` for `name = "iroh"` and `name = "iroh-relay"`).
   - Check Cargo feature unification (`cargo tree -e features -i iroh`) to verify whether any transitive crate pulls `tls-aws-lc-rs` unexpectedly.
2. **Bump workspace dependencies to `iroh = "1.7.0"` (and `noq = "1.7.0"` if directly imported)**:
   - Retain default `tls-ring-ml-kem` for pure-Rust portability across Nix, Wasm, and Android NDK unless FIPS/hardware-accelerated `aws-lc-rs` is intentionally provisioned in CI.
   - Audit all `accept_0rtt()` / `handshake_completed()` call sites to confirm error handling now accounts for failed 0-RTT handshakes.
3. **Update relay auth webhooks and Relay Protocol v3 endpoints**:
   - Switch custom relay authorization handlers from `X-Iroh-NodeId` to `X-Iroh-Endpoint-Id`.
   - Confirm `iroh-relay` and `iroh-dns-server` binaries are built from `v1.7.0` (e.g., `cargo build --profile optimized-release --package iroh-relay --features server`) with IPv6 `/64` pkarr rate limits enabled.
4. **Execute rolling relay & DNS upgrades**:
   - With multiple relays in the relay map, upgrade one relay at a time for zero downtime; with a single dedicated relay, expect a brief `< 20 s` (up to ~1 min) restart window ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).
5. **Defer strict PQ-only `CryptoProvider` until fleet-wide rollout completes**:
   - Verify via relay metrics and peer connection logs that 100% of active nodes and relays run `v1.7.0+` before stripping classical `X25519` from `kx_groups`.

## 5. Benchmarks & Performance

| Metric                                     | Classical `X25519`       | Hybrid `X25519MLKEM768` (`v1.7.0`)        | Source / Condition                                                                                                                              |
| :----------------------------------------- | :----------------------- | :---------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------- |
| Handshake payload overhead                 | Baseline (1 QUIC packet) | `+~1 KiB` each direction (2 QUIC packets) | [Iroh PQ Handshakes](https://www.iroh.computer/blog/iroh-post-quantum-handshakes), [Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0) |
| Simulated handshake latency (`100 ms` RTT) | `~107 ms`                | `~134 ms` (`+27 ms`, 0 extra RTTs)        | n0 simulation in [Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)                                                                   |
| Single dedicated relay restart window      | —                        | `< 20 s` typical, up to `~1 min` max      | [Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)                                                                                    |

## 6. Trade-Offs & Failure Modes

- **Cargo feature-unification surprise (`aws-lc-rs` precedence)**: Because `v1.7.0` switches tie-breaking from `ring` to `aws-lc-rs` when both flags are active (`#4760`), a single transitive dependency enabling `tls-aws-lc-rs` can break hermetic Nix, musl, Android NDK, or `wasm32` builds that lack a C/CMake toolchain.
- **Premature PQ-only lock-in**: Pinning `kx_groups` to `[X25519MLKEM768]` before every peer, relay, and DNS server reaches `v1.7.0` causes hard TLS handshake failures with zero fallback.
- **UDP fragmentation / middlebox sensitivity**: Splitting `ClientHello` across two ~1,200-byte QUIC packets increases sensitivity to buggy NATs or firewalls that drop out-of-order initial UDP datagrams, making relay fallback reliability during migration critical.
- **Identity vs. key-exchange scope**: `v1.7.0` mitigates HNDL confidentiality attacks on traffic, but endpoint authentication still uses classical Ed25519 until **`iroh 2.0`** introduces hashed Ed25519 + ML-DSA `EndpointId`s (whose 1.x/2.0 interop story is still undecided) ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).

## 7. Cross-Platform, Wasm & Android Implications

- **Wasm / Browser (`Super` & web clients)**: Prior to `v1.7.0`, `X25519MLKEM768` required `aws-lc-rs`, which does not compile for browser Wasm targets ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)). The new pure-Rust `tls-ring-ml-kem` backend brings hybrid PQ key exchange to Wasm without C dependencies.
- **Android (`Launchpad`)**: Pure-Rust `tls-ring-ml-kem` avoids NDK CMake/NASM fragility from `aws-lc-rs`, while `v1.4.0`'s LAN-only address updates and `v1.5.0`'s `SendStream::set_affinity` improve Wi-Fi-to-cellular multipath handoffs.
- **Nix / Hermetic Linux (`id` & `Fleet`)**: Keeping `tls-ring-ml-kem` as the single active crypto backend preserves reproducible Nix flake builds; if `aws-lc-rs` is desired on x86_64/arm64 `Fleet` relays for AES/ML-KEM throughput, isolate it to the `iroh-relay` server package rather than workspace-wide defaults.

## 8. Evidence Classification

### Verified Facts

- `iroh v1.7.0` (released December 10, 2026) enables `X25519MLKEM768` by default via `tls-ring-ml-kem` (`#4757`), prefers `aws-lc-rs` over `ring` when both features are enabled (`#4760`), updates `iroh-dns-server` (`#4765`) and `iroh-relay` (`#4760`, `#4767`), fixes `Connection::handshake_completed()` on incomplete 0-RTT sessions (`#4742`), and pairs with `noq 1.7.0`'s two-packet rejected-ClientHello close fix (`noq#892`, `noq#943`) ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0), [n0-computer/iroh Releases](https://github.com/n0-computer/iroh/releases)).
- Public n0 relay support for `0.35.x` ends **December 31, 2026** (and ended September 30, 2026 for `0.9x` / `1.0.0-rcX`) ([Iroh 1.0 Blog](https://www.iroh.computer/blog/v1)).
- `iroh-relay` auth webhooks send `X-Iroh-Endpoint-Id` (with `X-Iroh-NodeId` deprecated) and expect HTTP `200` with body `true` ([iroh-relay on crates.io](https://crates.io/crates/iroh-relay)).

### Vendor / Project Claims

- n0's simulated handshake benchmark reports `~134 ms` vs. `~107 ms` at `100 ms` RTT with zero extra round trips, and estimates single-relay restarts at `< 20 s` to `~1 min` ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).
- n0 states that `iroh 2.0` is expected soon with only the post-quantum `EndpointId` change (likely a 32-byte hash of Ed25519 + ML-DSA), with 1.x/2.0 interop still undetermined.

### Speculation & Open Design Questions

- How much real-world mobile carrier packet-loss amplification the two-packet PQ `ClientHello` introduces on congested LTE/5G links—and whether `id` should expose a telemetry counter for PQ vs. classical negotiation ratios—should be measured on `Launchpad` and `Fleet` before enabling strict PQ-only `CryptoProvider` mode.

## 9. Primary Citations

1. [iroh 1.7.0 — Post-Quantum Key Exchange by Default (Dec 10, 2026)](https://www.iroh.computer/blog/iroh-1-7-0) — `tls-ring-ml-kem`, `noq 1.7.0` close fix, `aws-lc-rs` precedence, `134 ms` vs `107 ms` simulation, 0-RTT `#4742`, relay rollout guidance, and `iroh 2.0` preview.
2. [Iroh Post-Quantum Key Exchange (May 19, 2026)](https://www.iroh.computer/blog/iroh-post-quantum-handshakes) — HNDL threat model, `~1 KiB` bidirectional overhead, TLS 1.3 / RFC 7250 rationale.
3. [n0-computer/iroh Releases](https://github.com/n0-computer/iroh/releases) — `v1.4.0`–`v1.7.0` changelogs, `RUSTSEC-2026-0346..0349` / `0385` / `0386`, `X-Iroh-Endpoint-Id`.
4. [n0-computer/iroh Issue #4747](https://github.com/n0-computer/iroh/issues/4747) — `iroh-relay` `tls-aws-lc-rs` and hybrid `X25519MLKEM768` migration context.
5. [iroh-relay on crates.io](https://crates.io/crates/iroh-relay) — Relay server build flags, `X-Iroh-Endpoint-Id` webhook contract, and in-process `test-utils` relay setup.
6. [Iroh 1.0 Blog ("Dial Keys, not IPs")](https://www.iroh.computer/blog/v1) — `0.35.x` December 31, 2026 public relay sunset and `0.9x`/`1.0.0-rcX` September 30, 2026 cutoff.

## 10. Concrete Relevance to `developing-today/code`

- **`id` (`pkgs/id/`)**: Bump `iroh` to `1.7.0` before December 31, 2026, enforce `tls-ring-ml-kem` (verifying `cargo tree -e features` prevents accidental `tls-aws-lc-rs` unification), and audit any 0-RTT handlers for `#4742`. Keep `EndpointId` abstraction decoupled from raw Ed25519 assumptions so the upcoming `iroh 2.0` hashed PQ identity migration stays isolated to transport crates.
- **`Fleet` (self-hosted relays & DNS)**: Roll `iroh-relay v1.7.0` and `iroh-dns-server v1.7.0` one node at a time across Talos/homelab nodes, switch auth webhooks to `X-Iroh-Endpoint-Id`, and keep IPv6 `/64` pkarr rate limits enabled.
- **`Launchpad` (Android)**: Rely on `tls-ring-ml-kem` to keep Android NDK cross-builds free of `aws-lc-rs` CMake overhead while benefiting from `v1.4`–`v1.7` multipath and LAN-discovery fixes.
- **`Super` & Roc**: Wasm-hosted `Super` shells gain default hybrid PQ transport without C toolchain hacks; Roc cartridge logic remains transport-agnostic above the `id` host boundary.

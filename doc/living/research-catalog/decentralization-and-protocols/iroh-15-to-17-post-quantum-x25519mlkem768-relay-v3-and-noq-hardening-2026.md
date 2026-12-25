# Iroh 1.5.0 to 1.7.0: Default `X25519MLKEM768` Post-Quantum Key Exchange, Relay Protocol v3 (`GHSA-6c8f-xpqm-ff3v`), and `noq` Hardening (Late 2026)

- **Slug**: `iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026`
- **Category**: P2P Transport, Post-Quantum Cryptography & NAT Traversal
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Verified**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Primary Upstream**: [`n0-computer/iroh`](https://github.com/n0-computer/iroh) (Apache-2.0 / MIT; latest stable **`v1.7.0`**, commit `21eba9a`, Dec 10, 2026)

## 1. Executive Summary

Between November 18 and December 10, 2026, `n0-computer/iroh` shipped three rapid minor releases—**`v1.5.0`**, **`v1.6.0`**, and **`v1.7.0`**—alongside matching **`noq 1.6.0` / `1.7.0`** upgrades ([GitHub Releases](https://github.com/n0-computer/iroh/releases), [Iroh 1.6.0 Blog](https://www.iroh.computer/blog/iroh-1-6-0), [Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)). Together they reshape `iroh`'s security posture for `id`, `fleet`, `super`, and self-hosted relays:

1. **Pure-Rust Post-Quantum Key Exchange by Default (`v1.7.0`)**: Triggered in part by the December 2, 2026 NSA/CISA/ONCD post-quantum advisory ([Iroh, the NSA and PQC](https://www.iroh.computer/blog/iroh-the-nsa-and-pqc)), `iroh v1.7.0` enables **`X25519MLKEM768`** (`RFC 10024`) by default across `iroh`, `iroh-relay`, and `iroh-dns-server` via a new pure-Rust `tls-ring-ml-kem` feature backed by `noq 1.7.0` and RustCrypto's `ml-kem` crate—removing the prior `aws-lc-rs` C-toolchain and browser/Wasm barrier.
2. **Relay Protocol v3 URL-Bound Handshake (`v1.6.0`, `GHSA-6c8f-xpqm-ff3v`)**: Closes a cross-relay challenge-response replay attack where a malicious relay could replay a client's handshake signature to another relay to kick the client off.
3. **`noq` Transport & Relay DoS Hardening (`v1.6.0`–`v1.7.0`)**: Fixes a remote listening-server crash from two forged QUIC `Initial` packets in one datagram (`GHSA-58v7-prvq-5462`), a two-packet `ClientHello` rejected-handshake hang (`noq#892`), reset-stream buffer pinning, out-of-order `read_to_end` overshoots (`quinn#2861`), 60-second timer caps, and cross-relay head-of-line stalls.
4. **Scoped `iroh 2.0` Preview**: `n0` confirmed that **`iroh 2.0`** will ship soon and contain **only** the breaking post-quantum `EndpointId` identity migration (likely a 32-byte hash of combined Ed25519 + ML-DSA keys), pushing all other planned 2.0 work to `3.0` ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)).

## 2. Release Progression (`v1.5.0` -> `v1.7.0`)

| Release      | Date (Commit)          | Core Additions & Security Fixes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Operational Impact for `id` / `fleet`                                                                                                                              |
| ------------ | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v1.5.0`** | 2026-11-18 (`ea3bbb6`) | Exposed `noq::SendStream::set_affinity` (`#4654`) + patchbay tests (`#4671`), added path wait helpers (`#4672`), preserved relay URL path prefixes (`#4617`), fixed handshake connection leaks (`#4621`), stripped proxy credentials from debug logs (`#4653`), stopped empty datagrams / unencodable packets from disconnecting recipients (`#4646`, `#4694`).                                                                                                                                                             | Enables pinning streams to preferred QUIC multipath routes (e.g., Wi-Fi vs. cellular or direct vs. relay) and stops malformed frames from dropping relay sessions. |
| **`v1.6.0`** | 2026-12-02 (`9432590`) | **Relay Protocol v3** (`GHSA-6c8f-xpqm-ff3v`, `d8673c6`), **`noq 1.6.0`** (`GHSA-58v7-prvq-5462` draining-connection crash fix, reset-stream buffer drop, `read_to_end` limit fix, 60s idle/close timer cap), non-stalling relay send queue (`send_relay_queue_full`, `3bdc1a4`), `RandomState` endpoint maps (`#4729`), `iroh-dns-server` IPv6 `/64` pkarr rate limiting (`cc3fee5`) & bounded request bodies (`57ff9b3`), QAD stream/datagram refusal (`767ca51`, `f54de0e`), non-binary WebSocket rejection (`8d528ed`). | Mandatory baseline for self-hosted `iroh-relay` and `iroh-dns-server` deployments exposed to the public internet.                                                  |
| **`v1.7.0`** | 2026-12-10 (`21eba9a`) | Default **`X25519MLKEM768`** via `tls-ring-ml-kem` (`#4757`, `#4760`, `#4765`), `aws-lc-rs` now wins over `ring` when both features are enabled, **`noq 1.7.0`** (`#4764`) fixing rejected two-packet `ClientHello` hangs (`noq#892` / PR `#943`), `IncomingZeroRttConnection::handshake_completed()` failure fix on dropped 0-RTT sessions (`#4742`), silenced per-packet full-queue warn spam (`#4767`).                                                                                                                  | Recommended target for all `id`, `fleet`, `super`, Android, Wasm, and Nix builds prior to the Dec 31, 2026 `0.35.x` relay sunset.                                  |

Sources: [`n0-computer/iroh` Releases](https://github.com/n0-computer/iroh/releases), [Iroh 1.6.0 Hardening](https://www.iroh.computer/blog/iroh-1-6-0), [Iroh 1.7.0 Post-Quantum Key Exchange by Default](https://www.iroh.computer/blog/iroh-1-7-0).

## 3. Deep Dive: Post-Quantum Key Exchange (`X25519MLKEM768`) in `v1.7.0`

### Architecture & Crypto Feature Precedence

Prior to `v1.7.0`, enabling hybrid `X25519MLKEM768` required switching to `aws-lc-rs`, which demanded a C toolchain and broke browser/Wasm builds ([Iroh Post-Quantum Handshakes](https://www.iroh.computer/blog/iroh-post-quantum-handshakes), [Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0)). In `v1.7.0`:

- **`tls-ring-ml-kem` (default)**: Replaces `tls-ring` in default features (and implies `tls-ring`). Uses `noq 1.7.0`'s pure-Rust `X25519MLKEM768` group (`ring-ml-kem` + RustCrypto `ml-kem`), working out of the box on desktop, Android, and Wasm without C compilation.
- **Classical opt-out**: Building with `default-features = false` and `tls-ring` retains classical `X25519`.
- **`tls-aws-lc-rs` precedence flip**: When both `tls-ring` and `tls-aws-lc-rs` are enabled in the Cargo feature graph, `iroh`, `iroh-relay`, and `iroh-dns-server` now select **`aws-lc-rs`** (previously `ring` won). `n0` recommends building production `iroh-relay` (`--features server,tls-aws-lc-rs`) and `iroh-dns-server` (`--features tls-aws-lc-rs`) with `aws-lc-rs` for higher throughput—fixing issue [`#4747`](https://github.com/n0-computer/iroh/issues/4747) where `iroh-relay` previously hardcoded `ring`.
- **Backwards compatibility & strict enforcement**: By default, a `v1.7.0` endpoint offers both `X25519MLKEM768` and `X25519` key shares so older peers/relays negotiate `X25519` with zero extra round trips. To **require** PQ-only handshakes, callers pass a custom `rustls::crypto::CryptoProvider` with `kx_groups: vec![noq::crypto::rustls::X25519MLKEM768]` (or `aws_lc_rs::kx_group::X25519MLKEM768`). **Caveat**: That provider governs _every_ TLS connection on the endpoint (peers, relays, and DNS servers), so enabling PQ-only before upgrading all infrastructure will fail handshakes.

### Wire & Latency Trade-Offs (Verified Measurements)

- **Packet fragmentation**: The `X25519MLKEM768` key share adds roughly **1 KiB** in each direction, causing every QUIC `ClientHello` to span **two UDP packets**.
- **Handshake latency**: In `n0`'s simulations on a **100 ms RTT** path, handshake completion rises from **~107 ms to ~134 ms** (+27 ms, zero extra round trips) ([Iroh 1.7.0 Blog](https://www.iroh.computer/blog/iroh-1-7-0), [Iroh, the NSA and PQC](https://www.iroh.computer/blog/iroh-the-nsa-and-pqc)).
- **Two-packet rejection bug fixed**: Multi-packet `ClientHello` exposed `noq#892` (fixed in `noq 1.7.0` PR `#943`), where a server rejecting a two-packet `ClientHello` (e.g., ALPN mismatch) never sent a `CONNECTION_CLOSE`, causing clients to hang until idle timeout.

## 4. Deep Dive: Relay Protocol v3 & `noq` Security Hardening (`v1.6.0`)

`v1.6.0` was driven by triaging a large volume of reports from Anthropic's OSS Scanner alongside human security reports ([Iroh 1.6.0 Blog](https://www.iroh.computer/blog/iroh-1-6-0)):

- **Relay Protocol v3 (`GHSA-6c8f-xpqm-ff3v`)**: When TLS client auth is unavailable (behind a TLS-terminating proxy or in browsers), relays use a challenge-response signature. In v1/v2, the signature was not bound to the target relay URL, allowing a malicious relay to replay it to another relay and evict the client (end-to-end encryption remained intact). Protocol v3 binds the signature to the dialed relay URL.
  - **Operator rollout**: Set `relay_urls` (defaults to `https://` from `tls.hostname`) and `min_protocol_version` on `iroh-relay`, and `min_relay_protocol_version` on client `Endpoint::builder()`. `ProtocolVersion::all` and `handshake::serverside` are deprecated in favor of `ProtocolVersion::at_least` and `handshake::serverside_url_bound`.
- **`noq` `GHSA-58v7-prvq-5462` (Remote Server Crash)**: Two forged QUIC `Initial` packets coalesced in a single datagram could close a connection on packet 1 and trigger an assertion panic while draining on packet 2. `noq 1.6.0` stops packet processing immediately once draining.
- **Memory & Timer DoS Mitigations**:
  - Reset streams now drop send buffers immediately rather than pinning memory until peer acknowledgment.
  - `read_to_end` size-limit overshoot on out-of-order stream chunks fixed (ported from `quinn#2861`).
  - Idle/close timers capped at **60 seconds** so late peer ACKs cannot stall `Endpoint::close()` or `Router::shutdown()`.
  - Full send queue on one unreachable relay drops datagrams (`send_relay_queue_full` metric) instead of stalling all other relays.
  - `iroh-dns-server` bounds request body size/duration, keys smart rate limits on forwarded client IP, and rate-limits IPv6 pkarr publishers per `/64`.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm**: Pure-Rust `tls-ring-ml-kem` unlocks `X25519MLKEM768` in Wasm builds where `aws-lc-rs` cannot compile, while Relay Protocol v3 specifically hardens browser challenge-response auth where mTLS is unavailable.
- **Android / Mobile**: `SendStream::set_affinity` (`v1.5.0`) lets mobile apps pin latency-sensitive control streams vs. bulk `iroh-blobs` transfers across multipath Wi-Fi/cellular links without C-toolchain regressions if staying on `tls-ring-ml-kem`.
- **Nix / Reproducible Builds**: Because `tls-aws-lc-rs` now overrides `tls-ring` whenever unified in a Cargo workspace, Nix flakes building `id` or `fleet` should audit feature unification (`cargo tree -e features`) so client/Android targets do not accidentally pull in `aws-lc-rs` C/CMake dependencies while server relay/DNS derivations explicitly opt into `--features tls-aws-lc-rs`.

## 6. Concrete Relevance to `developing-today/code`

- **`id` & `super` (Clients / Android / Wasm)**: Target **`iroh v1.7.0`** (`noq 1.7.0`) with default `tls-ring-ml-kem` to get browser/Android-safe PQ key exchange, `GHSA-58v7-prvq-5462` / `noq#892` fixes, and `Connection::handshake_completed()` 0-RTT safety. Audit `Cargo.toml` feature unification so `tls-aws-lc-rs` does not leak into Wasm/Android targets.
- **`fleet` & Homelab Self-Hosted Relays / DNS**: Upgrade `iroh-relay` and `iroh-dns-server` to **`v1.7.0`** compiled with `--features server,tls-aws-lc-rs` / `--features tls-aws-lc-rs`, configure `relay_urls` + `min_protocol_version` (v3), and monitor `send_relay_queue_full` metrics.
- **Forward Compatibility with `iroh 2.0`**: Because `iroh 2.0` will change `EndpointId` to a 32-byte PQ-safe identity hash (Ed25519 + ML-DSA) with uncertain 1.x/2.x wire interop, keep `id`'s identity abstraction layer decoupled from raw Ed25519 public key assumptions (`EndpointId` as opaque 32-byte identifier where possible).

## 7. Verification & Epistemic Notes

- **Verified Facts**: Release tags/commits (`v1.5.0` `ea3bbb6`, `v1.6.0` `9432590`, `v1.7.0` `21eba9a`), PR/issue numbers (`#4654`, `#4742`, `#4747`, `#4757`, `#4760`, `#4764`, `#4765`, `#4767`, `noq#892`, `quinn#2861`), advisory IDs (`GHSA-6c8f-xpqm-ff3v`, `GHSA-58v7-prvq-5462`), feature flag semantics, and `iroh 2.0` scope are verified directly from GitHub Releases and `iroh.computer` primary blog posts.
- **Vendor Benchmarks**: The `107 ms -> 134 ms` handshake figure on a 100 ms RTT path is `n0`'s published simulation measurement; real-world mobile packet-loss impact on two-packet `ClientHello` flights should be measured in `id` field telemetry.
- **Speculation / Unfinalized**: Exact `iroh 2.0` hybrid signature hash construction and 1.x/2.x interoperability guarantees are explicitly marked undecided by `n0` as of December 10, 2026.

## 8. Related Research Catalog Entries

- [Iroh 1.0–1.7 & Modular Protocols (`iroh-gossip`, `iroh-blobs`, `iroh-docs`) — Late-2026 Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- [Starter Draft: Iroh `v1.7.0` PQ (`X25519MLKEM768`) & Dec 31, 2026 Relay Migration Checklist](./iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter.md)
- [Iroh 1.4.2 Relay WebSocket Close DoS (`GHSA-9cgq-f6jg-g7w6`) & Hardening (2026)](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
- [RFC 10069 Multiple Paths for QUIC (2026): Path IDs, Per-Path PN Spaces, 96-Bit AEAD Nonces & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [noq QUIC & iroh-blobs 1.0 Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)

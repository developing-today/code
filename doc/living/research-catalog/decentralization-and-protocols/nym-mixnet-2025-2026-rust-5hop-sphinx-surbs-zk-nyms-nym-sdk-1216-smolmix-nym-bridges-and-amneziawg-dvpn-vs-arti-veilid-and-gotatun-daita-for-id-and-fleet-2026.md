# Nym Mixnet & NymVPN (2025–2026): Rust 5-Hop Sphinx/SURBs, `zk-nyms` (BLS12-381), `nym-sdk 1.21.6`/`nym-smolmix`, `nym-bridges` & AmneziaWG dVPN vs. Arti, Veilid & GotaTun/DAITA for `id` and `fleet`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Captured**: 2026-12-27
- **Primary Platforms**: `id`, `fleet`, `super`, `launchpad`, Android/Wasm
- **Status**: Living Research Reference (`Refs #20785`)

## Executive Summary

**Nym** (`nymtech/nym`, Rust monorepo at `v2026.23-jakarta`) is a decentralized, incentivized **5-hop Noise Generating Mixnet** and companion dual-mode dVPN (**NymVPN**, launched March 13, 2025; `v2026.18.1` for Android/F-Droid/desktop) designed to defend against **global passive adversaries** performing timing and volume traffic analysis—a threat model where Tor/Arti and conventional VPNs remain vulnerable ([nymtech/nym](https://github.com/nymtech/nym), [nymtech/nym-vpn-client](https://github.com/nymtech/nym-vpn-client)).

Across 2025 and 2026, Nym matured along four axes directly relevant to `developing-today/code`:

1. **5-Hop Sphinx Mixnet + SURBs + `zk-nyms`**: Source-routed fixed-size **Sphinx** packets traverse an Entry Gateway, three hourly-reconfigured Mix Node layers with per-hop Poisson delays and cover traffic, and an Exit Gateway; **Single-Use Reply Blocks (SURBs)** allow anonymous bidirectional P2P/service replies without exposing the sender's mixnet address, while **BLS12-381 `zk-nyms`** (Pointcheval-Sanders blind signatures + Pedersen commitments + NIZK proofs) unlink payment/authentication from network usage ([Nym Traffic Flow Docs](https://nymtech.net/docs/architecture/traffic-flow.html)).
2. **In-Process Rust & Wasm Embedding (`nym-sdk 1.21.6`, `Apache-2.0`)**: Rather than requiring a separate `nym-socks5-client` sidecar daemon, **`nym-smolmix`** layers a user-space `smoltcp` TCP/IP stack over Nym's IP Packet Router (IPR) exit to expose standard `tokio` streams (`rustls`, `hyper`, `tonic`), while **`mixFetch` (WASM + TypeScript)** provides browser-sandbox mixnet broadcasts ([nym-sdk on Docs.rs](https://docs.rs/nym-sdk/latest/nym_sdk/mixnet/index.html), [Zcash × Nym Implementation Guidance](https://zcash-sdk.nym.com/guidance/)).
3. **Dual-Mode Censorship Resistance (`AmneziaWG` + `nym-bridges`)**: NymVPN pairs 5-hop Mixnet Mode (for messaging/broadcasts) with 2-hop **AmneziaWG** Fast Mode (for interactive browsing), supplemented by **`nym-bridges`** (`quic_plain`, `tls_plain`, `ssh_plain` with Ed25519 certs—relicensed from GPLv3 to **`MIT OR Apache-2.0`** in Nov 2026, explicitly targeting protocol-fingerprinting resistance rather than active-probe resistance) ([nymtech/nym-bridges](https://github.com/nymtech/nym-bridges)).
4. **Field-Tested Failure Modes & Licensing Split**: Independent November 2026 Rust production testing (`nymdial` on `nym-sdk 1.21.6`) exposed real operational rough edges—including **IPR tunnel stalls** (only `16/47` exits yielded working tunnels before liveness-probe rotation), **unpinned `^1.21.6` workspace semver breakage** across ~80 sibling crates, and inactive-gateway selection in `NetworkRequesterSelector::any()` ([Nymdial Field Report](https://forum.nym.com/t/nymdial-in-process-tcp-tls-through-the-nym-mixnet-for-rust-wallets-on-nym-smolmix-plus-why-ipr-tunnels-stall-and-a-measured-fix/2775)). Licensing splits cleanly: **libraries/SDKs/bridges are `Apache-2.0`/`MIT`**, whereas **applications/binaries (`nym-node`, `nym-client`, `nym-vpn-client`) are `GPL-3.0`**.

## 1. Architecture, Cryptography & Protocol Mechanics

### 1.1 Five-Layer Stratified Mixnet & Sphinx / SURBs

Unlike Tor's 3-hop onion circuits (which forward cells immediately in FIFO order), Nym implements a **Loopix-derived stratified mixnet** composed of five layers maintained by independent staked `nym-node` operators ([Nym Architecture](https://nymtech.net/docs/architecture/traffic-flow.html)):

1. **Entry Gateway**: Authenticates `zk-nym` access credentials, acts as a store-and-forward mailbox for intermittently offline/firewalled devices, and strips the outermost **AES-GCM-256** layer.
2. **Three Stratified Mix Node Layers**: Unwrap successive **Sphinx** onion layers (headers encrypted with **AES-CTR**, payloads with the **Lioness** wide-block cipher), inject independent exponential/Poisson delays, mix packets across concurrent flows, and forward fixed-size packets alongside continuous cover traffic. Active mix nodes are selected and reassigned across layers **every hour (epoch)** using reputation/QoS and stake to resist strategic placement.
3. **Exit Gateway**: Runs an embedded **Network Requester** and **IP Packet Router (IPR)** to reach clearnet hosts, or delivers directly to an in-mixnet Service Provider (SP) for end-to-end P2P traffic.

For anonymous replies, senders attach **SURBs (Single-Use Reply Blocks)**—pre-built encrypted return headers—so a recipient or service provider can reply through the mixnet without learning the sender's Nym address or IP.

### 1.2 `zk-nyms` Anonymous Access Credentials & Post-Quantum Roadmap

- **`zk-nyms`**: Built on **Pointcheval-Sanders** signatures, **Pedersen commitments**, and **NIZK proofs** over **BLS12-381**. Validators issue blinded credential ticketbooks that clients rerandomize before presenting to gateways, achieving unlinkability between payment/account and traffic plus cryptographic double-spend protection.
- **Crypto stack & audits**: Curve25519 / Ed25519, AES-GCM-SIV / AES-CTR, ChaCha20-Poly1305, BLAKE2b / BLAKE3, Lioness, and `aws-lc-rs` + `rustls 0.23` (adopted in 2026 across `nym-network-monitor` and `nym-validator-rewarder`). Independent audits cover JP Aumasson (2021), Oak Security (2022–2023), Cryspen (2023–2024), and Cure53 (2024).
- **Post-quantum status (distinguishing fact vs. roadmap)**: NymVPN advertises post-quantum key exchange for its dVPN/tunnel layer, while replacing the classical Sphinx packet format with a lighter, post-quantum-capable format (**Outfox**) remains an active engineering roadmap item rather than a deployed mainnet default.

## 2. SDKs, Wasm/Android Support & Field-Measured Failure Modes

### 2.1 Embedding Paths

- **Native Rust (`nym-sdk 1.21.6` + `nym-smolmix 1.21.6`, `Apache-2.0`)**: Embeds an ephemeral `MixnetClient` + `IpMixStream` + `smoltcp` user-space TCP stack directly in-process, exposing a `tokio` `TcpStream` for `rustls`/`hyper`/`tonic`.
- **Hybrid Mobile / Wallet Pattern (Rust / Swift / Kotlin)**: As documented in the **Zcash × Nym** integration guide, latency-tolerant, high-sensitivity broadcasts (e.g., signing/publishing messages or transactions) route over the **5-hop Mixnet (`nym-smolmix`)**, while bulk state synchronization routes over the **2-hop AmneziaWG dVPN (`nym-smol-dvpn`)**—and on Android, NymVPN ships via both Google Play and F-Droid (`net.nymtech.nymvpn`, relying on Android's native always-on VPN killswitch) ([Zcash × Nym Guidance](https://zcash-sdk.nym.com/guidance/)).
- **Browser / Wasm (`mixFetch`)**: Runs a user-space stack in WASM + TypeScript for mixnet-only broadcasts inside the browser sandbox (no 2-hop WireGuard dVPN in browser).

### 2.2 Observed Production Failure Modes (Late 2026)

Community production testing (`nymdial` and `mixpool`, Oct–Nov 2026) documented four concrete failure modes that any `id` or `fleet` prototype must guard against ([Nymdial Report](https://forum.nym.com/t/nymdial-in-process-tcp-tls-through-the-nym-mixnet-for-rust-wallets-on-nym-smolmix-plus-why-ipr-tunnels-stall-and-a-measured-fix/2775), [Mixpool Report](https://forum.nym.com/t/mixpool-broadcast-bitcoin-transactions-through-the-nym-mixnet-cli-python-library/2640)):

1. **IPR tunnel stalls**: On stock `nym-sdk 1.21.6`, only `16/47` tested exits yielded a working IPR tunnel, and working tunnels stalled silently after seconds to ~1 minute; clients need an application-level liveness probe (e.g., 10 s idle probe) and automatic exit rotation with a strict per-exit budget.
2. **Cargo semver drift across ~80 workspace crates**: `nym-sdk 1.21.6` specifies `^1.21.6` for internal crates; a fresh `cargo add nym-sdk` pulls `1.22.x` siblings (such as `nym-client-core 1.22.1`) and fails to compile unless all 80 Nym crates are pinned to `=1.21.6`.
3. **Stale gateway discovery & broken exit IPv6**: `NetworkRequesterSelector::any()` can pick a described node absent from the current epoch's active topology, and some exits have broken IPv6 routes; production callers must filter by active-epoch exit role (`exit_ipr`, version `>= 1.30.0`) and resolve DNS via pinned DoH through the tunnel (never clearnet fallback).
4. **Economic & anonymity-set coupling**: Unlike Tor's volunteer relays, Nym's bandwidth credentials (`zk-nyms`) tie into the `NYM` token/validator economy, and anonymity degrades if a custom Service Provider has a small user crowd or long-lived single-exit sync flows.

## 3. Comparative Matrix: Nym Mixnet vs. Arti (Tor), Veilid & Mullvad GotaTun/DAITA

| Dimension                 | Nym Mixnet + NymVPN (`v2026.23` / `nym-sdk 1.21.6`)                                     | Arti (`1.4`–`2.9`, Rust Tor)                                       | Veilid (`0.5`–`0.6`)                                          | Mullvad GotaTun + DAITA / Rosenpass                                |
| ------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------- | ------------------------------------------------------------------ |
| Primary Threat Model      | **Global passive observer** (timing + volume correlation)                               | Local/ISP observer & onion-service location hiding                 | Decentralized P2P private routes + DHT without central relays | ISP/local observer + AI traffic-fingerprinting defense (DAITA)     |
| Hop Topology & Mixing     | **5-hop stratified mixnet** (per-hop Poisson delays + cover traffic) or 2-hop AmneziaWG | 3-hop (6-hop onion service) low-latency circuits, no mixing delays | Multi-hop P2P private routes over UDP/TCP/WS                  | 1- or 2-hop WireGuard (GotaTun Rust) + constant-size DAITA padding |
| Latency Profile           | High (hundreds of ms to seconds; messaging/broadcasts)                                  | Medium (interactive web/RPC)                                       | Medium (P2P RPC/messaging)                                    | Low (wire-speed interactive VPN)                                   |
| Anonymous Access / Auth   | **`zk-nyms`** (BLS12-381 blind credentials, token-backed)                               | None (free volunteer network)                                      | None (peer-contributed routing)                               | Account-number / PQ-PSK (Rosenpass)                                |
| Rust In-Process Embedding | `nym-sdk` + `nym-smolmix` (`Apache-2.0`, heavy ~80-crate tree)                          | `arti-client` (`MIT OR Apache-2.0`)                                | `veilid-core` (`MPL-2.0`)                                     | `gotatun` (`GPL-3.0`)                                              |
| Wasm & Android            | `mixFetch` (WASM) + Android APK/F-Droid (`net.nymtech.nymvpn`)                          | Android via FFI; no browser Wasm                                   | Android/iOS + Wasm (WS)                                       | Android/iOS/Desktop (no browser Wasm)                              |
| License Boundary          | **Libs `Apache-2.0`/`MIT`**; **binaries/VPN `GPL-3.0`**                                 | `MIT OR Apache-2.0`                                                | `MPL-2.0`                                                     | `GPL-3.0`                                                          |

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super`, `launchpad`)

1. **Keep `iroh` as `id`'s Primary Transport; Evaluate Nym Strictly as an Optional High-Anonymity Broadcast Overlay**: For normal local-first CRDT sync and `iroh-blobs` transfers in `id`, Nym's 5-hop mixing latency, `NYM` token/zk-nym provisioning friction, and `nym-sdk` IPR tunnel stalls make it unsuitable as a default transport. Where Nym shines is an **optional, opt-in metadata-resistant broadcast channel** (e.g., anonymous rendezvous, key-transparency witness queries, or sensitive peer announcements using **SURBs** so the responder never learns the caller's address).
2. **Adopt `nym-bridges` (`MIT OR Apache-2.0`) & Hybrid Two-Lane Pattern**: The Zcash × Nym split—routing tiny, timing-sensitive control/broadcast messages through a mixnet while pushing bulk sync over a fast tunnel—mirrors `id`'s potential **Veilid/Nym control plane + `iroh` data plane** design. Because `nym-bridges` switched to dual `MIT OR Apache-2.0` in Nov 2026, its `quic_plain`/`tls_plain` Ed25519-pinned transport framing is license-clean to study or reuse for censorship-resistant `fleet` relays.
3. **Strict GPLv3 Isolation & Cargo Pinning Gate**: If `id` or `fleet` prototypes `nym-sdk` / `nym-smolmix`, consume **only** the `Apache-2.0` library crates (never link `GPL-3.0` `nym-node` or `nym-vpn-client` code), pin the exact `=1.21.x` Nym crate set in `Cargo.lock` / Nix flake inputs to prevent `1.22.x` resolution breaks, and enforce a liveness-probe + exit-rotation wrapper with **zero clearnet DNS fallback**.

## 5. Cross-Links in `doc/living/research-catalog/decentralization-and-protocols/`

- [Arti 1.4–2.9 (2025–2026): Rust Tor, CGO, Conflux, Onion Services & Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
- [Veilid 0.5–0.6 (2025–2026): Rust Onion-Routed P2P Private Routes, DHT, `VLD1` ML-DSA & Iroh Hybrid](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
- [Mullvad GotaTun 0.1–0.10.3 & Rosenpass 0.2.3 (2025–2026): Rust Userspace WireGuard, DAITA & PQ PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
- [SimpleX Chat v6.3–v7.1.4 (2025–2026): Zero-Identifier SMP Queues, PQ Double Ratchet & Trail of Bits Audit](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)
- [Chunked OHTTP Draft-08, Cloudflare Managed OHTTP Gateway GA & Post-Quantum Privacy Pass (Dec 2026 Refresh)](./chunked-ohttp-draft08-cloudflare-managed-ohttp-gateway-ga-and-post-quantum-privacy-pass-uov-voleith-dec-2026-refresh-for-id-fleet-and-workers-2026.md)
- [Tailscale 1.90–1.104 (2025–2026): Peer Relays GA, DERP, `tsnet` & Headscale 0.30 vs. Iroh Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)

## 6. Primary Sources

1. Nym Technologies, _[`nymtech/nym` Repository, Architecture & Licensing](https://github.com/nymtech/nym)_ and _[Releases (`v2026.23-jakarta`)](https://github.com/nymtech/nym/releases)_.
2. Nym Technologies, _[`nymtech/nym-vpn-client` Repository (`GPL-3.0`)](https://github.com/nymtech/nym-vpn-client)_ and _[Releases (`v2026.18.1`)](https://github.com/nymtech/nym-vpn-client/releases)_.
3. Nym Technologies, _[`nymtech/nym-bridges` (`MIT OR Apache-2.0`)](https://github.com/nymtech/nym-bridges)_ and _[CHANGELOG](https://github.com/nymtech/nym-bridges/blob/main/CHANGELOG.md)_.
4. Nym Docs, _[Traffic Flow, Sphinx & SURBs](https://nymtech.net/docs/architecture/traffic-flow.html)_ (updated Nov 30, 2026) and _[Node Operator FAQ](https://nymtech.net/operators/faq/smoosh-faq.html)_ (Oct 21, 2026).
5. Docs.rs, _[`nym-sdk` `1.21.6` (`Apache-2.0`, Oct 27, 2026)](https://docs.rs/nym-sdk/latest/nym_sdk/mixnet/index.html)_.
6. Zcash × Nym, _[Implementation Guidance for Wallet Developers (`nym-smolmix`, `nym-smol-dvpn`, `mixFetch`)](https://zcash-sdk.nym.com/guidance/)_.
7. Nym Community Forum, _[Nymdial: In-Process TCP/TLS Through the Nym Mixnet on `nym-smolmix` & IPR Stall Analysis](https://forum.nym.com/t/nymdial-in-process-tcp-tls-through-the-nym-mixnet-for-rust-wallets-on-nym-smolmix-plus-why-ipr-tunnels-stall-and-a-measured-fix/2775)_ (Nov 9, 2026).

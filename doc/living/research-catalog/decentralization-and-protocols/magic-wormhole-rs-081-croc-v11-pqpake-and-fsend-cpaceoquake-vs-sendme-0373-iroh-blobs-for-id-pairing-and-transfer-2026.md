# Magic-Wormhole (`magic-wormhole.rs` 0.8.1 & Dilation), `croc` v11 (`pqpake`), and `fsend` (`CPaceOQUAKE`) vs. `sendme` 0.37.3 (`iroh-blobs`) for `id` Pairing & P2P Transfer (2026)

- **Slug**: `magic-wormhole-rs-081-croc-v11-pqpake-and-fsend-cpaceoquake-vs-sendme-0373-iroh-blobs-for-id-pairing-and-transfer-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`research-library-lane2-b144-v1`)
- **Status**: `completed`
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Related Catalog Articles**:
  - [OPAQUE RFC 9807 & `opaque-ke` 4.0–5.0-pre (aPAKE, ML-KEM, Wasm)](./opaque-rfc-9807-and-opaque-ke-40-to-50-pre-2025-2026-apake-sigma-i-rustsec-2026-0387-ml-kem-wasm-and-digital-locker-recovery-with-webauthn-prf-for-id-and-launchpad-2026.md)
  - [Iroh 1.5–1.7 (Post-Quantum `X25519MLKEM768`, Relay v3 & `noq`)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [Iroh-Blobs 0.10.5 (`redb` Crash Consistency & Store-from-Client)](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)
  - [Iroh Pkarr & Mainline DHT Content Discovery (Privacy & PQ Limits)](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
  - [BLAKE3 1.8.0–1.8.9 & `bao-tree` (Wasm SIMD & AVX-512 Hardening)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Iroh FFI UniFFI Bindings v1–v2 (Kotlin/Android, Swift, Node.js)](./iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md)

## 1. Executive Summary

Human-memorable peer pairing and ad-hoc P2P transfer sit on a sharp UX-versus-cryptography boundary: **PAKE-based rendezvous protocols** (`magic-wormhole`, `croc`, `fsend`) turn a short spoken or typed phrase into a mutually authenticated, end-to-end encrypted session without accounts or PKI, whereas **bearer-ticket content-addressed protocols** (`sendme` / `iroh-blobs` / `iroh-share`) trade mutual authentication and spoken-code ergonomics for 256-bit location-transparent NodeIds, QUIC NAT traversal, BLAKE3 verified streaming, and 1-to-many fanout.

By December 2026, four concrete shifts reshape how `id`, `Launchpad`, `Super`, and `Fleet` should combine these primitives:

1. **`magic-wormhole.rs` 0.8.0–0.8.1 (May 6, 2026)** migrated off `async-std` to `smol`/`async-io`, made password-entropy enforcement default, unified `TransitConnector::connect` around `TransitRole::{Leader, Follower}`, patched `RUSTSEC-2024-0436` and `RUSTSEC-2026-0097`, and explicitly removed `can_noise_crypto` because the Noise transit extension is not yet a stable wire protocol. Meanwhile, upstream Python `magic-wormhole` `0.25.0` still defaults to a 16-bit code with no mailbox rate limiting and cannot punch through NAT (relying on TCP Transit Relay when neither side accepts inbound TCP).
2. **`croc` v11 (`v11.5.2`–`v11.7.4`, Oct–Dec 2026)** added experimental hybrid post-quantum PAKE (`schollz/pqpake v0.1.0`, P-384 + ML-KEM-1024 via `--pake pq` / `--pake auto`), patched medium-severity `CVE-2026-119298` in `v11.5.2`, and routes transfers `< 128 MiB` through its TCP relay (`9009–9017`) while routing `>= 128 MiB` over Tailscale WireGuard/DERP. However, `croc`'s relay still learns code-derived room material (shrinking relay-side search space), and its `pqpake` library is unaudited research software that leaves final key confirmation to the caller.
3. **`fsend` (wire protocol 4, Dec 2026)** demonstrates a clean modern reference design for PAKE-over-QUIC: mandatory hybrid PQ PAKE (`CPaceOQUAKE`, unaudited) bound to an enforced `SecP384r1MLKEM1024` TLS 1.3 session, ~45-bit default code whose server-visible rendezvous token is daily-salted `argon2id(code)` (8 MiB), direct NAT-traversed QUIC over port 443 using 8 parallel connections for loss resilience, and per-file BLAKE3 with original-receiver-only resume.
4. **`sendme` `v0.37.3` (Dec 11, 2026)** on `iroh` + `iroh-blobs` achieves the lowest memory footprint (`20 / 19 MiB` sender/receiver) and solid single-file WAN throughput (`~90 MB/s` on 1 GiB), **but collapses to `~3 MB/s` (`38.3 s`) on a 5,000 × 20 KiB small-file tree** versus `fsend` (`95 MB/s` LAN / `45 MB/s` direct) and `magic-wormhole` (`21 MB/s`). For `id` and `Launchpad`, the winning architecture is **never** replacing `iroh` with Magic-Wormhole or `croc` for bulk sync, but using a **PAKE rendezvous step (or `magic-wormhole.rs` / CPace-style SPAKE2 over `iroh` relay) solely to exchange an ephemeral `iroh` EndpointId + session PSK/ticket** for human-friendly device pairing, while packing small-file trees (tar/car/bundle) before handing them to `iroh-blobs`.

## 2. Protocol Architecture & History

### 2.1 Magic-Wormhole (`magic-wormhole` 0.25.0 & `magic-wormhole.rs` 0.8.1)

Created by Brian Warner around the Abdalla–Pointcheval **SPAKE2** balanced PAKE, Magic-Wormhole splits transport into three layers ([Magic-Wormhole Docs](https://magic-wormhole.readthedocs.io/en/latest/welcome.html)):

- **Mailbox (Rendezvous) Server**: A lightweight WebSocket relay holding ephemeral "nameplates" (short integers like `7`) mapped to mailbox queues. Peers allocate a nameplate, append 2+ PGP-wordlist words (default 16 bits of entropy, e.g., `7-guitarist-revenge`), and exchange SPAKE2 messages through the mailbox to derive a 256-bit shared session key without revealing the password to the server.
- **Transit Record-Pipe**: After PAKE key confirmation, peers exchange network "hints" (LAN IPs, public IPs, and Transit Relay hints such as `tcp:transit.magic-wormhole.io:4001`) and race direct TCP connections against the Transit Relay in parallel. All payload frames are end-to-end encrypted with NaCl/libsodium `secretbox` using keys derived from the PAKE master key.
- **Dilation Protocol**: A newer durability and multiplexing layer ([Dilation Protocol Spec](https://magic-wormhole.readthedocs.io/en/latest/dilation-protocol.html)) designed to replace single-use Transit pipes with long-lived, auto-reconnecting, in-order subchannels (used by `fowl` to forward arbitrary TCP streams). In the Rust ecosystem, `magic-wormhole.rs` `0.8.0` (May 6, 2026) explicitly removed `TransitConnector::can_noise_crypto` noting that Noise transit crypto is not yet a stable wire protocol ([magic-wormhole.rs Releases](https://github.com/magic-wormhole/magic-wormhole.rs/releases)).

### 2.2 `croc` (`v10` → `v11.7.4`, 2026)

Zack Scholl's Go-based `croc` (`github.com/schollz/croc`) prioritizes zero-friction cross-platform CLI/browser transfers with built-in LAN multicast discovery, custom code phrases, stdin/stdout streaming, QR codes, store-and-forward, and SOCKS5 support ([schollz/croc](https://github.com/schollz/croc)).

- **Code & Rendezvous**: Default 3-word phrase from a 7,223-word list (~38 bits; `--letters` raises to ~113 bits). However, `croc`'s relay receives code-derived room material (derived from the first word/room hash), which shrinks the relay-side search space compared to zero-leakage rendezvous hashes ([fsend Comparison](https://github.com/polius/fsend/blob/main/docs/comparison.md)).
- **Hybrid Transport Split**: Source inspection of `croc v11.7.2` (`src/croc/tailcat_negotiation.go`) confirms a hard `128 MiB` threshold: transfers under `128 MiB` traverse `croc`'s TCP relay (ports `9009–9017`, four parallel TCP streams), whereas transfers `>= 128 MiB` negotiate Tailscale WireGuard with Tailscale's public DERP servers as fallback ([fsend Comparison](https://github.com/polius/fsend/blob/main/docs/comparison.md)).
- **Post-Quantum PAKE & Security Maintenance**: `croc v11` introduced `schollz/pqpake v0.1.0` (`--pake pq` or `--pake auto` using P-384 + ML-KEM-1024; `auto` falls back to classical SPAKE2 for legacy peers) and patched medium-severity `CVE-2026-119298` in `v11.5.2` (Oct 30, 2026) ([NVD CVE-2026-119298](https://nvd.nist.gov/vuln/detail/CVE-2026-119298)).

### 2.3 `fsend` (Wire Protocol 4, Dec 2026)

`fsend` (`github.com/polius/fsend`) is a newer CLI transfer tool built specifically to close the security and WAN-throughput gaps of `magic-wormhole` and `croc`:

- **Zero-Code-Leakage Rendezvous**: The server sees only daily-salted `argon2id(code)` (8 MiB memory-hard cost); no raw code word or prefix ever reaches the rendezvous server.
- **Mandatory PQ PAKE Bound to TLS 1.3**: Uses `CPaceOQUAKE` (hybrid PQ PAKE, unaudited) bound to a TLS 1.3 exporter with `SecP384r1MLKEM1024` enforced on both control and data connections (no classical downgrade fallback), plus an optional independent `--password` second factor.
- **Multi-Connection Direct QUIC on Port 443**: Punches NAT directly over UDP/443 regardless of file size and stripes transfers across **8 parallel QUIC connections** bound to the initial authenticated session to defeat single-flow packet-loss throttling.

### 2.4 `sendme` (`v0.37.3`, Dec 11, 2026) & `iroh-share`

Built by n0 (`n0-computer/sendme`) as both a standalone CLI and reference app for `iroh` + `iroh-blobs` ([n0-computer/sendme](https://github.com/n0-computer/sendme)):

- **Ticket-Based Location Transparency**: `sendme send` spins up an ephemeral `iroh` endpoint and prints a long bearer ticket containing the 256-bit NodeId, relay URL/hints, and BLAKE3 root hash. Tickets survive IP changes and support 1-to-many downloads, with QUIC hole punching and port-443 relay fallback.
- **Verified Streaming**: `iroh-blobs` streams chunks with `bao-tree` BLAKE3 verification and automatic resumable downloads.
- **Persistent DHT Sharing (`iroh-share`)**: `n0-computer/iroh-share` layers a daemon + GUI/TUI (`eframe 0.37`) over BitTorrent Mainline DHT to publish `https://<z32-hash>.blake3.net/` and mutable `pkarr.net` links, explicitly warning that it is experimental and **exposes the sharer's IP address publicly via DHT** ([n0-computer/iroh-share](https://github.com/n0-computer/iroh-share/)).

## 3. Comparative Design & Security Matrix

All behavioral facts below reflect December 2026 source audits ([fsend Comparison](https://github.com/polius/fsend/blob/main/docs/comparison.md), [magic-wormhole.rs Releases](https://github.com/magic-wormhole/magic-wormhole.rs/releases), [n0-computer/sendme](https://github.com/n0-computer/sendme)).

| Dimension                   | `magic-wormhole` (`0.25.0` / `.rs 0.8.1`)                      | `croc` (`v11.7.2`–`v11.7.4`)                                        | `fsend` (wire v4)                                          | `sendme` (`v0.37.3`)                                       |
| --------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------- |
| **Auth Model**              | Mutual SPAKE2 PAKE                                             | Mutual SPAKE2 or opt-in `pqpake`                                    | Mutual `CPaceOQUAKE` bound to TLS 1.3                      | Sender-only (bearer ticket; anyone with ticket can fetch)  |
| **Default Code Entropy**    | 16 bits (2 words; `.rs 0.8` enforces min entropy)              | ~38 bits (3 words; relay sees room hash)                            | ~45 bits (daily-salted `argon2id` to server)               | N/A (long copy-paste ticket w/ 256-bit NodeId + BLAKE3)    |
| **Online-Guess Protection** | No rate limit on public mailbox default                        | Relay-side room/attempt limits                                      | Server-enforced + Argon2id stretch                         | N/A (256-bit keyspace)                                     |
| **Post-Quantum Crypto**     | Classical only (`secretbox` + SPAKE2)                          | Experimental `--pake pq` (`P-384/ML-KEM-1024`, unaudited)           | Mandatory `SecP384r1MLKEM1024` + `CPaceOQUAKE` (unaudited) | Classical TLS (upstream `iroh 1.5+` adds `X25519MLKEM768`) |
| **NAT Traversal**           | None (TCP direct only if inbound open; else TCP relay `:4001`) | `< 128 MiB` TCP relay (`9009–9017`); `>= 128 MiB` Tailscale WG/DERP | Direct QUIC hole punch (8 flows) over port 443             | Direct QUIC hole punch + port-443 `iroh` relay fallback    |
| **Integrity & Resume**      | Whole-transfer `secretbox` pipe; no native resume              | Block/file resume (not bound to original receiver)                  | Per-file BLAKE3 + original-receiver-only resume            | `bao-tree` BLAKE3 verified streaming + resume              |
| **Fanout / Modes**          | 1-to-1; Tor native; Dilation subchannels (Python/`fowl`)       | 1-to-1; browser receiver, QR, stdin/stdout, SOCKS5                  | 1-to-1 CLI; stdin/stdout; SHA-256 manifest; Sigstore       | 1-to-many; location-transparent; embeds into Rust apps     |

## 4. Benchmarks & Performance Characteristics (Dec 2026)

Source-verified measurements from Dec 14, 2026 on an Apple M5 Pro (median of 3+ runs, end-to-end including verification, random incompressible data unless noted; [fsend Comparison](https://github.com/polius/fsend/blob/main/docs/comparison.md)):

| Workload                                | `fsend` (v4)           | `croc` (`v11.7.2`)           | `magic-wormhole` (`0.25.0` Py)    | `sendme` (`v0.37.3`)      | `LocalSend` (`v1.19.1`) |
| --------------------------------------- | ---------------------- | ---------------------------- | --------------------------------- | ------------------------- | ----------------------- |
| **1 GiB random (LAN)**                  | `0.65 s` (~1,650 MB/s) | `1.08 s` (~990 MB/s)         | `16.3 s` (~66 MB/s)               | `11.9 s` (~90 MB/s)       | `0.63 s` (~1,700 MB/s)  |
| **1 GiB random (Direct WAN)**           | `12.2 s` (~88 MB/s)    | `21.3 s` (~50 MB/s, WG)      | `16.3 s` (~66 MB/s, no NAT punch) | `11.9 s` (~90 MB/s, QUIC) | LAN only                |
| **5,000 × 20 KiB files (102 MB, LAN)**  | `1.08 s` (~95 MB/s)    | `7.19 s` (~14 MB/s)          | `4.80 s` (~21 MB/s)               | **`38.3 s` (~3 MB/s)**    | `1.61 s` (~64 MB/s)     |
| **5,000 × 20 KiB files (Direct WAN)**   | `2.29 s` (~45 MB/s)    | `7.09 s` (~14 MB/s, relayed) | `4.80 s` (~21 MB/s)               | **`38.3 s` (~3 MB/s)**    | LAN only                |
| **Peak RSS (1 GiB, sender / receiver)** | `35 / 31 MiB`          | `41 / 37 MiB`                | `72 / 71 MiB` (incl. Py 3.14)     | **`20 / 19 MiB`**         | N/A                     |

**Emulated WAN (`tc netem`, 100 Mbit/s, 30 ms RTT, 0.1% packet loss)**:

- A single loss-based flow at `0.1%` packet loss and `30 ms` RTT plateaus near `~1.7 MB/s`. `fsend` circumvents this by striping across 8 QUIC connections (`24.4 s` for 256 MiB random; `5.3 s` for 10,939 files / 139 MB) vs. `croc`'s 4 TCP relay connections (`24.7 s` for 256 MiB random; `15.1 s` for 10,939 files).

**Verified vs. Vendor/Author Claims**:

- _Verified_: Protocol behaviors, default entropy bits, `croc`'s `128 MiB` Tailscale threshold, `magic-wormhole.rs` `0.8.0` `smol` migration and Noise removal, `CVE-2026-119298` fix in `croc v11.5.2`, and the `sendme` small-file bottleneck (`~3 MB/s` on 5,000 files).
- _Author/Benchmark Caveats_: The Dec 14, 2026 benchmark table is maintained by the `fsend` author (reproducible via `scripts/bench/transfer.sh`, though loopback-shaped); both `fsend`'s `CPaceOQUAKE` and `croc`'s `schollz/pqpake v0.1.0` are explicitly **unaudited** cryptographic implementations as of December 2026.

## 5. Failure Modes & Security Pitfalls

1. **Low-Entropy / Unthrottled Mailbox Guessing**: `magic-wormhole`'s 16-bit default (1-in-65,536) relies on the expectation that users notice failed handshakes, yet the public mailbox server does not enforce strict rate limiting on 16-bit defaults. Any `id` pairing flow using PAKE **must** enforce single-attempt nameplate burn or rate-limited server-side slot invalidation plus `>= 32–45` bits of entropy (or explicit user confirmation of a SAS/emoji fingerprint).
2. **Relay Code-Prefix Leakage**: Revealing a plaintext first word or unsalted room hash to the rendezvous server (as in `croc`) turns the relay operator into a privileged attacker with a smaller brute-force space. Binding rendezvous room IDs via memory-hard hashing (e.g., `argon2id` with a time-bucket salt) or using an out-of-band nameplate separates routing from authentication.
3. **Unbound PAKE & Downgrade Attacks**: `schollz/pqpake v0.1.0` documents that a `nil` Finish error does not authenticate the peer—callers must enforce explicit key confirmation, and `--pake auto` allows silent downgrade to classical SPAKE2.
4. **Bearer-Ticket Interception (`sendme`)**: Copying a `sendme` ticket into Slack, chat, or clipboard managers grants read access to anyone who observes it because `sendme` authenticates only the sender's NodeId, not the receiver.
5. **Small-File Metadata Amplification (`iroh-blobs` / `sendme`)**: Transferring thousands of tiny files individually incurs per-blob hash/store/filesystem overhead (`~3 MB/s` vs. `~90 MB/s` single-file), plus `sendme` creates temporary `.sendme-*` staging directories in CWD.
6. **Corporate Firewall Blocking**: `magic-wormhole` (`:4001`) and `croc` (`9009–9017`) fail behind strict port-443-only egress firewalls, whereas `iroh` (`sendme`) and `fsend` operate over port 443.

## 6. Cross-Platform, Wasm & Android Implications

- **Rust Embeddability (`magic-wormhole.rs` 0.8.1)**: Switching from `async-std` to `smol`/`async-io` removes the deprecated `async-std` dependency tree, making `magic-wormhole` much cleaner to embed in Rust workspaces (though Tokio-based projects like `id` still incur a small `async-io` reactor alongside Tokio unless only the pure-crypto SPAKE2 state machine is used).
- **Wasm / Browser Reality**: `magic-wormhole.rs` `0.7.0+` compiles to Wasm (`tls` via `ring` or `native-tls` required for `wss://` mailbox connections), **but browsers cannot open raw TCP sockets for Magic-Wormhole's Transit pipe**. Browser-to-native pairing can therefore complete the WebSocket Mailbox SPAKE2 handshake in Wasm, then hand off the derived session key to **WebRTC DataChannels / WebTransport / `iroh` relay** rather than TCP Transit.
- **Android / Mobile**: `magic-wormhole` already has Android/Kotlin clients wrapping `magic-wormhole.rs` (`wormhole-app/wormhole`), and `iroh` has mature UniFFI Kotlin/Swift bindings (`iroh-ffi`). Using a single `iroh` QUIC/relay transport on Android with a lightweight PAKE pairing envelope avoids maintaining two separate mobile networking stacks.

## 7. Concrete Relevance to `id`, `Launchpad`, `Super`, `Fleet`, and `Cloudflare/Nix`

- **`id` (Human-Friendly Peer & Device Pairing)**: Today, `iroh` tickets are long, unpronounceable base32 strings that behave as bearer tokens. `id` can adopt a **two-stage PAKE-to-Iroh bootstrap**: run a short-code PAKE handshake (SPAKE2 or CPace, `>= 38–45` bits, single-shot mailbox burn over a Cloudflare Durable Object WebSocket or existing `iroh` relay) to mutually authenticate and exchange an encrypted `(EndpointId, capability/PSK, short-lived ticket)` payload, then establish the normal `iroh` QUIC connection. This gives Magic-Wormhole UX with `iroh`'s NAT traversal, port-443 compatibility, and `X25519MLKEM768` transport security.
- **`Launchpad` & `id` (Small-File Bundle Transfers)**: Because `sendme` / `iroh-blobs` drops from `90 MB/s` to `3 MB/s` on 5,000 × 20 KiB files, `Launchpad` cartridge packs, source trees, and Nix/asset bundles transferred via `iroh-blobs` should be packed into a single deterministic archive (e.g., tar/DASL CAR/squashfs) before `bao-tree` hashing, preserving single-blob `90+ MB/s` throughput and `20 MiB` RSS.
- **`Fleet` & `Super` (Operator Bootstrap & Air-Gapped Provisioning)**: A `magic-wormhole.rs` `0.8.1` or `fsend`-style single-shot PAKE command is ideal for one-time node enrollment or transferring bootstrap secrets between an operator laptop and a newly provisioned `Fleet` node without copying secrets through chat or cloud storage.
- **`Cloudflare/Nix`**: A tiny Cloudflare Worker + Durable Object can host a zero-retention, rate-limited PAKE rendezvous mailbox on port 443 (`wss://`) with single-attempt slot expiration and daily-salted `argon2id` room IDs—eliminating dependence on third-party public relays (`transit.magic-wormhole.io` or `croc`'s public relay).

## 8. Newly Queued Follow-Up Items & Starter Gaps

- **Proposed Design/Impl Issue 1 (`id` / `Cloudflare`)**: Design a PAKE-to-Iroh device pairing protocol (`SPAKE2`/`CPace` over a single-attempt rate-limited Cloudflare Durable Object WebSocket mailbox) that exchanges an encrypted `iroh` `EndpointId` + session PSK without exposing bearer tickets.
- **Proposed Design/Impl Issue 2 (`Launchpad` / `id`)**: Benchmark packed-archive (`.tar` / CAR) vs. raw multi-file collection transfer over `iroh-blobs` (`sendme` `0.37.3` baseline) on 5,000-file trees to quantify recovery from the `~3 MB/s` small-file cliff.
- **Queue Additions for Lane 2**:
  - `cpace-draft-irtf-cfrg-cpace` & `cpaceoquake` (formal CFRG CPace standardization vs. SPAKE2 / OPAQUE RFC 9807 and post-quantum PAKE security proofs).
  - `localsend-v119-v2-webrtc-signaling-and-pin-auth-vs-iroh-lan-discovery` (LAN mDNS + self-signed cert pinning threat model and WebRTC internet transfer roadmap).

## 9. Primary Sources & Citations

1. [magic-wormhole/magic-wormhole.rs Releases (`0.7.0`–`0.8.1`, May 6, 2026)](https://github.com/magic-wormhole/magic-wormhole.rs/releases)
2. [Magic-Wormhole Official Documentation (`0.25.0`, Welcome & Design)](https://magic-wormhole.readthedocs.io/en/latest/welcome.html)
3. [Magic-Wormhole — The Dilation Protocol Specification](https://magic-wormhole.readthedocs.io/en/latest/dilation-protocol.html)
4. [polius/fsend — Source-Verified Comparison & Benchmarks (`fsend`, `croc v11.7.2`, `magic-wormhole 0.25.0`, `sendme v0.37.3`, `LocalSend v1.19.1`, Dec 14, 2026)](https://github.com/polius/fsend/blob/main/docs/comparison.md)
5. [schollz/croc GitHub Repository (`v11`, `security/pqpake`)](https://github.com/schollz/croc)
6. [NIST NVD — `CVE-2026-119298` (`github.com/schollz/croc/v11`, fixed in `v11.5.2`, Oct 30, 2026)](https://nvd.nist.gov/vuln/detail/CVE-2026-119298)
7. [n0-computer/sendme GitHub Repository (`v0.37.3`, Dec 11, 2026)](https://github.com/n0-computer/sendme)
8. [n0-computer/iroh-share GitHub Repository (BitTorrent Mainline DHT, `blake3.net` / `pkarr.net`)](https://github.com/n0-computer/iroh-share/)
9. [croc Speed Test: Ten CLI File-Transfer Tools Compared (Aug 23, 2026)](https://getcroc.com/blog/croc-cli-speed-comparison)

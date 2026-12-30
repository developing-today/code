# Noise Protocol Framework, `snow` (`v0.10.3`), and Post-Quantum Noise (`PQNoise` / `NoisePQC++` / Hybrid `ML-KEM`, 2025–2026)

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [PQNoise & Hybrid `ML-KEM` Handshakes for P2P Relays & Custom Transports (Starter)](./pqnoise-ml-kem-hybrid-handshakes-for-p2p-relays-starter.md)
  - [Quinn (`quinn 0.11.12` & `quinn-proto 0.11.19`): Sans-I/O Rust QUIC](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) _(in b039)_

## 1. Executive Summary & Scope

The **Noise Protocol Framework** (Trevor Perrin) is a minimalist cryptographic handshake framework powering WireGuard (`Noise_IKpsk2`), Lightning Network (`Noise_XK`), `libp2p` (`Noise_XX`), WhatsApp, and custom P2P transports, valued for tiny state machines, zero ASN.1/X.509 certificate bloat, and fixed non-negotiable cipher suites. In Rust, **`snow` (`v0.10.3`, `no_std`, ~3.9M downloads)** remains the dominant pure-Rust implementation. Across 2025–2026, the major frontier in Noise is **Post-Quantum Cryptography (PQC)**: production RPC/P2P engines are deploying **Noise HFS (Hybrid Forward Secrecy)** combining `X25519 + ML-KEM-768` (e.g., `Noise_IKhfs+psk0_25519+MLKEM768_AESGCM_SHA256`), while academic and standards work (**PQNoise** and **IEEE QCE 2026's `NoisePQC++`**) formalized pure-KEM handshake tokens (`ekem`, `skem`) to defend against Harvest-Now-Decrypt-Later (HNDL) adversaries.

## 2. Architecture & Design Mechanics

- **Composable Handshake Patterns**: Noise composes Diffie-Hellman primitives (`e`, `s`, `ee`, `es`, `se`, `ss`) and optional Pre-Shared Keys (`psk0`–`psk3`) into named, static handshake patterns (e.g., `Noise_XX_25519_ChaChaPoly_BLAKE2s` for mutual auth without pre-known keys, or `Noise_IK` for 0-RTT encrypted payloads when the responder's static public key is already known).
- **No Cipher Negotiation (Anti-Downgrade by Design)**: Unlike TLS 1.2/1.3, Noise hashes the **exact ASCII protocol name** (including pattern, DH/KEM, cipher, and hash) into the initial chaining key (`h`). Any man-in-the-middle attempting to strip post-quantum `ML-KEM` or downgrade a cipher causes the very first AEAD authentication tag to fail immediately.
- **Hybrid Forward Secrecy (Noise HFS) & `ML-KEM-768`**: To protect classical X25519 handshakes against future quantum decryption (HNDL) without discarding classical security, Noise HFS appends a KEM exchange (`ML-KEM-768`, NIST FIPS 203) to the ephemeral handshake (`e+ekem`), mixing both the X25519 shared secret and the `ML-KEM` shared secret into the symmetric chaining key. Production implementations (such as `unum-cloud/ucall`) default to `Noise_IKhfs+psk0_25519+MLKEM768_AESGCM_SHA256`.
- **Pure-KEM PQNoise (`ekem` / `skem`) & `NoisePQC++` (Aug 2026)**: Replacing classical ECDH completely is non-trivial because KEMs are asymmetric encapsulation/decapsulation rather than commutative DH. PQNoise and `NoisePQC++` (accepted at IEEE QCE 2026, `arXiv:2608.00954v1`) define two KEM tokens—**`ekem`** (encapsulate to peer's ephemeral/target key) and **`skem`** (encapsulate to peer's static key)—transforming patterns like `XX` (`e -> e, ee, s -> s, se`) into `pqXX` where static keys are encrypted under KEM-derived secrets rather than ECDH.
- **Rust `snow` (`v0.10.3`)**: Pure-Rust, `no_std`-compatible Noise implementation supporting pluggable crypto resolvers (`ring`, RustCrypto, hardware/custom resolvers) and standard Noise patterns (`XX`, `IK`, `NK`, `KK`, `NN`, PSK modifiers, and HFS/PQ extensions via custom resolvers).

## 3. History & 2025–2026 Evolution

- **2015–2024**: Noise Revision 34 became the gold standard for non-PKI P2P/VPN transport encryption (WireGuard, libp2p, Lightning); `snow` matured as the core Rust crate.
- **2025–2026 Post-Quantum Transition**:
  - NIST FIPS 203 (`ML-KEM`) standardization accelerated adoption of hybrid `X25519 + ML-KEM-768` across Noise HFS deployments (mirroring TLS 1.3 `X25519MLKEM768`).
  - **August 2026 (`NoisePQC++`, IEEE QCE 2026, `arXiv:2608.00954v1`)**: Published a unified NIST-compliant pure-PQC and hybrid Noise architecture formalizing `ekem`/`skem` KEM pattern translations and hybrid ECDH + `ML-KEM` forward secrecy.
  - **`snow v0.10.3`**: Continues serving ~3.9M downloads in Rust (`no_std`) across `libp2p`, custom P2P protocols, and embedded/Wasm runtimes.

## 4. Design Trade-Offs & Failure Modes

| Dimension                              | Strength                                                                     | Trade-Off / Failure Mode                                                                                                                                                                                 |
| :------------------------------------- | :--------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **No X.509 / No Negotiation**          | Tiny attack surface, zero downgrade attacks, `no_std` embedded/Wasm friendly | No built-in CA hierarchy or key-discovery protocol; peers must exchange static public keys out of band or layer a PKI/DID/SPIFFE layer                                                                   |
| **Hybrid `X25519 + ML-KEM-768` (HFS)** | Immediate defense against HNDL while retaining classical X25519 security     | Larger handshake messages (~1.1–1.2 KB `ML-KEM-768` public key + ciphertext), which can exceed single-packet UDP MTU (`1,200`–`1,280 B`) or `500 B` LoRa/Reticulum MTUs, requiring framing/fragmentation |
| **Pure-KEM `pqXX` (`ekem`/`skem`)**    | Eliminates classical ECDH entirely                                           | Extra message-size overhead and less battle-tested wire interoperability across libraries than classical `Noise_XX` or TLS 1.3 `X25519MLKEM768`                                                          |
| **Transport Message Size Limit**       | Clean 65,535-byte AEAD frame bound (`65,519 B` plaintext + 16 B tag)         | Applications must implement length-prefixed framing on TCP or reliable/loss-tolerant framing on UDP; nonce reuse or counter wraparound is catastrophic if transport state is cloned                      |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - `snow v0.10.3` is a `no_std` pure-Rust Noise Protocol Framework crate with ~3.9M downloads ([Lib.rs Cryptography](https://lib.rs/cryptography)).
  - `NoisePQC++` (accepted at IEEE QCE 2026, `arXiv:2608.00954v1`, Aug 2, 2026) documents `ekem`/`skem` KEM tokens, `pqXX` pattern derivation, and hybrid ECDH + `ML-KEM` forward secrecy ([NoisePQC++ Paper](https://arxiv.org/html/2608.00954v1)).
  - Production hybrid Noise HFS (`Noise_IKhfs+psk0_25519+MLKEM768_AESGCM_SHA256`) with transcript-hashed anti-downgrade is verified in [`unum-cloud/ucall`](https://github.com/unum-cloud/ucall/blob/main/README.md).
- **Speculation / Open Questions**:
  - Whether Noise Revision 35 will formally standardize `ML-KEM-768` HFS naming strings across all language implementations or remain convention-driven across `snow`, `NoisePQC++`, and WireGuard derivatives.

## 6. Cross-Platform, Wasm & Android Implications

- **Wasm & Embedded (`no_std`)**: `snow`'s `no_std` design makes Noise ideal for browser Wasm (e.g., end-to-end encrypted WebSocket/WebRTC data channels), Cloudflare Workers, Android (`UniFFI`/Rust), and microcontrollers (ESP32 homelab nodes) where full TLS/X.509 stacks are heavy or awkward.
- **MTU Awareness on Mobile/Mesh**: When enabling `ML-KEM-768` HFS over UDP or constrained links, ensure the framing layer supports multi-packet handshake messages (>1,200 bytes).

## 7. Relevance to `developing-today/code` (`id`, `Fleet`, Homelab ESP32/Mesh)

- **Custom E2EE Channels Over Untrusted Relays (`id` / Cloudflare)**: When tunneling `id` sync frames over WebSockets or Cloudflare Durable Objects where TLS terminates at the CDN edge, layering **`Noise_XX`** (or **`Noise_IKhfs` with `X25519+MLKEM768`**) via `snow` gives true end-to-end peer-authenticated encryption with zero X.509 PKI overhead.
- **Homelab Embedded Control (`ESP32` / `Fleet`)**: `snow`'s `no_std` footprint fits bare-metal `Fleet` watchdogs and homelab ESP32 ATX power-control nodes far better than full TLS stacks, while `psk0` adds cheap symmetric post-quantum defense-in-depth on constrained MCUs.

## 8. Primary Citations

1. [`NoisePQC++`: A Unified NIST-Compliant PQC and Hybrid Noise Framework (IEEE QCE 2026, `arXiv:2608.00954v1`, Aug 2026)](https://arxiv.org/html/2608.00954v1)
2. [Lib.rs — `snow v0.10.3` Pure-Rust `no_std` Noise Protocol Crate](https://lib.rs/cryptography)
3. [UCall — Production Hybrid `Noise_IKhfs+psk0_25519+MLKEM768` Implementation](https://github.com/unum-cloud/ucall/blob/main/README.md)

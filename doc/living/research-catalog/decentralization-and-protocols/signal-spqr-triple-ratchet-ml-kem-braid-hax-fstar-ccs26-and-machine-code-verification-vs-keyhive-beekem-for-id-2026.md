# Signal SPQR (Sparse Post-Quantum Ratchet / Triple Ratchet), `ML-KEM Braid`, `hax`/F\* (ACM CCS 2026), and Machine-Code Verification vs. Keyhive/BeeKEM for `id`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Signal — "Signal Protocol and Post-Quantum Ratchets" (Oct 2, 2025)](https://signal.org/blog/spqr/)
  - [PQShield — "Diving into Signal's New Post-Quantum Protocol" (Oct 2, 2025)](https://pqshield.com/diving-into-signals-new-pq-protocol/)
  - [Quarkslab — "Triple Threat: Signal's Ratchet Goes Post-Quantum" (Oct 7, 2025)](https://blog.quarkslab.com/triple-threat-signals-ratchet-goes-post-quantum.html) and [State of Post-Quantum Cryptography Implementations (Oct 22, 2026)](https://blog.quarkslab.com/state-of-post-quantum-cryptography-implementations.html)
  - [CE Labs — "From Design to Code: Formally Analyzing Signal's Post-Quantum Ratchet" (ACM CCS 2026, Nov 12, 2026)](https://celabs.eu/blog/spqr-ccs26/)
  - [Google DeepMind — "Formally Verifying Signal's Security at the Machine-Code Level" (arXiv:2612.26424, Dec 17, 2026)](https://arxiv.org/html/2612.26424) and [Project Page](https://google-deepmind.github.io/code-verification/)

## 1. Executive Framing: Why Continuous Post-Quantum Ratcheting Matters for `id`

Transport-layer post-quantum handshakes (`X25519MLKEM768` in Iroh 1.5–1.7 and `dimpl` DTLS 1.3) and Signal's earlier **PQXDH** handshake (2023) defeat "harvest now, decrypt later" against **initial key establishment**. However, once an asynchronous messaging or local-first sync session is running, a classical Diffie-Hellman ratchet cannot heal from state compromise against a quantum adversary: observing the DH public keys on the wire lets a quantum attacker recover every future chain key.

To close that gap, Signal deployed the **Sparse Post-Quantum Ratchet (SPQR)** in October 2025 alongside the classical Double Ratchet, forming the **Triple Ratchet**—and in November–December 2026, SPQR became the most thoroughly machine-verified post-quantum protocol in production Rust (`hax`/F\*/ProVerif at ACM CCS 2026, followed by DeepMind's Lean ARM machine-code verification of `libsignal`).

## 2. Protocol Architecture: `ML-KEM Braid` & Triple Ratchet

### 2.1 Why ML-KEM Cannot Drop Directly Into Double Ratchet

Standardized NIST **ML-KEM-768** (FIPS 203) is a Key Encapsulation Mechanism (KEM), not a non-interactive Diffie-Hellman key exchange, and its public keys and ciphertexts are **over an order of magnitude larger** than Curve25519's 32-byte keys. Attaching a fresh ML-KEM encapsulation key or ciphertext to every small chat or CRDT sync frame would blow up bandwidth and MTU budgets.

### 2.2 How `ML-KEM Braid` Solves Size, Loss, and Reordering

At SPQR's core is **`ML-KEM Braid`**, a Sparse Continuous Key Agreement (SCKA) protocol built on the formally verified **`libcrux-ml-kem`** Rust implementation:

1. **Alternating Streaming Rounds**: Alice streams chunks of a fresh ML-KEM encapsulation key (`EK`) opportunistically across outgoing messages; once Bob reconstructs `EK`, he computes `(CT, K) = KEM.Encaps(EK)` and streams chunks of `CT` back until Alice reconstructs `CT`, recovers `K`, and starts the next epoch.
2. **Galois-Field Erasure Coding**: Chunks are encoded with **erasure codes** over Galois fields so dropped, delayed, or out-of-order messages never stall key agreement—a peer advances the epoch as soon as enough chunks arrive.
3. **Seed + Hash Optimization**: Leveraging ML-KEM's internal structure, the sender can transmit the seed and hash portion of `EK` early to reduce effective round-trip overhead without introducing new vulnerabilities.
4. **Triple Ratchet Mixing & Downgrade-Safe Fallback**: PQXDH derives three separate HKDF outputs (`root`, `chain`, and `SPQR` keys). Every message key mixes the classical symmetric ratchet, the classical DH ratchet, and the current SPQR ML-KEM-768 epoch secret. If a peer does not speak SPQR, the sender observes the absence of SPQR header data and falls back cleanly while preserving full Double Ratchet guarantees.

### 2.3 Trade-Offs & Future Optimizations

- **Slower PQ Post-Compromise Security (PCS) Rate**: Because reconstructing `EK` and `CT` spans multiple messages (hence _Sparse_), post-quantum PCS heals across several exchanges rather than every single turn. Classical PCS remains identical to Double Ratchet.
- **Katana Research Direction (PQShield)**: PQShield noted an orthogonal ratcheting-KEM construction (**Katana**) that saves **~40%** in combined public-key + ciphertext size over ML-KEM-768, enabling faster PQ PCS if standardized in the future; Signal deliberately chose standardized IND-CCA ML-KEM over faster ad-hoc schemes.

## 3. Late-2026 Formal Verification Milestones (ACM CCS 2026 & Dec 2026)

| Verification Effort                              | Date & Venue                                                                          | Scope & Toolchain                                                                                                                                    | Verified Findings & Open Gaps                                                                                                                                                                                                                                                                                                                                 |
| :----------------------------------------------- | :------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Verification-Constrained Rust (`spqr` crate)** | Nov 12, 2026 (ACM CCS 2026, CE Labs / Cryspen)                                        | **ProVerif** (symbolic design + code-extracted models) + **`hax` → F\*** on Signal's public `SparsePostQuantumRatchet` Rust crate; proofs run in CI. | Proved panic, integer-overflow, and OOB freedom plus functional correctness of Galois-field erasure-code arithmetic; caught missing boundary input checks and an early state-machine bug where the epoch counter advanced too early. **Open**: no computational reduction proof yet for `ML-KEM Braid` SCKA, and only parts of the `spqr` crate are verified. |
| **ARM Machine-Code Verification of `libsignal`** | Dec 17, 2026 ([arXiv:2612.26424](https://arxiv.org/html/2612.26424), Google DeepMind) | Compiled Rust `libsignal` to **ARM machine code** and proved security properties in **Lean** across full PQXDH + Triple Ratchet composition.         | Proved Triple Ratchet is no weaker than Double Ratchet even if an attacker chooses SPQR keys; validated against **46 realistic bugs** modeled on 15 `libsignal` vulnerabilities fixed in 2024–2026.                                                                                                                                                           |

## 4. Comparison: Signal SPQR vs. Keyhive / BeeKEM & Transport PQ for `id`

| Dimension                         | Transport PQ (`Iroh 1.7` / `dimpl` `X25519MLKEM768`)    | Signal SPQR / Triple Ratchet (`ML-KEM Braid`)                           | Ink & Switch Keyhive / BeeKEM (CGKA)                                                                      |
| :-------------------------------- | :------------------------------------------------------ | :---------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **Topology**                      | Live point-to-point QUIC / DTLS transport sessions      | Asynchronous 1:1 messaging (store-and-forward / offline peers)          | Multi-device & multi-user local-first CRDT groups (concurrent offline edits)                              |
| **PQ Forward Secrecy & PCS**      | Ephemeral handshake only (no store-and-forward ratchet) | Continuous PQ FS + sparse PQ PCS across offline messages                | Group key agreement (CGKA) with concurrent epochs & causal graph merges; PQ KEM extensions still maturing |
| **Loss / Out-of-Order Tolerance** | Handled by QUIC / DTLS retransmission                   | Native via Galois-field erasure-coded chunk streaming                   | Native via causal DAG / Automerge / Subduction sync                                                       |
| **Rust / Wasm / Android Fit**     | Pure Rust (`noq` / `dimpl`), runs on Android & Wasm     | Rust (`libcrux-ml-kem`, `spqr` crate); clean `no_std`/Wasm/Android path | Pure Rust (`keyhive` / Automerge Repo 3.0); targets `id` shared documents                                 |

## 5. Concrete Relevance & Recommendations for `id`, `Super`, and `Fleet`

1. **Keep Keyhive/BeeKEM for Multi-Writer CRDT Groups, Consider SPQR Pattern for `id` 1:1 Async DMs & Device-to-Device Control Streams**: Keyhive/BeeKEM solves concurrent multi-member group key rotation and capability-based access control for shared Automerge docs, whereas SPQR's **erasure-coded chunked ML-KEM streaming** is the gold-standard pattern if `id` adds high-assurance 1:1 asynchronous messaging or store-and-forward relay envelopes over untrusted relays (like Iroh relays or Chatmail).
2. **Adopt `libcrux-ml-kem` as Our Verified PQ Primitive**: Both Signal SPQR and broader 2026 Rust PQC audits highlight **`libcrux`** as the formally verified ML-KEM reference in Rust—worth evaluating alongside `aws-lc-rs` / `ml-kem` for `id`'s Wasm and Android builds where C/assembly toolchains add friction.
3. **Adopt Verification-Constrained CI (`hax` / F\* or ProVerif) for Protocol State Machines**: Signal's experience—catching an early epoch-counter bug and missing boundary checks by extracting ProVerif/F\* models directly from Rust in CI—is a high-leverage model for `id`'s capability/key-rotation state machines.

## 6. Related Catalog Notes

- [Iroh 1.5 to 1.7: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Pure-Rust Sans-I/O DTLS 1.2/1.3 (`dimpl`) with `X25519MLKEM768` for `str0m`, `id`, and `ROC Arcade`](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md)
- [Ink & Switch BeeKEM, Keyhive, and LivelyMerge Local-First](./ink-and-switch-beekem-keyhive-and-livelymerge-local-first-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, PADME Zeroization, Subduction, and Iroh 1.0](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [E2EE Local-First Group Key Rotation: CoValues vs. Keyhive (Starter)](./e2ee-local-first-group-key-rotation-covalues-vs-keyhive-starter.md)
- [Delta Chat v2.248–v2.691, Chatmail Relays, and Webxdc Sandboxed P2P Mini-Apps over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)

# Keyhive Lab Note #09 (`Quantum of Solace`, Dec 2026): Hybrid Post-Quantum `MLDSA65-ECDSA-P384-SHA512` & `MLKEM768-ECDH-P384-SHA3-256`, KEM-Based BeeKEM, Payload Amortization, and WebCrypto Offload for `id`

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b235-v1`)
- **Epic:** `Refs #20785`
- **Snapshot Date:** 2027-01-01
- **Status:** Lab note / proof-of-concept (`pq` branch, not yet formal release). Keyhive plans to land PQ support in early 2027 after academic cryptographer review and red-team audit, ahead of 1.0 GA.

## Related Catalog Entries

- [`keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md`](./keyhive-06-keyline-causal-encryption-canonical-codec-app-public-pattern-and-beekem-benchmarks-2026.md)
- [`keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md`](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md)
- [`automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md`](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [`blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md`](./blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md)
- [`backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md`](./backstitch-automerge-godot-collab-and-subduction-bijou64-2026.md)
- [`trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md`](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)

## Executive Summary

On December 9, 2026, Ink & Switch published **Keyhive Lab Note #09 (`Quantum of Solace`)** ([`inkandswitch.com/keyhive/notebook/09/`](https://www.inkandswitch.com/keyhive/notebook/09/)) detailing a hybrid post-quantum (PQ) transition plan following the **NSA's December 2, 2026 advisory** recommending accelerated migration off `EdDSA`, `P-256`, and Curve25519 (`X25519`/`Ed25519`). Because local-first CRDTs retain metadata forever and store long-lived ciphertext offline, Keyhive treats both **encryption** and **unrotatable signatures** as exposed to harvest-now-decrypt-later (HNDL) threats—selecting **NIST Category 3 hybrid suites** (`RFC 10073` `MLDSA65-ECDSA-P384-SHA512` and `MLKEM768-ECDH-P384-SHA3-256`) while keeping `XChaCha20-Poly1305` and `BLAKE3` unchanged.

The note provides concrete size/latency measurements for Wasm vs. Chromium WebCrypto, documents the **child-seal** change required to port BeeKEM from a NIKE (`X25519`) to a KEM (`ML-KEM-768`), shows how **MMR batch signatures + `bijou64`/Hexane identifier tables** cut 1,000-identity / 2,000-delegation overhead from `19.1 MB` down to **`2.78 MB` (15%)**, and explicitly rejects runtime **cryptographic agility** in favor of **versioned protocol IDs**.

## Cipher Suite Shift & Rationale

| Layer                        | Before               | Proposed Hybrid PQ (`pq` branch) | Notes                                                                                           |
| ---------------------------- | -------------------- | -------------------------------- | ----------------------------------------------------------------------------------------------- |
| Identities & signatures      | `Ed25519`            | `MLDSA65-ECDSA-P384-SHA512`      | `RFC 10073` composite (`P-384` variant instead of RFC default `P-256` per Dec 2, 2026 advisory) |
| Group key agreement (BeeKEM) | `X25519` (NIKE)      | `MLKEM768-ECDH-P384-SHA3-256`    | Moves from DH NIKE to KEM; avoids `X-Wing` because `X-Wing` pairs with `X25519`                 |
| Symmetric encryption         | `XChaCha20-Poly1305` | `XChaCha20-Poly1305`             | Unchanged; unaffected by advisory / quantum threat                                              |
| Hashing                      | `BLAKE3`             | `BLAKE3`                         | Unchanged; retained for incremental verification & Wasm speed                                   |

- **Why Category 3 (`65`/`768`):** Roughly equivalent to AES-192, matching the smallest ML-DSA composite paired with `P-384` in `RFC 10073` (no `ML-DSA-44 + P-384` composite exists). CNSA 2.0 (`ML-DSA-87` / `ML-KEM-1024`) was deemed unnecessarily expensive given that a structural break affects all lattice parameter sizes equally and `P-384` guards against that failure mode.
- **Defense in depth:** Sync servers hold only `Relay` authority (store-and-forward ciphertext to authenticated principals proving at least `Relay` power) and already terminate TLS with Caddy's default `X25519MLKEM768` (since Caddy `2.10`).
- **Accelerated timeline context (reported in Lab Note #09):** NIST IR 8547 (Oct 27, 2026) deprecated classical algorithms after 2030, whereas industry targets shifted toward 2027 after Dec 2, 2026 (Cloudflare pulling full PQ target from 2029 to 2027; Chrome deprecating P-256 CA roots starting March 15, 2027; macOS OpenSSH `10.5p1` still predating default PQ keys).

## BeeKEM: Moving from NIKE (`X25519`) to KEM (`ML-KEM-768`)

PQ non-interactive key exchanges (`CSIDH`, `SWOOSH`, `MIKE`) remain young, large, slow, or unstandardized, so BeeKEM moves directly to a KEM:

1. **DH (NIKE):** Alice combines `a` with Bob's `B` to derive `k`, locks new parent secret `p` under `k`, sends the box. Later, Alice can recompute `k` from `(a, B)` and reopen the same box.
2. **KEM:** Alice encapsulates to Bob's public key `B`, producing fresh `(k, ct)`. Because re-encapsulating yields a _different_ `k`, Alice **cannot** recompute `k` later. She must therefore encrypt a second copy of `p` under a key derived from her own secret `a` (**the child seal**) and send both the box and capsule `ct` to Bob.
3. **Tree shape preserved:** The tree topology stays identical, while update steps and message counts grow modestly. **Relays do not perform BeeKEM operations**, sparing high-throughput relay nodes from this CPU cost.

## Payload Size & Runtime Cost Measurements (Lab Note #09)

| Artifact                    | Classical    | Hybrid PQ (`ML-DSA-65`/`ML-KEM-768` + `P-384`) | Growth                                    |
| --------------------------- | ------------ | ---------------------------------------------- | ----------------------------------------- |
| Identity (verifying key)    | `32 bytes`   | `~2 KB`                                        | ~64×                                      |
| Signature                   | `64 bytes`   | `~3.4 KB`                                      | ~53×                                      |
| Prekey / BeeKEM node key    | `32 bytes`   | `~1.3 KB`                                      | ~41×                                      |
| BeeKEM update (256 members) | `~2.3 KB`    | `~30 KB`                                       | ~13× (`P-384` adds only ~7% over pure PQ) |
| Signed Keyline delegation   | `~170 bytes` | `~9.6 KB`                                      | > 50×                                     |

- **Where the CPU cost lives:** Most byte overhead comes from lattices, while most **time** overhead comes from `P-384` (1.5× operand width + Chromium lacks hand-tuned P-384 paths equivalent to P-256). A 256-member hybrid BeeKEM update takes **2–5× longer** than pure PQ (~**8–12 ms** natively), triggered only on membership/key changes rather than per-edit.
- **WebCrypto performance flip:**
  - `Ed25519` signing: `25 µs` WebCrypto vs `23 µs` Wasm (boundary-crossing cost erased WebCrypto advantage).
  - Hybrid PQ verification: **`368 µs` in Chromium WebCrypto vs `2,155 µs` in Wasm** (~5.86× faster in WebCrypto!).
- **Browser non-extractable key constraint:** Keyhive plans to store both halves as **non-extractable WebCrypto keys** so XSS cannot exfiltrate identities. As of Dec 9, 2026: Chrome supports ML-DSA in WebCrypto, Safari signaled intent, and Firefox remained neutral with an open bug. Browsers without WebCrypto ML-DSA would not be supported under this plan.

## Amortizing Permanent CRDT Metadata

Because append-only CRDTs retain membership/delegation history indefinitely (CALM theorem monotonicity), Lab Note #09 layers two edge-only optimizations:

1. **Batch signatures via MMR / binary Merkle tree:** Append certificates as leaves and sign the root/peaks once (same shape as a transparency log, cf. [Trillian Tessera](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)). A 1,000-certificate batch replaces a `3.4 KB` signature with ~10 × 32-byte hashes (`320 bytes`, **~91% savings**). Note: this only pays off for large PQ signatures (for 64-byte Ed25519, `O(log n)` proofs quickly exceed the signature itself).
2. **Edge-only `bijou64` identifier tables (via Hexane):** Keep full 2 KB identifiers inside Keyhive's core, but deduplicate them into a per-bundle table indexed by compact `bijou64` integers on disk/wire.

Combined effect modeled in Lab Note #09 (**1,000 identities, 2,000 delegations & revocations**):

| Strategy                                | Estimated Total Size | Share of Naive |
| --------------------------------------- | -------------------- | -------------- |
| Naive per-certificate keys + sigs       | `19.1 MB`            | `100%`         |
| Batch signatures only                   | `13.0 MB`            | `68%`          |
| Identifier table only                   | `8.90 MB`            | `47%`          |
| **Identifier table + batch signatures** | **`2.78 MB`**        | **`15%`**      |

## Versioned Protocol IDs vs. Cryptographic Agility

Keyhive explicitly **rejects runtime cryptographic agility** (citing TLS FREAK/Logjam downgrades and JWT `alg` confusion). Instead, each **versioned protocol ID maps to exactly one cipher suite** (including fixed hybrids, which are not agility because both halves are always required). Swapping primitives later requires rolling a new protocol ID—just like WireGuard.

## Relevance to `developing-today/code` (`id`, `fleet`, `super`, Wasm/Android)

- **Browser/Wasm `id` architecture:** Offload hybrid PQ verification/signing to **WebCrypto non-extractable keys** rather than compiling ML-DSA/P-384 into `id`'s Wasm bundle (~5.9× speedup in Chromium + XSS key-exfiltration resistance). Track Safari and Firefox WebCrypto ML-DSA landing status before hard-requiring it on all `id` web peers.
- **No runtime agility in `id` protocols:** Mirror Keyhive's **one protocol ID → one cipher suite** rule in `id` capability/delegation envelopes and sync headers rather than embedding mutable `alg` tags.
- **Storage amortization for long-lived `id` ACL logs:** Pair `bijou64` edge tables with MMR/Merkle batch signatures before enabling PQ-signed capability chains at scale—cutting permanent ACL storage by ~85% without altering core verification logic.
- **Relay decoupling:** Keep `fleet` / `id` relays strictly blind to BeeKEM tree operations (forwarding authenticated ciphertext only) so relay memory/CPU stays decoupled from PQ group-key rotations.
- **Fact vs. draft distinction:** All measurements, browser statuses, and algorithm choices reflect the Dec 9, 2026 exploratory lab note and `pq` PoC branch; formal academic/red-team review and migration tooling for existing Ed25519 documents remain open for early 2027.

## Primary Sources

- [Keyhive Lab Note #09 — `Quantum of Solace` (Dec 9, 2026)](https://www.inkandswitch.com/keyhive/notebook/09/)
- [This Month in Automerge: December '26 (Dec 9, 2026)](https://automerge.org/blog/2026-december/)
- [Keyhive Lab Note #07 — Certflow Diagrams (Oct 31, 2026)](https://www.inkandswitch.com/keyhive/notebook/07/)

# Verkle Trees (`EIP-6800`) vs. Partitioned Binary Trees (`EIP-8297` & `EIP-8347`, Dec 2026): Post-Quantum Hash-Based Stateless Proofs, `BLAKE3` Reference Trees, and Live State Migration for `id` and `Fleet`

- **Category**: Decentralization & Protocols — Authenticated Data Structures, Post-Quantum State Commitments & Stateless Verification
- **Status**: Living Research Note (`research-library-lane2`, `Refs #20785`)
- **Last Verified**: 2026-12-28
- **Primary Sources**:
  - [Ethereum Roadmap: Verkle Trees & Pivot to Partitioned Binary Trees](https://ethereum.org/roadmap/verkle-trees/) (Updated Nov 20 / Dec 22, 2026)
  - [EIP-8297: Partitioned Binary Tree — Ethereum Magicians](https://ethereum-magicians.org/t/eip-8297-partitioned-binary-tree/28776) (Created June 11–12, 2026)
  - [Migrating Ethereum's State Live, in an Afternoon (`EIP-8347` Devnet Report)](https://ethresear.ch/t/migrating-ethereums-state-live-in-an-afternoon-on-half-the-recommended-hardware/26447) (December 16, 2026)
  - [`ethereum-org-website#19891`: State Tree Content Update (`EIP-7864` -> `EIP-8297`)](https://github.com/ethereum/ethereum-org-website/issues/19891) (November 24, 2026)
  - [Observatorio Blockchain: Dec 17, 2026 PBT Devnet Memory & Disk Trade-Offs](https://observatorioblockchain.com/en/ethereum/ethereum-state-migration-nodos/)
  - [COSIC Seminar: Applied Cryptography for Privacy in Ethereum](https://privreads.ethereum.foundation/presentations/cosic-applied-crypto/cosic-applied-crypto.pdf)

## Executive Summary

By late 2026, decentralized state-commitment research converged on a decisive architectural shift: **elliptic-curve vector commitment trees (Verkle trees, `EIP-6800`) were formally set aside as stagnant in favor of hash-based Partitioned Binary Trees (`EIP-8297`, building on `EIP-7864`)** ([Ethereum Roadmap](https://ethereum.org/roadmap/verkle-trees/), [`ethereum-org-website#19891`](https://github.com/ethereum/ethereum-org-website/issues/19891)). While Verkle trees solved hexary Merkle Patricia Trie (MPT) witness bloat (~200 bytes/account vs. ~3 kB for MPT; ~150 kB vs. ~3.5 MB for 1,000 leaves), two structural forces reversed the trade-off:

1. **Post-quantum security**: Verkle trees rely on elliptic-curve Pedersen commitments, which are vulnerable to cryptographically relevant quantum computers and would require a second state-tree migration later. Binary trees depend solely on collision-resistant hash functions (with **`BLAKE3`** used in the `EIP-8297` reference implementation to minimize client friction while the final hash choice remains open).
2. **Proving-system & encoding economics**: Advances in hash-based ZK proving systems reduced the need for elliptic-curve multiproofs, and binary trees already eliminate 14 of the 15 sibling hashes per level required by a 16-way MPT while dropping RLP serialization overhead.

In December 2026, researchers published results from a 9-node, 4-client (`Geth`, `Besu`, `Nethermind`, `Erigon`) mainnet-derived devnet (`glamsterdam-pbt-1`, Oct 22–30, 2026) validating **`EIP-8347` live offline state migration** via Block-Level Access Lists (`EIP-7928`): nodes rebuilt the binary tree and caught up to head in **3–6 hours** without halting block production, achieving zero root divergence across **1,128 sampled block heights**—while exposing real-world operational costs (**196–684 GiB extra disk** during dual-tree maintenance and post-activation Geth OOM kills) ([`EIP-8347` Devnet Report](https://ethresear.ch/t/migrating-ethereums-state-live-in-an-afternoon-on-half-the-recommended-hardware/26447), [Observatorio Blockchain](https://observatorioblockchain.com/en/ethereum/ethereum-state-migration-nodos/)).

For `developing-today/code` (`id`, `Fleet`, `Launchpad`, and local-first/P2P sync), this is an important validation of our existing cryptographic direction: **pure hash-based binary trees (`BLAKE3` / `Bao`) beat algebraic vector commitments** on post-quantum longevity, implementation simplicity, and Wasm/mobile performance, and `EIP-8347`'s anchor-snapshot + access-list-replay pattern is a clean blueprint for zero-downtime authenticated-index migrations.

## Architecture Evolution: Hexary MPT -> Verkle (`EIP-6800`) -> Partitioned Binary Tree (`EIP-8297`)

| Dimension                            | Hexary MPT (Current Baseline)                               | Verkle Tree (`EIP-6800`, Stagnant)                                               | Partitioned Binary Tree (`EIP-8297`, Draft Jun 2026)                                                                           |
| :----------------------------------- | :---------------------------------------------------------- | :------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- |
| **Branching Factor**                 | 16 children/node (~7 levels)                                | 256 children/node (~4 levels; 31-byte stem + 1-byte suffix)                      | 2 children/node; leaves grouped in 256-entry locality buckets                                                                  |
| **Commitment Primitive**             | Keccak-256 + RLP encoding                                   | Elliptic-curve Pedersen commitments + multiproofs                                | Hash-only (**BLAKE3** reference; final hash open), no RLP                                                                      |
| **Post-Quantum Posture**             | Hash-based (quantum-resistant)                              | **Quantum-vulnerable** (discrete log on elliptic curves)                         | **Post-quantum resilient** (hash-only)                                                                                         |
| **Witness / Proof Overhead**         | ~3 kB/account; ~3.5 MB for 1,000 leaves (15 siblings/level) | ~200 B/account; ~150 kB for 1,000 leaves (~23x smaller)                          | Compact binary sibling paths + 256-leaf locality; ZK-friendly                                                                  |
| **State Organization**               | Separate account, storage, and code tries                   | Unified tree; 32-byte values split into two 16-byte halves (252-bit field limit) | Single binary tree partitioned by **high 4-bit zone ID** (upper half = storage at depth 1; low zones = headers & chunked code) |
| **Gas / Execution Impact**           | Baseline                                                    | Required witness gas overhaul (`EIP-4762`, now removed from Geth)                | **No gas schedule changes** (`EIP-8297`)                                                                                       |
| **Implementation Status (Dec 2026)** | Mainnet production                                          | Stagnant; Verkle & `EIP-4762` removed from Geth                                  | Geth merged `go-ethereum#36091` (Nov 10, 2026); Besu/Nethermind/Erigon devnet tested; **unscheduled** (not in Hegotá)          |

### 1. Why Verkle Trees (`EIP-6800`) Were Retired

In `EIP-6800`, every 32-byte key split into a 31-byte **stem** and a 1-byte **suffix**, routing down 256-way inner nodes to a stem extension node `(1, stem, C1, C2)` where `C1` committed to suffixes `0–127` and `C2` to `128–255`, and every 32-byte value had to be split into two 16-byte halves (`value_lower`, `value_upper`) because a single elliptic-curve scalar field element safely holds only 252 bits ([Ethereum Roadmap](https://ethereum.org/roadmap/verkle-trees/)). While that yielded ~23x smaller stateless witnesses than hexary MPTs, it locked the canonical state commitment into elliptic-curve discrete-log assumptions and complex witness-gas repricing (`EIP-4762`). By late 2026, Geth had stripped its Verkle and `EIP-4762` code entirely and moved to `EIP-8297` ([`ethereum-org-website#19891`](https://github.com/ethereum/ethereum-org-website/issues/19891)).

### 2. How Partitioned Binary Trees (`EIP-8297`) Work

Created on June 11, 2026, `EIP-8297` evolves `EIP-7864`'s unified binary tree by introducing **explicit 4-bit zone partitioning** in the most-significant bits of every 32-byte key ([EIP-8297 Discussion](https://ethereum-magicians.org/t/eip-8297-partitioned-binary-tree/28776)):

- **Upper half of key space (high bit = `1`)**: Dedicated to contract storage, rooted cleanly at depth 1 (~50% of the tree).
- **Fixed low zones**: Dedicated to account headers and chunked contract code, with remaining low zones reserved for future state categories.
- **256-leaf locality**: Account data is grouped into 256-leaf subtrees so co-accessed fields share upper-tree paths, preserving cache locality and keeping witness size low without elliptic-curve field arithmetic.
- **Zero-RLP, `BLAKE3` reference hash**: Dropping RLP eliminates variable-length parsing inside ZK circuits, and using `BLAKE3` in the reference implementation gives native SIMD speed across x86-64, ARM64, and Wasm clients while keeping the final hash decision (e.g., BLAKE3 vs. Poseidon2/SHA-256) open until activation.

### 3. Live Offline State Migration (`EIP-8347` + `EIP-7928` BALs)

Replacing an active authenticated state tree without halting a decentralized network is notoriously error-prone. `EIP-8347` splits migration into five phases ([`EIP-8347` Devnet Report](https://ethresear.ch/t/migrating-ethereums-state-live-in-an-afternoon-on-half-the-recommended-hardware/26447)):

1. **Anchor & Prepare**: Start from a finalized anchor block whose old MPT root is known; convert local state (or import a snapshot) into the PBT offline.
2. **Dual Verification**: Verify internal PBT consistency **and** reconstruct the anchor's MPT root to bind the converted state cryptographically to the node's own chain.
3. **Catch Up via Block-Level Access Lists (`EIP-7928`)**: Replay state diffs from BALs forward from the anchor while the node keeps validating live blocks against the MPT.
4. **Dual-Tree Shadow Maintenance**: Update both MPT and PBT at head, comparing shadow PBT roots across heterogeneous clients.
5. **Fork Activation & Reorg Safety**: Switch canonical validation to PBT at the fork block while retaining MPT until finalization to survive cross-fork reorgs.

**Verified Dec 2026 devnet telemetry (`glamsterdam-pbt-1`, 9 nodes: 3 Geth, 2 Besu, 2 Nethermind, 2 Erigon; 2,304 Lighthouse validators):**

- **Build + catch-up duration**: **3–6 hours** across clients (Besu mainnet shadowfork rebuild ~2h 41m).
- **Pre-fork live latency**: Median `engine_newPayload` stayed **`34–180 ms`** (`VALID`) while building and maintaining both trees.
- **Cross-client agreement**: **1,478 samples across 1,128 distinct block heights** matched with zero divergence; all 9 nodes crossed PBT activation cleanly at 09:00 UTC Oct 29, 2026.

## Failure Modes & Open Edge Cases (Verified)

1. **Transient Dual-Tree Disk & Memory Amplification**: Maintaining both trees live required **196–684 GiB of extra disk** per node on the devnet, and **Geth experienced out-of-memory kills** post-activation—confirming that dual-tree migration needs strict memory budgeting and pruning before mainnet use ([Observatorio Blockchain](https://observatorioblockchain.com/en/ethereum/ethereum-state-migration-nodos/)).
2. **Zero-Deletion & Code-Chunk Invalidation Edge Cases**: As flagged on [Ethereum Magicians (`EIP-8297`)](https://ethereum-magicians.org/t/eip-8297-partitioned-binary-tree/28776), distinguishing stored zero values from deleted slots matters whenever `EIP-6780` (`CREATE2` + same-tx `SELFDESTRUCT`) or `EIP-7702` zero-address delegation clears state—stale code chunks must be zeroed consistently so genesis-synced and snapshot-synced nodes never diverge on state roots.
3. **Unfinalized Hash Function & Unscheduled Activation**: `EIP-8297` and `EIP-8347` remain **Draft** specifications, are **not** included in the Hegotá meta-EIP, and have no scheduled mainnet fork date (`BLAKE3` is only the reference hash for prototyping).
4. **Cross-Platform / Wasm / Android Implications**: Hash-only binary trees with `BLAKE3` compile cleanly to Wasm SIMD and Android ARM64 NEON with tiny memory footprints (~KiB verification state vs. multi-megabyte elliptic-curve precomputed tables in Verkle), making light/stateless client verification viable directly inside mobile apps and browser workers.

## Comparison with Lane 2 Authenticated Structures (`Bao`, `Prolly Trees`, `Willow`, `BEP 52`, `MTC`)

| Structure                                | Tree Shape & Hash                                                          | Primary Use Case                                                                   | Incremental Sync / Inclusion Proof Strength                        |
| :--------------------------------------- | :------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- | :----------------------------------------------------------------- |
| **Partitioned Binary Tree (`EIP-8297`)** | Key-partitioned binary tree (`BLAKE3` ref, 4-bit zones, 256-leaf locality) | Global mutable KV state with stateless block witnesses                             | Post-quantum, small key-path witnesses, no RLP                     |
| **`BLAKE3` + `Bao` (`bao-tree`)**        | Complete binary Merkle tree over `16 KiB` chunks (`BLAKE3`)                | Verified streaming & random-access slice proofs for immutable blobs (`iroh-blobs`) | Zero-trust byte-range streaming; not a mutable KV trie             |
| **Prolly Tree (Fireproof)**              | Content-defined B-tree over hash chunks                                    | Local-first encrypted KV/document DB with structural sharing                       | History-independent diffs & cheap range sync; variable fanout      |
| **Willow 3D RBSR (`Meadowcap`)**         | 3D namespace/subspace/path/time range fingerprints                         | Decentralized P2P set reconciliation & capability-scoped sync                      | Sub-linear diffing over arbitrary 3D ranges; not a flat KV witness |
| **BitTorrent v2 (`BEP 52`) & IETF MTC**  | SHA-256 binary Merkle trees (`16 KiB` blocks / certificate logs)           | Deterministic file infohashes & compact PQ TLS cert proofs                         | Standardized binary Merkle inclusion proofs                        |

## Relevance & Actionable Takeaways for `developing-today/code`

1. **Stay hash-only (`BLAKE3`) for authenticated state & proofs in `id` and `Fleet`**: Ethereum's 2026 retreat from elliptic-curve Verkle trees (`EIP-6800`) to `BLAKE3`-prototyped binary trees (`EIP-8297`) reinforces our commitment to [BLAKE3 1.8.x & `bao-tree`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md) and [IETF Merkle Tree Certificates](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md)—avoid introducing elliptic-curve vector commitments for state verification when hash-based binary trees provide PQ longevity and Wasm/Android SIMD speed.
2. **Adopt `EIP-8347`'s anchor + access-list dual-tree pattern for live index migrations**: Whenever `id` or `Fleet` upgrades an authenticated storage index (such as migrating between [Fireproof Prolly trees](./fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026.md), [Willow 3D RBSR](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md), or [`bao-tree` 16 KiB outboards](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)), build the new tree from a finalized anchor, cryptographically cross-verify against the old root, replay write-set access lists to catch up, and budget explicitly for 2x transient disk/RAM during shadow dual-tree verification.
3. **Explicitly encode empty vs. zero-value tombstones**: Apply the `EIP-8297` zero-deletion lesson directly to `id`'s local-first sync and content-addressed indices so full-history replay and snapshot sync always converge on byte-identical roots.

## Related Catalog Entries

- [BLAKE3 1.8.0–1.8.9 and `bao-tree`: Hazmat API, Wasm SIMD, Supply Chain & AVX-512 Hardening](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [`bao-tree` 16 KiB Outboard Bitfields and `Willow25` Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- [Fireproof: Local-First Encrypted Prolly Tree, Merkle Clock, CAR DB & Cloudflare Sync](./fireproof-local-first-encrypted-prolly-tree-merkle-clock-car-db-and-cloudflare-sync-vs-automerge-evolu-and-iroh-2026.md)
- [BitTorrent v2 (`BEP 52`) and `rqbit` 9.0–9.10: Deterministic Merkle Infohashes vs. `iroh-blobs`](./bittorrent-v2-bep52-and-rqbit-90-to-910-2025-2026-rust-utp-ipv6-remote-dos-fixes-deterministic-merkle-infohashes-vs-iroh-blobs-for-id-fleet-and-nix-2026.md)
- [IETF Merkle Tree Certificates (`plants-09`): Cloudflare CA, Chrome & Let's Encrypt](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md)
- [Willow Protocol & Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format & `Willow25`](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

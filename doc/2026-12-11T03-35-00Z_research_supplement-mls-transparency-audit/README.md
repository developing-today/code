# Group Messaging Encryption & Verifiable Audit Log Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md` — §3.1–3.2 (`p2panda-encryption` DCGKA / Double Ratchet & `IDEA-0054`) and `doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md` — §5.3 (Checkpoint Monotonicity & Rollback Prevention, `IDEA-0120`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced cryptographic/transparency standards and concrete ID design annotations (`E4`–`E6`).

## 1. Group E2EE Trade-Offs: Double Ratchet & DCGKA vs. IETF MLS (`RFC 9420`)

Track C §3.1 notes that `pkgs/id` vendors `p2panda-encryption` (2SM/DCGKA DataScheme + Double Ratchet MessageScheme, `IDEA-0054`) while flagging that external cryptographic audit is required before high-risk E2EE claims:

- **[Signal Double Ratchet Specification](https://signal.org/docs/specifications/doubleratchet/)**: Provides forward secrecy (FS) and post-compromise security (PCS) for **pairwise** sessions via symmetric KDF chains interleaved with Diffie-Hellman ratchet steps. Scaling naive pairwise sessions to a group of $N$ members incurs $O(N)$ encryption work per message and state explosion.
- **[IETF RFC 9420 — Messaging Layer Security (MLS)](https://datatracker.ietf.org/doc/html/rfc9420)**: Standardizes continuous group key agreement using a binary **Ratchet Tree (TreeKEM)** so member add/remove/update operations scale in $O(\log N)$ cryptographic work with formal FS/PCS security proofs—**but** MLS requires a Delivery Service to impose a **total linear order** on group `Commit` epochs. In pure local-first P2P worlds with offline partitions, concurrent group membership edits fork unless serialized by a hub/leader or resolved via decentralized schemes like `p2panda`'s DCGKA.

## 2. Verifiable Append-Only Transparency & Audit Logs (`RFC 6962`, `Trillian`)

Track B §5.3 addresses history truncation, checkpoint splicing, and hub rollback attacks via chained `JournalCheckpoint` records, optional $m$-of-$n$ witness quorums, and local high-water monotonicity (`IDEA-0120`):

- **[IETF RFC 6962 — Certificate Transparency](https://datatracker.ietf.org/doc/html/rfc6962)** and **[Google Trillian](https://github.com/google/trillian)**: Prove two cryptographic properties over an append-only Merkle tree in $O(\log N)$ bytes: (1) **Inclusion proofs** (entry $X$ is in signed tree head $STH_k$) and (2) **Consistency proofs** ($STH_{k+m}$ is a strict append-only extension of $STH_k$ with zero historical edits or truncation).
- **Split-View Defense**: A single malicious log operator can still present two divergent append-only trees to Alice and Bob (_split-view attack_) unless clients exchange/gossip signed tree heads (or witness cosignatures) out of band—directly validating Track B §5.3's witness-quorum and local-pinning design.

## 3. Concrete ID Design Annotations (`E4`–`E6`)

- **E4 — Keep E2EE threat claims explicitly scoped until external audit (`IDEA-0054`)**: Document clearly whether a world uses `p2panda-encryption` DCGKA (partition-tolerant P2P group sync) vs. hub-serialized MLS (`RFC 9420`, $O(\log N)$ large-group PCS), and surface an explicit _"unaudited crypto"_ capability/UI disclosure until an external audit completes.
- **E5 — Pair local high-water pinning with `RFC 6962`-style consistency checks on witnessed checkpoints**: When resuming a contested or hub-hosted journal from a `JournalCheckpoint`, require both a valid consistency/chain proof from the client's locally pinned `(starting_id, high_water_seq, entry_id)` and peer gossip of checkpoint heads to detect split-view hubs.
- **E6 — Separate immutable audit metadata from erasable payload subtrees**: Mirror Track C §3.2's Willow prefix-pruning layout (`["content", ...]` vs. `["audit", ...]`) so GDPR/erasure drops encrypted content blobs without breaking append-only hash-chain verification of the audit log.

## 4. Verified Primary Sources

- IETF RFC 9420 — The Messaging Layer Security (MLS) Protocol: <https://datatracker.ietf.org/doc/html/rfc9420>
- Signal Double Ratchet Algorithm Specification: <https://signal.org/docs/specifications/doubleratchet/>
- IETF RFC 6962 — Certificate Transparency: <https://datatracker.ietf.org/doc/html/rfc6962>
- Google Trillian (Verifiable Data Structures): <https://github.com/google/trillian>

---

## 2026-12-17T01-20-00Z Update: where E4–E6 stand in code (#23096)

- **E5, split-view detection: landed.** `pkgs/id/crates/id-core/src/graph/checkpoint_split_view.rs` compares a locally held `JournalCheckpoint` head with one a peer gossiped. Same sequence number with a different entry or chain accumulator returns a `CheckpointSplitView` naming both attestation digests in canonical order and every witness key that validly signed both sides. Heads at different sequence numbers are handed back for the existing chain checks. The rest of E5 (high-water pinning, witness quorum, rollback refusal) was already in `graph/journal.rs` and `id-store`'s `graph_journal_store.rs`. Wiring the comparison into sync gossip is still open.
- **E4, "unaudited crypto" disclosure: open.** `id-groups`' encryption module carries no audit-status disclosure yet, and no capability or UI flag names it.
- **E6, erasable payload beside an immutable audit subtree: open.** The journal has no erasure path that keeps the audit hash chain verifiable.

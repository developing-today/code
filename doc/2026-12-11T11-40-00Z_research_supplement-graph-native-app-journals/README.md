# Supplement — Graph-Native App Journals, Merkle-DAG Verification, and Checkpointed Compaction

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §5 (`IDEA-0449`) — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B19`–`B21` (batch `21513-b15`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §5 (`IDEA-0449`) proposes replacing ad-hoc JSON/JSONL append logs with **graph-native linked lists and hash-DAGs** stored as first-class graph entities. While PR `#21534` documented broad append-only log precedents, ID's journal contract specifically needs concrete primary-source backing for three mechanics:

1. **Content-addressed DAG links and predecessor integrity** (Git objects, IPLD Data Model).
2. **Sub-linear inclusion and append-only consistency proofs** without re-downloading full history (Bamboo Lipmaa skip-links, Hypercore Merkle trees, RFC 6962 consistency proofs).
3. **Safe checkpoint compaction** so long-lived worlds bound cold-start replay latency without erasing verifiable lineage.

## 2. Content-addressed commit-DAGs — Git objects & IPLD Data Model

- **Git commit-DAG separation (source S1):** Git separates immutable content blobs, directory trees, and signed commit objects that reference one or more parent commit hashes. Because each commit hash covers both the tree root and all parent hashes, altering any historical entry changes every descendant identifier.
- **IPLD Data Model (source S4):** Generalizes content-addressed DAGs into a self-describing data model (`CID` links over CBOR/JSON-compatible kinds: Null, Boolean, Integer, Float, String, Bytes, List, Map, Link). By treating links as first-class typed values rather than opaque strings, traversal engines can walk journal chains and payload subgraphs uniformly without custom parsers per app.
- **Inference for ID (`B19`):** Representing each journal entry as a graph node with explicit typed `prev` link(s) (single parent for linear actor logs; multi-parent for merge/sync checkpoints) lets ID's existing graph query and capability engines traverse audit history natively rather than maintaining a sidecar log parser.

## 3. Sub-linear verification — Bamboo, Hypercore, and RFC 6962

A naive singly-linked hash chain requires $O(n)$ steps to verify that entry $k$ precedes entry $n$. Three production designs solve this:

| System            | Link / Tree Structure                                            | Proof Size  | Partial Replication / Pruning Support                                                                        | Source |
| :---------------- | :--------------------------------------------------------------- | :---------- | :----------------------------------------------------------------------------------------------------------- | :----- |
| **Bamboo**        | Back-link + Lipmaa skip-link per signed entry                    | $O(\log n)$ | Entry payloads hashed separately from metadata, enabling payload pruning while preserving chain verification | S2     |
| **Hypercore**     | Signed append-only log over a flat-tree BLAKE2b Merkle tree      | $O(\log n)$ | Supports sparse random-access reads and bitfield-driven partial sync over P2P peers                          | S3     |
| **RFC 6962 (CT)** | Append-only binary Merkle Tree Hash (MTH) with Signed Tree Heads | $O(\log n)$ | Formalizes `inclusion proof` (leaf in tree) and `consistency proof` (older root is prefix of newer root)     | S5     |

- **Bamboo's payload/header split (source S2):** Separating the signed entry header (author key, sequence number, back-link, Lipmaa skip-link, payload hash, payload size) from the payload bytes lets peers verify append-only ancestry even when old payloads have been compacted or deleted.
- **Hypercore's sparse Merkle sync (source S3):** Peers request only the blocks and authentication paths needed for a given range rather than syncing from sequence 0.
- **RFC 6962 consistency proofs (source S5):** Provide a compact cryptographic proof that a newer journal head strictly extends an earlier observed head without rewriting history — directly applicable when a laptop reconnects to a community hub after offline work.

## 4. Checkpointed compaction & replay boundaries (`B20`–`B21`)

- **Checkpoint nodes as materialized snapshots:** Rather than deleting historical graph nodes in place, a checkpoint node links to (a) the exact journal tip hash(es) it summarizes, (b) the content hash of the serialized world state snapshot, and (c) the author/authority signature(s).
- **Predecessor-claim verification:** When ingesting entries from a peer, the host checks that every `prev` hash resolves either to a known local entry or to a verified checkpoint frontier, rejecting dangling or equivocating sequence numbers before committing them to the active tip index.
- **Inference for ID:** Combining Bamboo-style separated payload hashes with periodic checkpoint nodes satisfies both Shape A (laptop P2P peers pruning old large payloads) and Shape B (1,000-user hubs cold-starting new subscribers from the latest verified checkpoint plus tail deltas).

## 5. Actionable design takeaways for ID (`#21513`)

1. **Adopt header/payload separation on `JournalEntry` nodes (`B19`):** Keep entry headers small and immutable (`seq`, `prev`, optional `lipmaa_skip`, `payload_cid`, `author_sig`) so ancestry checks remain valid after payload pruning.
2. **Require RFC 6962-style consistency proofs on hub reconnect (`B20`):** When a client resumes against a hub after offline edits, verify prefix consistency from the last cached root before accepting new head tips.
3. **Define signed `JournalCheckpoint` graph nodes (`B21`):** Anchor cold-start replay at explicit checkpoint nodes referencing `(tip_cids, state_snapshot_cid)` so time-travel replay (`IDEA-0456`) and normal startup share one deterministic boundary.

## 6. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** Git Book — _Git Internals: Git Objects_: <https://git-scm.com/book/en/v2/Git-Internals-Git-Objects>
- **S2:** Bamboo Append-Only Log Specification (Aljoscha Meyer): <https://github.com/AljoschaMeyer/bamboo>
- **S3:** Holepunch / Pears Documentation — _Hypercore_: <https://docs.pears.com/building-blocks/hypercore>
- **S4:** IPLD — _Data Model Specification_: <https://ipld.io/docs/data-model/>
- **S5:** IETF RFC 6962 — _Certificate Transparency_ (Merkle Tree Hash, inclusion & consistency proofs): <https://datatracker.ietf.org/doc/html/rfc6962>
  | System | Link / Tree Structure | Proof Size | Partial Replication / Pruning Support | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Bamboo** | Back-link + Lipmaa skip-link per signed entry | $O(\log n)$ | Entry payloads hashed separately from metadata, enabling payload pruning while preserving chain verification | S2 |
  | **Hypercore** | Signed append-only log over a flat-tree BLAKE2b Merkle tree | $O(\log n)$ | Supports sparse random-access reads and bitfield-driven partial sync over P2P peers | S3 |
  | **RFC 6962 (CT)** | Append-only binary Merkle Tree Hash (MTH) with Signed Tree Heads | $O(\log n)$ | Formalizes `inclusion proof` (leaf in tree) and `consistency proof` (older root is prefix of newer root) | S5 |
- **S1:** Git Book — _Git Internals: Git Objects_: <https://git-scm.com/book/en/v2/Git-Internals-Git-Objects>
- **S3:** Holepunch / Pears Documentation — _Hypercore_: <https://docs.pears.com/building-blocks/hypercore>
- **S4:** IPLD — _Data Model Specification_: <https://ipld.io/docs/data-model/>
- **S5:** IETF RFC 6962 — _Certificate Transparency_ (Merkle Tree Hash, inclusion & consistency proofs): <https://datatracker.ietf.org/doc/html/rfc6962>

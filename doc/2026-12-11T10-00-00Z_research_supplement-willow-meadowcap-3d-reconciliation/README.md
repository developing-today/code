# Supplement — Willow 3D Areas, Meadowcap Capability Delegation, and Range-Based Set Reconciliation

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track C record, §3.1–3.4 — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Cells covered:** `C10`–`C12` (batch `21513-b11`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track C §3 proposes layering ID's object-capability spine with **Willow**, **Meadowcap**, **p2panda**, and **Spritely**, while the landed Earthstar-to-Willow supplement (`doc/2026-12-09T17-31-00Z_research_supplement-earthstar-to-willow/`) covered the historical evolution from Earthstar to Willow. What remains to be pinned down at specification depth for ID's sync and authorization layers are: (1) Willow's exact 3D coordinate space and prefix-pruning semantics, (2) Meadowcap's cryptographic delegation chains for communal vs. owned namespaces, and (3) how **Range-Based Set Reconciliation (RBSR)** (as formalized by Aljoscha Meyer and implemented in Negentropy) compares to ID's current journal-cursor sync under both local-first P2P and multi-TB hub scales.

## 2. Willow's 3D data model and prefix pruning

Under the Willow Data Model specification (source S1), every entry inside a `NamespaceId` is addressed by a 3D coordinate tuple:

$$(s, p, t) = (	ext{subspace\_id},\; 	ext{path},\; 	ext{timestamp})$$

along with `payload_length` and `payload_digest` (the payload bytes themselves are stored and transmitted separately, decoupling metadata reconciliation from bulk blob transfer).

### Prefix pruning and Areas

- **Timestamp-ordered overwrite with prefix pruning:** Within the same `(namespace_id, subspace_id)`, a newer entry at path $p$ automatically prunes (deletes) any older entry at $p$ or any strict prefix/extension of $p$ as defined by Willow's pruning rule (source S1). This enables bounded-storage **true deletion** (tombstone-free overwriting by empty payloads) without breaking eventual consistency.
- **3D `Area` and `AreaOfInterest`:** Subsets of a namespace are expressed as 3D boxes: `(subspace, path_prefix, time_range)` (source S1). An `AreaOfInterest` adds a `max_count` and `max_size` cap, allowing constrained peers (mobile, browser, low-disk laptops) to sync only the newest $K$ entries or $M$ bytes within a path prefix without downloading full history.
- **Offline export via Willow Drop Format (source S3):** Willow defines a deterministic, self-contained archive format for moving an `Area` of entries and payloads over sneakernet, USB, or HTTP object storage — directly aligned with ID's offline backup and portable-world export goals.

## 3. Meadowcap — capability delegation without central ACL servers

Meadowcap (source S2) instantiates Willow's authorization layer using signed capability chains (`McCapability`) that bind a `NamespaceId`, a `receiver` public key, an `access_mode` (`read` or `write`), and a monotonically shrinking 3D `Area`:

- **Communal vs. Owned namespaces:**
  - In a **communal namespace**, any keypair $K$ can autonomously write into its own subspace (`subspace_id = K`) without asking a namespace root — ideal for open P2P collaboration rooms.
  - In an **owned namespace**, the namespace ID is a public key whose holder mints initial root capabilities and delegates narrower `Area`s to peers (source S2).
- **Monotonic attenuation:** Every delegation step signs `(new_area, new_receiver)` where `new_area` MUST be a subset of the parent capability's `Area` (same or narrower subspace, equal or deeper path prefix, equal or narrower time range) (source S2). Verification is pure and local: any peer checks the signature chain and area containment without contacting an authority server.
- **Trade-off on revocation:** Because Meadowcap verification is offline and stateless, immediate mid-epoch revocation requires either short-lived time-range caps (lease renewal) or out-of-band revocation lists. **Inference for ID:** ID's `id-grants` should pair Meadowcap-style monotonically attenuated 3D areas with explicit time-bounded leases (from Track A's Jini analysis) so offline P2P verification stays pure while hosted hubs can revoke by declining lease renewal.

## 4. Range-Based Set Reconciliation (RBSR) & Negentropy vs. ID journal sync

Aljoscha Meyer's _Range-Based Set Reconciliation_ (arXiv:2212.13567, source S4) and Doug Hoyte's **Negentropy** protocol (source S5) reconcile two unordered sets of timestamped/keyed items over arbitrary network partitions in $O(d \log(n/d))$ communication where $n$ is total set size and $d$ is the symmetric difference:

- **Mechanism:** Peers recursively partition a sorted keyspace into ranges and exchange associative fingerprint hashes (XOR or modular-addition monoid hashes over item IDs) for each range. Matching fingerprints skip entire subtrees in one round-trip; differing ranges split until the range cardinality drops below a small threshold, at which point exact IDs are transmitted (sources S4–S5).
- **Why 3D RBSR matters for ID:**
  - **Journal-cursor sync** (ID's current linear log-offset approach) is optimal when both peers share a single monotonic writer stream, achieving $O(d)$ transfer in 1 RTT.
  - **Multi-writer P2P & partial-replica sync** breaks single-cursor assumptions: two offline peers editing different graph subtrees diverge in ways a single sequence number cannot summarize. RBSR handles arbitrary partial overlap, out-of-order arrivals, and bounded `AreaOfInterest` windows with zero persistent per-peer cursor state on hubs.
  - **Confidentiality consideration:** Naively broadcasting range fingerprints leaks whether a peer possesses an entry unless range reconciliation is scoped strictly inside an already-authorized capability `Area` (or paired with private set intersection as in Willow's confidential sync design).

## 5. Comparison Matrix — Sync & Authorization Primitives

| Property                            | Linear Journal Cursor                              | 3D Willow + RBSR / Negentropy                             | Implication for ID                                                                    |
| ----------------------------------- | -------------------------------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Single-writer hot path              | 1 RTT, $O(d)$ bytes                                | $O(\log n)$ RTT if cold, 1 RTT if top fingerprint matches | Keep linear cursor for hot single-hub streams; add RBSR for P2P merge & cold catch-up |
| Partial / bounded replica           | Requires full log scan or server-maintained filter | Native via 3D `AreaOfInterest` (`max_count`, `max_size`)  | Adopt 3D `(subspace, path_prefix, time_range)` scoping for mobile/web shells          |
| Offline capability delegation       | Centralized ACL lookup                             | Pure local verification via Meadowcap chain (S2)          | Align `id-grants` attenuation checks with monotonic area inclusion                    |
| True deletion / storage reclamation | Append-only tombstones grow indefinitely           | Prefix pruning overwrites older entries (S1)              | Evaluate prefix-pruning compaction semantics for ephemeral/high-churn namespaces      |

## 6. Verified Primary Sources

- **S1:** Willow Protocol Specification, _Data Model_ — <https://willowprotocol.org/specs/data-model/>
- **S2:** Willow Protocol Specification, _Meadowcap_ — <https://willowprotocol.org/specs/meadowcap/>
- **S3:** Willow Protocol Specification, _Willow Drop Format_ — <https://willowprotocol.org/specs/drop-format/>
- **S4:** Aljoscha Meyer, _Range-Based Set Reconciliation_ (arXiv:2212.13567) — <https://arxiv.org/abs/2212.13567>
- **S5:** Doug Hoyte, _Negentropy: Range-Based Set Reconciliation Protocol_ — <https://github.com/hoytech/negentropy>
  Aljoscha Meyer's _Range-Based Set Reconciliation_ (arXiv:2212.13567, source S4) and Doug Hoyte's **Negentropy** protocol (source S5) reconcile two unordered sets of timestamped/keyed items over arbitrary network partitions in $O(d \log(n/d))$ communication where $n$ is total set size and $d$ is the symmetric difference:
  | Property | Linear Journal Cursor | 3D Willow + RBSR / Negentropy | Implication for ID |
  |---|---|---|---|
  | Single-writer hot path | 1 RTT, $O(d)$ bytes | $O(\log n)$ RTT if cold, 1 RTT if top fingerprint matches | Keep linear cursor for hot single-hub streams; add RBSR for P2P merge & cold catch-up |
  | Partial / bounded replica | Requires full log scan or server-maintained filter | Native via 3D `AreaOfInterest` (`max_count`, `max_size`) | Adopt 3D `(subspace, path_prefix, time_range)` scoping for mobile/web shells |
  | Offline capability delegation | Centralized ACL lookup | Pure local verification via Meadowcap chain (S2) | Align `id-grants` attenuation checks with monotonic area inclusion |
  | True deletion / storage reclamation | Append-only tombstones grow indefinitely | Prefix pruning overwrites older entries (S1) | Evaluate prefix-pruning compaction semantics for ephemeral/high-churn namespaces |
- **S1:** Willow Protocol Specification, _Data Model_ — <https://willowprotocol.org/specs/data-model/>
- **S2:** Willow Protocol Specification, _Meadowcap_ — <https://willowprotocol.org/specs/meadowcap/>
- **S3:** Willow Protocol Specification, _Willow Drop Format_ — <https://willowprotocol.org/specs/drop-format/>
- **S4:** Aljoscha Meyer, _Range-Based Set Reconciliation_ (arXiv:2212.13567) — <https://arxiv.org/abs/2212.13567>
- **S5:** Doug Hoyte, _Negentropy: Range-Based Set Reconciliation Protocol_ — <https://github.com/hoytech/negentropy>

# Supplement — Append-Only Log Precedents for Graph-Native Journals: Secure Scuttlebutt, Hypercore, and the Certificate Transparency Ecosystem

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (which sits under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track B record, §5 "Graph-Native App Journals (`IDEA-0449`)" — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Date (UTC):** `2026-12-09`
- **Method & citation discipline:** same as the track records — every external claim cites a live-verified URL (all URLs in §7 re-verified 2026-12-09); inference is marked as inference. This supplement **adds** documentation only: it edits no track record, changes no inventory status, and closes nothing.

---

## 1. Why this supplement exists

Track B §5 designs the graph-native journal (`id.journal/v1`) from first principles: a genesis-pinned writer set, strictly signed hash-chained entries, a four-layer defence against predecessor-claim forgery, and chained checkpoint attestations with an optional witness quorum. The design is rigorous — but it is derived, not inherited. A term census of the Track B record (2026-12-09) finds **zero** occurrences of "Scuttlebutt", "Hypercore", or "Certificate Transparency": the three deployed ecosystems that have each run one of §5's mechanisms in production, at scale, for years, are never examined. Their failure modes are the cheapest evidence this design will ever get. This supplement extracts that evidence and maps it onto §5 layer by layer.

The one-sentence version: **every layer of §5's defence has already been deployed by somebody, and in each case the cryptography worked and the operational/social layer is where it hurt** — which is where ID should spend its remaining design attention.

## 2. Secure Scuttlebutt (SSB) feeds — the single-writer chain, deployed as a social network

**History and purpose.** Secure Scuttlebutt (Dominic Tarr and community, from ~2014) is an offline-first, serverless social network built on one primitive: the **feed**, an append-only sequence of messages per identity. It exists to prove a community can run its social graph on gossip between personal devices, with "pubs" as optional always-on peers rather than servers in the architectural sense. The protocol guide (source S1) is the canonical description.

**Mechanism.** An identity is an Ed25519 keypair; the public key _is_ the identity. Each message in a feed carries the hash of the previous message, a sequence number, the author, a timestamp, and the author's signature over all of it — almost exactly Track B's `JournalEntry` in `StrictChain` mode, a decade earlier. Replication is by follow graph: peers request each followed feed from its start or from a known sequence (`createHistoryStream`), later optimised by epidemic broadcast trees. There is no global index and no writer set: one key, one writer, by construction.

**Learnings for ID.**

- **The chain format is not the hard part.** SSB's format survived a decade essentially unchanged. Track B's §5.1–5.2 contract (genesis ID, monotonic `seq`, `prev` binding) is the same shape; ID's additions (skip links, writer-set epochs, checkpoints) are refinements on a proven skeleton, not inventions.
- **Replication scope follows social scope.** SSB replicates a feed to the writer's followers — a natural capability boundary. ID's journal scopes (`WorldRun`, `User`, `Session`, `Composite`) have the same property available if replication policy is expressed per scope rather than globally.

**Mistakes and failure modes — the important part.**

- **Multi-device use forks the feed, permanently.** Because identity = one key, running the same identity on two devices at once produces two different messages at the same sequence number: a forked feed. Peers cannot merge a fork; the operational advice for years was simply "don't do that", and recovery was painful. SSB's later answer was **metafeeds**: a root feed whose entries delegate to subfeeds (per device, per application), so the thing that must never fork is small and rarely written. This is direct evidence for Track B §5.3 Layer 3: ID's fork-freeze + signed `journal.resolve_fork` is the right instinct, but SSB's history suggests the _primary_ defence is structural — make the common case (a user with two devices) unable to equivocate in the first place, e.g. by treating per-device sub-journals under one writer-set epoch as the default `User` scope shape rather than one chain per user. Track B's `writer_set_epoch` mechanism can express this; the record does not note that it _should_, by default.
- **Key loss is identity loss.** With no recovery story, a lost SSB secret key is a lost identity and a lost feed. Track B §5 pins the writer set at genesis and never discusses recovery; Track I §3 (identity governance) gestures at key loss generally. SSB is the deployed proof that users _will_ lose keys and that "the writer set is whatever genesis said" becomes a support problem, not a security property. (See annotation A1.)
- **Nothing is ever deleted.** SSB messages replicate to followers and stay; there is no redaction. ID's journal design likewise has no retention or shortening story. (See annotation A4 — Hypercore reached the same wall and amended its design.)

## 3. Hypercore — the single-writer chain as a Merkle tree, deployed as a data-distribution primitive

**History and purpose.** Hypercore grew out of the Dat project and is now maintained by Holepunch as a core building block of the Pears platform (sources S2, S3). Its purpose is narrower than SSB's: distribute one append-only stream of data, in real time, with integrity verifiable by any peer holding only the writer's public key.

**Mechanism.** One writer per core (the public key identifies the log; in v10 the key is a hash of a signed "auth manifest" describing how to validate the log). Entries are committed in a **signed Merkle tree**: the writer signs tree roots, and any peer can verify any single entry — or any range — with an O(log N) inclusion proof, without downloading the log. Replication is sparse (fetch only the ranges you want) and live (peers are notified of appends). On top, **Autobase** (source S4) builds a multi-writer structure by linearising many single-writer cores through one deterministic merge — the deployed analogue of Track B's `CausalDag` mode.

**Learnings for ID.**

- **A Merkle tree over entries beats a hash chain for the fast-resume case.** Track B §5.2 Case B has a fresh reader verify a checkpoint plus a bounded tail. Hypercore demonstrates the stronger primitive in production: with a signed tree root, _any_ entry range is independently verifiable, so "trust this checkpoint" generalises to "verify exactly the slice you fetched, against one signed root." ID's checkpoint already carries a running `chain_acc_hash`; the annotation is that §5.2's contract could state the checkpoint's hash as a tree root over the covered prefix (the BLAKE3 accumulation it defines is sequential, so this is a representation choice to make _before_ the format freezes, not a redesign).
- **Multi-writer as many single-writer logs is the pattern that shipped.** Autobase is evidence that Track B's split — `StrictChain` as the primitive, `CausalDag` as a composition of chains with a deterministic order — matches what a decade of Dat/Holepunch engineering converged on, over natively multi-writer chains.
- **Append-only purity did not survive contact with users.** Hypercore v10 — designated LTS, with a forward-compatible format — added **truncate**: the writer can shorten the log, and peers verify the truncation through the signed manifest (source S2). A flagship append-only system amended append-only, deliberately and with verification intact, because real datasets need shortening (mistakes, legal removal, storage pressure). ID's journal design has no position on this at all. (Annotation A4.)

## 4. Certificate Transparency (CT), Trillian, Sigsum, Rekor — the checkpoint-and-witness layer, deployed at internet scale

**History and purpose.** Certificate Transparency (RFC 6962, 2013; v2 as RFC 9162, 2021) was the response to a structural problem: certificate authorities could issue certificates in secret, and the ecosystem had no way to enumerate what had been signed. CT makes every issuance an entry in a public, append-only, Merkle-tree **log**; browsers require certificates to appear in logs. The log periodically signs its tree head (the **Signed Tree Head**, STH); **monitors** watch logs for interesting entries, and **auditors** verify that a log's successive tree heads are consistent with each other (append-only) via **consistency proofs**. Google's **Trillian** generalised the log server; **Rekor** (Sigstore) applies the same pattern to software-artifact signatures; **Sigsum** is a deliberate minimal redesign of the pattern for key-usage transparency (sources S5–S9).

**Mechanism mapped to Track B.** A CT log is a journal whose writer set is one log operator; an STH is precisely a `JournalCheckpoint` — a signed commitment to `(tree size, root hash)` at a point in the sequence, chained by consistency proofs instead of by an explicit `prev_checkpoint_id`. Track B §5.3 Layer 4's "chained checkpoint attestations + optional m-of-n witness quorum" is this architecture, restated for journals. The deployed ecosystem is therefore a decade-long experiment on Layer 4's exact assumptions.

**Learnings for ID.**

- **Consistency proofs are the load-bearing piece, and they work.** The property that a log cannot rewrite or truncate history without detection — given _any two_ of its signed tree heads — has held up operationally. Track B's checkpoint chain gives the same property by explicit linkage; CT's experience validates the investment.
- **Witnessing fails socially, not cryptographically.** CT's design included a _gossip_ protocol so clients could compare tree heads and detect a log showing different views to different people (a split-view attack). Gossip was never meaningfully deployed. Detection in practice came from monitors and browser-vendor policy — actors who had an _institutional reason_ to watch. **Sigsum's design starts from this lesson**: it makes witness cosigning a mandatory, cheap, integral step — a tree head counts only with a threshold of witness cosignatures attesting that the witnesses saw the same head and verified its consistency — rather than an optional protocol nobody runs (source S8 states the threat model explicitly: the attacker may control the signer, the log, _and_ must still defeat a threshold of witnesses).
- **The direct consequence for Track B:** §5.2/§5.3 make the witness quorum a _policy field_ (`checkpoint_policy: quorum_m_of_n`). CT's history says a quorum that no named role is responsible for staffing will not exist when needed. ID's contested-journal checkpoints need a named witness role (world participants? the hub operator? the app author's service?) with the same concreteness Sigsum gives its witnesses — this is an organisational requirement the design should state, not a parameter to tune later. (Annotation A2 develops the reader-side half of this point.)

## 5. Extracted ideas — the mapping table

| Precedent mechanism                                        | Track B §5 counterpart                                 | Verdict for ID                                                                                         |
| ---------------------------------------------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| SSB feed: single key, hash-linked signed messages          | `StrictChain` journal                                  | **Steal** (already isomorphic) — take SSB's decade as the format's evidence base                       |
| SSB metafeeds: root feed delegating to per-device subfeeds | `writer_set_epoch`, `User`/`Composite` scopes          | **Adapt** — make per-device sub-journals the default shape so the common case cannot equivocate        |
| SSB forked feeds: unmergeable, recovery by social means    | §5.3 Layer 3 `ForkProof` freeze + `resolve_fork`       | **Steal the freeze; avoid the cause** — ID's signed resolution is already better than SSB's outcome    |
| Hypercore signed Merkle tree over entries                  | §5.2 checkpoint `chain_acc_hash`                       | **Adapt** — consider a tree-root representation before `id.journal/v1` freezes                         |
| Hypercore sparse replication                               | Journal replication via graph sync                     | **Steal** — range proofs make partial journal sync cheap and verifiable                                |
| Autobase: multi-writer = linearised single-writer cores    | `CausalDag` mode                                       | **Steal** (validates the composition-over-native choice)                                               |
| Hypercore v10 truncate (manifest-verified)                 | — (absent from §5)                                     | **Decide** — ID needs a stated position on governed shortening (annotation A4)                         |
| CT Signed Tree Head + consistency proofs                   | `JournalCheckpoint` chain                              | **Steal** (already isomorphic) — CT is Layer 4's production evidence                                   |
| CT gossip: designed, never deployed                        | §5.3 Layer 4 witness quorum as policy                  | **Avoid the assumption** — a quorum without a staffed witness role is decorative                       |
| Sigsum witness cosigning (threshold, mandatory)            | `checkpoint_policy.quorum_m_of_n`                      | **Steal** — make witnessing a named role with a cheap mandatory step for contested journals            |
| Rekor (Sigstore) transparency for artifacts                | Journals for build/release provenance (Track G replay) | **Note** — precedent if ID journals ever attest app-module provenance beyond `app_module_hash` pinning |

## 6. Annotations on Track B §5

- **A1 — §5.3 Layer 2's "COMPLETELY DEFEATS" is true of the fold and incomplete as a system claim.** Writer-set membership does make external predecessor forgery deterministically invisible to readers, as the record says. SSB's history shows the failure then relocates to key custody: genesis-pinned writer sets plus lost keys equals permanently stalled journals. The record should be read with Track I §3's key-recovery material as a _dependency_ of §5, not an adjacent topic.
- **A2 — §5.2 Case B (fast resume) understates where the checkpoint must come from.** The section verifies the checkpoint's signatures and chain, but a checkpoint served by the same hub that serves the entries proves little if the hub is the adversary (the record's own Layer 4 threat). CT's split-view history and §5.3's own mention of CONIKS-style local pinning (`IDEA-0120`) imply the load-bearing requirement: the reader must pin checkpoints locally _or_ obtain them from a source independent of the entry source. The annotation is that pinning is a requirement of Case B, not an optional Layer 4 garnish.
- **A3 — §5.4's flat-file exception #1 is precedent-shaped and could say so.** Sealing high-frequency frames into periodic signed entries is the same batching shape as a transparency log committing many entries under one tree head, and as Hypercore's block batches. No design change; the exception is better evidenced than the record notes.
- **A4 — §5 has no retention/shortening position; deployed systems all grew one.** Hypercore added verified truncate in its LTS v10; SSB's inability to delete became a defining user complaint; Earthstar shipped ephemeral documents for the same reason (see the companion supplement on Earthstar → Willow). Whether ID journals gain governed shortening, expiry, or a deliberate never-shorten stance, the stance should be chosen on the record — this is flagged as an open gap for a follow-up, and is **not** resolved by this supplement.

## 7. Sources (all re-verified live, 2026-12-09)

- S1 — Scuttlebutt Protocol Guide (feeds, message format, metafeeds): https://ssbc.github.io/scuttlebutt-protocol-guide/
- S2 — Hypercore repository and README (signed Merkle trees, sparse replication, v10 truncate and LTS note): https://github.com/holepunchto/hypercore
- S3 — Hypercore API documentation: https://docs.pears.com/building-blocks/hypercore
- S4 — Autobase (multi-writer over single-writer cores): https://github.com/holepunchto/autobase
- S5 — RFC 6962, Certificate Transparency v1: https://www.rfc-editor.org/rfc/rfc6962.html
- S6 — RFC 9162, Certificate Transparency v2: https://www.rfc-editor.org/rfc/rfc9162.html
- S7 — Certificate Transparency ecosystem (logs, monitors, auditors): https://certificate.transparency.dev/
- S8 — Trillian, the generalised transparency log: https://github.com/google/trillian
- S9 — Sigsum (witness-cosigned transparency; threat model incl. threshold of witnesses): https://www.sigsum.org/
- S10 — Rekor / Sigstore transparency log overview: https://docs.sigstore.dev/logging/overview/
- Internal — Track B record §5 (annotated text): [`../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md); inventory entry `IDEA-0449` in `pkgs/id/book/research/idea-inventory.toml`.

# Supplement — From Earthstar to Willow: What a Deployed Local-First Store Taught the Protocol That Replaced It

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (which sits under the no-compile handoff epic `developing-today/code#20785`)
- **Annotates:** Track C record, §3 "Deepened OCAP Interop Architecture: p2panda + Willow + Spritely + ID Spine" — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Date (UTC):** `2026-12-09`
- **Method & citation discipline:** same as the track records — every external claim cites a live-verified URL (all URLs in §6 re-verified 2026-12-09); inference is marked as inference. This supplement **adds** documentation only: it edits no track record, changes no inventory status, and closes nothing.

---

## 1. Why this supplement exists

Track C §3 does an exemplary job on Willow as it stands on 2026-12-02: the spec family (Data Model *Final*, Meadowcap *Final* 2025-11-21, Willow'25 and Confidential Sync as proposals), the crate reality (`willow_rs`, the legacy-pinned `iroh-willow`), and a clear adoption posture — *adopt the semantics, do not import the legacy implementation*. What the record does not give the reader is the *history*: Willow is the second system from the same community, designed as the successor to **Earthstar**, a local-first store that was actually deployed, funded, and used for years. Earthstar is mentioned in Track C exactly once, as a link inside the Willow row of the §3.1 table ("Earthstar Lineage").

That omission matters because Willow's distinctive choices — three-dimensional areas, capabilities as a first-class spec (Meadowcap), range-based set reconciliation — are not arbitrary. Each is a direct answer to a specific way Earthstar hurt in production. A reader of Track C who doesn't know Earthstar cannot tell which parts of Willow are load-bearing lessons and which are taste. This supplement reconstructs that lineage and draws the consequences for ID, whose own posture (adopt semantics natively, in Rust, over iroh) makes it the next inheritor of the same lessons.

## 2. Earthstar: the deployed system

**History and purpose.** Earthstar (Earthstar Project; principal author Sam Gwilym; funded through the NGI Assure Fund via NLnet — source S1) is "a database for private, distributed, offline-first applications": a specification plus a JavaScript/TypeScript implementation for apps "owned and run by their users" — self-hosted, servers optional, working offline and in the browser, with Ed25519 verification (S1). It shipped, acquired real community applications, and ran for years before its community began designing its replacement.

**Mechanism.** The unit is the **document**: a value at a path, in a **share** (a named shared space identified by a keypair), signed by its author's keypair, carrying the author's timestamp. Peers sync shares by exchanging documents; for a given (path, author) the newest document by timestamp wins. Shares are joined by knowing the share's address; read access could be granted read-only, and per-document write permissions arrived as a later feature. Two properties Earthstar advertised proudly are worth pausing on, because append-only systems usually can't offer them: **"actually delete stuff"** and **"temporary documents"** (ephemeral documents with expiry) (S1).

**What Earthstar got right** — and Willow kept: paths as the addressing scheme inside a space; Ed25519-signed, self-verifying documents; the share/space as the social unit of sharing; deletion and ephemerality as user-facing features rather than embarrassments; storage drivers and multiple implementations against one spec.

## 3. Where Earthstar hurt — and what Willow changed in response

### 3.1 Access control was a property of the space, not a capability you could shape

In Earthstar, the share is the security boundary: know the share address and you are, broadly, in; finer control (read-only grants, document write permissions) was layered on afterwards. There was no way to hand someone a *narrower* right than the space's — no "you may write under this path prefix, for this week, and delegate a read-only slice of it onward." For a system whose entire pitch is user-owned sharing, that coarseness is the ceiling on every application's design.

**Willow's answer is Meadowcap** (spec *Final* 2025-11-21, per Track C §3.1): capabilities as a first-class, separately specified object — owned and communal capability flavours, delegation with attenuation, areas of authority defined over the same dimensions the data model syncs. The lesson is about *order of design*: capabilities designed in from the start compose; permissions bolted onto a space do not retrofit into capabilities. **This is the single most relevant precedent for ID**, whose own design (Track C §3.1) already rests on typed-prefix signed delegation chains in `id-core/src/graph/delegation.rs` that predate any Willow adoption — Earthstar is the cautionary tale that validates building the capability layer first, and Track C's record is weaker for not citing it.

### 3.2 Sync compared too much and specified too little

Earthstar sync, in its deployed form, reconciled shares by exchanging documents against coarse filters; two peers that mostly agreed still paid to discover their differences, and there was no precise way to sync *a slice* — one author's documents, one path prefix, a time window — as a unit. At community scale this is a bandwidth and latency tax on every rendezvous, and it makes partial replication (Track B's and Track H's recurring need) a second-class citizen.

**Willow's answer is to make the slice the primitive.** The data model organises entries in a three-dimensional space — **subspace** (author/space dimension), **path**, and **time** — and an *area* is a restriction of that space. Sync (the Willow General Purpose Sync Protocol family, and Willow'25 after it) then performs **range-based set reconciliation** over areas: peers fingerprint ranges, find exactly the ranges that differ, and transfer only those. Capability and sync stop being separate topics: a Meadowcap capability authorises an area, and the sync protocol reconciles exactly that area — which is also the shape Track C §2 needs for capability-filtered graph access that cannot leak outside the querier's authority. Earthstar's inefficiency is thus not a performance footnote; it is *why* Willow's data model is three-dimensional at all.

### 3.3 Newest-wins hid the time dimension instead of modelling it

Earthstar's rule — for (path, author), the document with the greatest author-supplied timestamp wins — makes time an invisible tie-breaker resting on author clocks. Willow promotes time to an explicit, queryable dimension of the entry space: history within an area is retained and addressable rather than collapsed by arrival of a newer write. For ID, whose journals (Track B §5) and versioning questions (Track I §2) both turn on reasoning about superseded states, the precedent cuts in favour of Track C's instinct to keep entries and derive views, rather than overwrite and forget.

### 3.4 One implementation's format vs a protocol family

Earthstar was a spec, but in practice one implementation's behaviour *was* the spec in several corners. Willow is specified as a family of separable documents (data model; Meadowcap; sync; drop format for offline archives; confidential sync) with independent statuses — Track C §3.1's table is precisely a map of that family. The meta-lesson lands directly on ID's own situation: Track C recommends adopting Willow *semantics* behind ID's own adapter rather than importing `iroh-willow` (pinned to legacy iroh 0.34 / redb 2.0). Earthstar's history is the evidence that this is the right way to inherit from this lineage — semantics outlive implementations; pin your design to the former.

## 4. Consequences for ID, collected

1. **Capability-first is validated by a full system lifecycle, not just by theory.** Earthstar (space-level control, permissions later) → Willow (Meadowcap as a founding spec) is the before/after. ID's delegation-first spine is on the right side of this history; Track C §3.2's layering should cite Earthstar as its negative example.
2. **Design sync and authorisation over the same area abstraction.** Willow's areas serve both Meadowcap and range-based reconciliation. ID's `id-sync` (1D range sync today, per Track C §3.1) and its capability-filtered query (§2) are currently separate designs; the Earthstar→Willow transition suggests they converge better as one area/range abstraction viewed from two sides.
3. **Deletion and ephemerality are requirements users state out loud.** Earthstar advertised "actually delete stuff" as a headline feature of a *signed, replicated* store — the demand does not go away because the data structure dislikes it. This is the same pressure the companion supplement (journal append-only precedents, annotation A4) finds in Hypercore's verified truncate. ID's graph and journal designs both currently lack a retention position; two independent lineages in this programme's scope grew one under pressure.
4. **Fund the boring layer.** Earthstar was grant-funded community infrastructure (NGI Assure), and Willow is spec work by a small team (worm-blossom). The lineage's survival strategy — open specs, multiple implementations, separable documents — is the part ID already imitates by adopting semantics behind adapters; it is worth naming as a deliberate inheritance, not an accident.

## 5. Annotations on Track C

- **C1 — §3.1's Willow row understates its own evidence.** The row's adoption posture ("Adopt Data Model + Meadowcap + WGPS Semantics; Do NOT Import Legacy `iroh-willow` Directly") is well supported by the crate-version facts the row gives. The *design* support — that this community has already replaced one system whose semantics were entangled with its implementation, and specified the successor so others needn't repeat that — lives in the Earthstar history and is absent from the record. This supplement supplies it; the posture stands, better evidenced.
- **C2 — §3 is silent on deletion/ephemerality in the Willow line.** Track C covers Willow's data model as entries-in-areas but does not discuss what the lineage learned about deletion (Earthstar: a headline feature) — while ID's own retention question is open in at least two other tracks (B §5 journals, I §2/§8 versioning and backup). Flagged here as a cross-track gap for a follow-up; not resolved by this supplement.

## 6. Sources (all re-verified live, 2026-12-09)

- S1 — Earthstar project site (purpose, feature list incl. deletion and ephemeral documents, NGI Assure funding): https://earthstar-project.org/
- S2 — Earthstar implementation repository: https://github.com/earthstar-project/earthstar
- S3 — Willow protocol site and spec family: https://willowprotocol.org/
- S4 — Willow Data Model spec (areas: subspace, path, time): https://willowprotocol.org/specs/data-model/index.html
- S5 — Willow Rust implementation (`willow_rs`: `willow-data-model`, `meadowcap`, `willow25`): https://codeberg.org/worm-blossom/willow_rs
- Internal — Track C record §3 (annotated text; spec statuses and crate versions as verified there on 2026-12-02): [`../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md); Track B §5 and the companion supplement [`../2026-12-09T17-31-00Z_research_supplement-journal-append-only-precedents/README.md`](../2026-12-09T17-31-00Z_research_supplement-journal-append-only-precedents/README.md) for the retention cross-reference (annotation A4 there, C2 here).

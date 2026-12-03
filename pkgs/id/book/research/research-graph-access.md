# The graph layer: access, live query, and object-capability interop

_Track C of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d` plus the Track H chapter branch. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). This chapter builds on [`research-graph.md`](research-graph.md) (what a disconnected node can say about the graph — names, offline availability, historical reads, index withdrawal) and Track E's transport audit ([`research-transports.md`](research-transports.md)); it does not repeat them. Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

## The answer first

- **Graph access today is cursor-paged, grant-checked, and read-mostly from outside.** The store serves triple queries through internal cursors bound to a query and a frontier (`crates/id-core/src/graph/cursor.rs`), note-link projections check both endpoints before serving (`crates/id-store/src/note_links.rs`), and federation already has a query-grants slice that distinguishes unstated, partial and complete results within scope (`crates/id-sync/src/federation/slices/b17_query_grants.rs`). The contracts research-graph.md proposed — check authority on every served page, including resumed and historical reads — are the right ones and are partially implemented in exactly that shape.
- **Live query does not exist.** No subscription, subscribe verb or delta feed appears in the sync federation slices or anywhere else in the book or crates at this revision (searched firsthand). Every consumer polls or re-reads. Track F's live-query apps (IDEA-0486) and Track H's query-fan-out cliff both wait on this one mechanism, and it must be designed capability-first: a subscription is a standing query grant with a frontier, not a socket with a filter bolted on.
- **Creating objects and links from outside an app is the second gap.** Apps act on the graph through their world's host; a tool, agent or another app has no general, capability-scoped create/link surface. The curator kinds of Track F (IDEA-0487) need it, with provenance that travels with the created object.
- **The OCAP interop design is a layering, not a merger.** ID should not adopt p2panda, Willow or Goblins as its core. It should treat each as a _dialect at a boundary_: p2panda-style operation logs as an import/sync dialect (the `id-import-*` crates are the existing precedent), Willow's capability-scoped range sync as the model for peer replication scopes, and CapTP's sturdy-reference discipline as the rule for how ID capabilities travel over foreign transports. The sections below assign each layer and name where capabilities are minted, attenuated and revoked in each.

## Graph access: what exists, what hurts

**Reads.** The graph is triples with typed links; queries run against a frontier (a position in the graph's history), which is what makes as-of reads and reproducible answers possible. Cursors bind query + frontier + offset, so a paged read is a resumable, checkable act rather than a stream of hope. The discipline research-graph.md recorded still defines correctness here: authority and retention are re-checked on every externally served page, because a cursor obtained before a removal must not disclose the next page after the removal is learned.

**What hurts** (each item is a reading of the current shape, not a benchmark):

1. **No live query** — see above. Polling consumers each re-run the query and diff, which is the query fan-out cliff (Track H, Cliff 2) arriving through the back door: N pollers × full result sets, with no shared work.
2. **No external write surface.** Creation from outside an app routes through whichever app owns the namespace, or does not happen. There is no scoped "create objects of kind K in namespace N, with my provenance" capability an agent can hold.
3. **Query expressiveness is internal.** SQL/PGQ as a capability boundary was proposed in the corpus long ago (IDEA-0003: graph query is a capability, not a store login; table queries carry a sensitivity classification), and Track B owns the Falcor-style path-query evaluation. What Track C adds is the composition rule below — whichever surface wins, it inherits the same grant semantics.
4. **Schema evolution is per-reader.** Objects carry kinds; readers tolerate what they know. There is no recorded contract for what a query returns when the graph holds three versions of a kind — Track I owns versioning generally; the query layer's obligation is narrower: a query answer must name the schema versions it was evaluated against, so two readers can tell why their answers differ.

## The composition rule: a query is a capability use

The prompt's rule — a query must never become a capability leak — becomes four concrete obligations, each already half-present in the codebase and worth stating as one contract:

1. **Filter at serve time, per page.** Results are filtered by what the querier may see at the moment each page is served (the note-links both-endpoints check is the model), never once at query start. A grant revoked mid-pagination changes the remaining pages.
2. **Completeness is part of the answer.** The b17 federation slice already returns unstated / partial / complete within scope. Every query surface inherits this: an answer that silently omits what the querier may not see is indistinguishable from a complete answer, and that ambiguity is itself a leak (it teaches the querier that asking differently changes totals). Counts, totals and aggregations are computed over the _visible_ set and labelled as such.
3. **Existence privacy for direct lookups.** A lookup for an object outside the grant returns the same public outcome as a lookup for a nonexistent object (research-graph.md's accepted rule); placeholders inside an already-visible document may preserve intra-grant equality without exposing target IDs or remote totals.
4. **Subscriptions are grants with frontiers.** A live query is minted like a delegation (attenuated, expiring — the `id-caps` agent-delegation shape), carries its query and frontier, and delivers deltas only while the grant lives. Revocation stops the feed; expiry forces re-minting, which is the moment changed permissions take effect. This makes Track A's leasing lesson (IDEA-0476) load-bearing in the query layer, and gives Track H's fan-out test a concrete mechanism to measure.

## Live query: the design in one page

A subscription request names: the query (same language as one-shot reads), the starting frontier (usually "now", or a named position for catch-up), and the requested delivery shape (full objects, or IDs + changed fields). The host evaluates the query once, records the visible result set's digest, and thereafter delivers deltas as the frontier advances: additions, removals (including removals _by revocation_, delivered as a withdrawal the client cannot distinguish from deletion — research-graph.md's index-withdrawal contract), and changes. Delivery is at-least-once with frontier positions on every delta, so a reconnecting client resumes from its last position or is told to re-snapshot (the gap rule from the offline contract: a gap invalidates the readiness claim, never silently heals). Rate limits are part of the grant: a subscription whose delta rate exceeds its budget is throttled with a visible marker, not dropped silently. _Inference:_ this is implementable over the existing cursor machinery — a subscription is a cursor that advances itself — but no such code exists today, and the fan-out cost is exactly Track H's Cliff 2 test.

## Creating objects and links from outside an app

The external write surface, stated as a capability shape (Track F's IDEA-0487 is the consumer):

- A **create grant** scopes: namespace(s), object kinds, link kinds, a creation quota, and an expiry. It is minted by the namespace's authority, attenuated from the minter's own rights, and revocable like any delegation.
- Every created object carries **provenance that travels**: creator identity, grant ID, creating app/tool, and time — recorded in the object, not only in the creator's journal, because the object's other readers were never in the creator's world.
- Links follow the both-endpoints rule in reverse: creating a link requires visibility of both endpoints under the creator's grants, so a link can never become a side channel that reveals an invisible object's existence to the link's readers — readers of the link still pass the serve-time filter.
- Deletion is a separate grant from creation, and retraction of a created object by its creator is distinct from deletion by namespace authority; the graph keeps the distinction research-graph.md specified for visible supports (retracting one support removes its attribution; revoking the final visible support removes the edge).

## OCAP interop: which layer does what

ID's capability spine is its own (`id-caps`, `id-grants`): providers classified by purity, grants as signed objects, delegations attenuated and expiring. The interop question is not whether to replace it — it is how ID capabilities and data cross into three neighbouring systems that each solved one part of the problem well.

| System | What it actually is | The layer ID should take | Where capabilities live in it |
| --- | --- | --- | --- |
| **p2panda** | Local-first data sharing: signed operations appended to per-author logs, documents formed by reducing operations; sync between peers | A **sync/import dialect**: a crate in the `id-import-*` family that translates p2panda documents ↔ ID graph objects, preserving author signatures as provenance | p2panda itself is authentication-first (authors sign operations); authorisation is application-level — which is why it maps to ID provenance, not to ID grants |
| **Willow** (Earthstar lineage) | Sync protocol over 3D ranges (subspace, path, time) with capability-based access (Meadowcap: capabilities scoped to ranges, delegatable) | The **model for peer replication scopes**: ID's partial-replication grants (grant-scoped manifests, scope exits — research-graph.md) already rhyme with Willow's areas of interest; adopt its range vocabulary when specifying which subgraph a peer may sync | Meadowcap capabilities are the closest existing relative of ID's query/replication grants: attenuated, range-scoped, expiring in effect through scope. The interop point is a translation between Meadowcap-style range capabilities and ID grants at the sync boundary, with the narrower of the two winning |
| **Spritely Goblins / CapTP** | Distributed object programming: live object references across machines, promise pipelining, sturdy references for offline designation, petnames for human naming | The **discipline for live references**: when an ID capability must be exercised by a remote party over a session (Track E's transports), CapTP is the reference semantics — a capability travels as a reference whose authority is the connection + the reference, never as a bearer string in a payload | CapTP references are minted per connection, attenuated by facet objects, and revoked by severing or by a revoker facet — the pattern ID's per-transport capability carriage should mirror |

**The interop design, concretely:**

1. **System of record stays ID.** The graph, journals and grants remain authoritative. Foreign systems appear at boundaries (import, sync, live session), each with a translation whose provenance is recorded. This is the `id-import-atproto` / `id-import-notion` precedent generalised from documents to protocols.
2. **Minting** happens only in ID, by existing authorities: namespace authorities mint create grants; world hosts mint join and query grants; owners mint delegations. No boundary translation mints — a p2panda author's signature becomes provenance evidence, and an ID grant is issued (or not) by ID's own rule for trusting that author.
3. **Attenuation** is monotonic across every boundary: a translated capability is the intersection of the foreign scope and the ID grant it maps to (a Meadowcap range ∩ the ID replication grant; a CapTP facet ∩ the session's join capability). Intersection, never union, is the whole rule.
4. **Revocation** has two honest strengths and the design must say which applies: within ID, revocation is a graph fact other ID hosts can check; across a boundary, revocation propagates at sync speed, and a disconnected peer's copy is evidence of what it knew (research-operations.md's custody vocabulary). High-assurance profiles may require a fresh policy proof and must fail closed until they have one (research-graph.md's Zanzibar lesson); ordinary profiles accept the staleness and label it.
5. **Petnames are the human layer everywhere.** Names resolve locally first (my petname for a person/world beats an upstream opinion, which beats a registry default — Track B's namespace design), and no transport or translation ever carries a petname as if it were a global name. This is the FidoNet lesson from Track A, restated as a protocol rule.

## Reflection: what a routine user would want next

- **After 3 months**: a dashboard that updates itself — the first live-query app — instead of a refresh button, and answers that say "partial" when they are partial.
- **After 1 year**: agents and tools that file, link and curate in their graph under grants they can inspect and revoke, with provenance on everything those agents made.
- **After 2 years**: a world shared with a friend whose tools live in another system (a p2panda app, a Goblins service) without either side giving up its capability rules at the border.
- **After 5 years**: the boundary translations as boring infrastructure — interop nobody thinks about, because the intersection rule never once silently widened a grant.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0508 to IDEA-0515. (Renumbered from 0500–0507 at merge time: Track B landed first at 0492–0499 and Track H took 0500–0507; merged assignments stand.)

| ID        | Idea                                                                                                                                                     |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0508 | Live query as a minted grant: query + frontier + delivery shape, expiring and revocable, deltas labelled with frontier positions; revocation-withdrawals indistinguishable from deletions. |
| IDEA-0509 | The query composition contract: serve-time per-page filtering, completeness labels on every answer, aggregations over the visible set only, existence privacy for direct lookups. |
| IDEA-0510 | External create/link grants: scoped by namespace, kind and quota, expiring; provenance recorded in the created object; link creation requires visibility of both endpoints. |
| IDEA-0511 | Query answers name the schema versions they were evaluated against, so divergent answers between readers are explainable.                                |
| IDEA-0512 | A p2panda import/sync dialect crate in the id-import family: documents ↔ graph objects, author signatures preserved as provenance, never as grants.      |
| IDEA-0513 | Adopt Willow's range vocabulary for replication scopes, with a Meadowcap↔ID-grant translation at the sync boundary that intersects scopes, never unions them. |
| IDEA-0514 | CapTP discipline for live cross-transport capabilities: per-connection references, facet attenuation, revocation by severing or revoker facet.          |
| IDEA-0515 | Petnames as a protocol rule: local petname > upstream opinion > registry default, and no boundary translation carries a petname as a global name.        |

## Candidate issues

Checked against open issues on 2026-12-03: IDEA-0003's SQL/PGQ boundary and the #5800 partial-replication design cover adjacent ground; no open issue covers live query, external create grants, or the OCAP boundary translations. Recorded for Phase 2 filing under the track protocol; this lane files none directly.

1. **Live query** (IDEA-0508, IDEA-0509): design + first implementation over the cursor machinery, with Track H's query fan-out test as its acceptance evidence.
2. **External create/link grants** (IDEA-0510): the capability shape Track F's curator kinds consume.
3. **OCAP boundary translations** (IDEA-0512 to IDEA-0514): one design issue, three dialects, the intersection rule as the invariant under test.

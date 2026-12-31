# Graph access, live query, and OCAP: who may ask the graph what

_Track C of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

> **Status update (2026-12-26):** Several graph-access primitives noted as missing in the 2026-12-03 snapshot below have since landed as library modules in `pkgs/id/crates/`: live query subscriptions with support-counted retractions in `id-core/src/graph/live_sub.rs` (`LiveSubHost`), `id-core/src/graph/live_query.rs` (`QueryFeed`, `SubQuerySpec`, `SyncFeedDriver`; `IDEA-0505`, #21460), and `id-store/src/graph_live_feed.rs` (`GraphIndexLiveAdapter`, `AuthorizedSubscription`, `CommitDispatch`); capability-scoped, audited path-set reads in `id-core/src/graph/path_set.rs` (`GraphPath`, `PathSetRequest`; `IDEA-0498`, #23395), `id-core/src/graph/path_scope.rs` (`ScopedSource`, `HiddenHops`; `IDEA-0571`, #22904), and `id-core/src/graph/read_audit.rs` (`AuditedSource`, `ReadAudit`, `DEFAULT_CAPACITY`; `IDEA-0502`, #22904); and per-reader authorization / separate content-vs-authorization history cuts in `id-core/src/reader_policy.rs` (`ReaderPolicy`, `Operation`, `Freshness`; `IDEA-0188`, #22254) and `id-core/src/history_read.rs` (`HistoryGate`, `HistoryCursor`, `HistoryRefusal`; `IDEA-0333`/`IDEA-0319`, #22966). End-to-end host/shell query-capability wiring (`IDEA-0500`), per-namespace revocation-freshness contracts (`IDEA-0503`), and Willow area-of-interest comparison fixtures (`IDEA-0504`) remain follow-up work.
>
> **Status update (2026-12-31, `main` at `20e5437a`):** All three follow-up items named at the end of the 2026-12-26 note above now have landed Rust library modules and comparison fixtures on `main`: (1) attenuated query capabilities (`IDEA-0500`, #18873) in [`pkgs/id/crates/id-caps/src/query_cap.rs`](../../crates/id-caps/src/query_cap.rs) (`QueryCap`, `serve`), [`query_cap_terms.rs`](../../crates/id-caps/src/query_cap_terms.rs), and [`query_ceiling.rs`](../../crates/id-caps/src/query_ceiling.rs); (2) per-namespace revocation-freshness contracts (`IDEA-0503`, #23396) in [`pkgs/id/crates/id-caps/src/revocation_freshness.rs`](../../crates/id-caps/src/revocation_freshness.rs) and [`pkgs/id/crates/id-core/src/graph/read_freshness.rs`](../../crates/id-core/src/graph/read_freshness.rs) (`FreshnessContract`, `PositionToken`); and (3) Willow area-of-interest vs. B09 scope comparison fixtures (`IDEA-0504`, #23072) in [`pkgs/id/crates/id-sync/tests/aoi_vs_b09_scope_fixture.rs`](../../crates/id-sync/tests/aoi_vs_b09_scope_fixture.rs) alongside [`pkgs/id/crates/id-core/src/cap_area.rs`](../../crates/id-core/src/cap_area.rs). End-to-end host/shell runtime wiring remains follow-up work.

## The answer first

ID's graph access problem is not expressiveness — it is **authority over a moving graph**. Three positions, each grounded in code that already exists:

- **A query is a capability, not a connection.** `id-pg` already treats graph query as a translation-and-refusal boundary, and the federation layer already issues _query grants_ (`b17_query_grants.rs`) that scope what a signed response may claim — unstated, partial, or complete within scope and policy. The general rule this track proposes: every graph read, local or federated, runs under a grant-shaped boundary that names the namespace, the frontier, and the completeness it may assert. There is no ambient "connected to the store" read path worth keeping.
- **Live query is a subscription to journal positions, not a trigger on tables.** `id-store` already has resumable stream subscriptions (`stream_subscribe.rs`): validated folds over records, a format version, cancellation, and a defined "at head of live stream" state. A live query should be exactly that shape — a declared query plus a journal position, resumed after disconnect, with results that carry the position they were computed at. Anything weaker (poll loops, change-data-capture off a store's internals) breaks the moment a namespace changes store profile (Track B).
- **OCAP is the delegation shape ID already implements; name it and finish it.** `id-caps` has agent delegation, quota ledgers, majority rules and ceiling audits — object capabilities in everything but the programme's vocabulary. The prior art (Spritely, Willow, p2panda-auth) agrees on the load-bearing details ID already has: capabilities are unforgeable references, attenuation only shrinks, and revocation is a freshness statement, not a global fact. What is missing is the _composition_ story: a capability that names a query (read this graph slice, live, until this position) rather than a method on an object.

What already exists and can carry this:

- **Query grants with signed completeness** in federation (`b17_query_grants.rs`): a response distinguishes unstated / partial / complete _within scope and policy_, and a signed partial response stays partial after local indexing.
- **A graph cursor that binds a query and a frontier** (`id-core/src/graph/cursor.rs`), with authority re-checked on resume in the proposed navigation contract.
- **Resumable subscriptions** with validated folds (`stream_subscribe.rs`) and a media-stream subscription in production shape (`media.rs`).
- **p2panda in the dependency graph for real**: `p2panda-core`, `p2panda-store`, `p2panda-auth` (git-pinned) and a vendored `p2panda-sync` are compiled by `id-sync` — the log-structured, capability-aware sync neighbour is already in the tree, not a candidate to evaluate from outside.
- **Delegation machinery in `id-caps`**: `agent_delegation.rs`, `agent_majority.rs`, `ceiling_audit.rs`, `account_quota.rs` — attenuation and audit exist; they are not yet wired to graph reads.

What is missing:

- A grant-shaped boundary for _local_ graph reads matching the federated one.
- A live-query declaration: query + frontier + position-stamped results, as a first-class object an app can hold.
- Query capabilities: attenuated, delegable references that name a query slice rather than a store or a method.
- A stated revocation-freshness contract for graph reads (how stale a policy view may be before a read must fail closed or report its freshness).
- Any use of Willow's area-of-interest sync in ID's own exchange; today Willow appears as prior art in the graph chapter, while the native exchange is B09 anti-entropy over implicit-trust links.

## What exists today

### Federation already thinks in grants

The partial-replication design specifies a grant-scoped manifest, issuer epoch, selective reference rewriting and scope exits; the query-grant slice signs responses with an explicit completeness claim. The disconnected-graph chapter ([research-graph.md](research-graph.md)) draws the correct consequence: the issuer's assertion of completeness, the receiver's actual materialisation, and current permission to serve are three different facts, and a system that conflates them will lie to its users in exactly the cases (offline, partially synced, recently revoked) where honesty matters most. Track C's claim is that this is not a federation special case — it is the shape of _all_ graph access in ID, and the local read path should be brought under the same discipline before more surfaces grow ambient reads.

### Cursors bind query and frontier

An internal graph cursor binds a query and a frontier and stores an offset; visible note-link projections check both endpoints; deletion has distinct evidence states including local physical deletion. The proposed navigation contract adds the rule that matters for OCAP: on resume, recheck authority — a cursor obtained before removal from a group must not disclose the next page after this node learns of the removal, and possession of a cursor supplies no independent authority. (That contract is proposed, not yet implemented — this track records it as the acceptance shape, IDEA-0501.)

### Subscriptions are resumable and validated

`stream_subscribe.rs` is the live-query substrate already in the tree: subscriptions fold records that are validated against the subscription's terms, carry a format version, support cancellation, and define terminal and at-head states. `media.stream` shows the pattern at a product surface. What neither does yet is subscribe to a _query result_ — the fold is over a stream, not over "the answer to this declared query, as the journal advances". Differential-dataflow-style retractions (adopted as prior art in the graph chapter for derived facts) are the semantics that gap needs: a live query emits insertions and retractions with attributed support, so retracting one support removes its attribution and keeps an edge another support still backs.

### p2panda and Willow: one in the tree, one on the shelf

p2panda's model — append-only logs per author, operations addressed by hash, auth as a capability layer over group membership — maps closely onto ID's journal-per-world shape, and `id-sync` already depends on its core, store, auth and (vendored) sync crates. Willow contributes the two ideas p2panda does not centre: _areas of interest_ (a sync subscription is a declared subspace range, not "everything") and a _confidential_ sync protocol designed so peers do not learn entries outside the negotiated area. The graph chapter already adopts Willow's restartable-checkpoint lesson and defers protocol framing pending measurements. This track sharpens the deferral into a question with an oracle: compare B09 anti-entropy against an area-of-interest exchange _inside a permitted scope only_, on disclosed-fields transcripts (IDEA-0504) — the same fixture shape the graph chapter proposes for peer-class metadata entitlement.

## The prior art, one by one

### Spritely and the OCAP lineage

Spritely (Goblins) is the modern statement of object capabilities for distributed, adversarial settings: references are unforgeable, authority flows only by introduction, and attenuation is the normal way to share less than you hold. **Steal:** the discipline that a capability to _a query_ is an ordinary object — it can be handed to an app, attenuated (narrower namespace, earlier frontier ceiling, expiry), and its use audited — rather than a token string interpreted by a server. **Avoid:** importing a runtime; ID's capability registry and grant machinery are the local embodiment, and a second object system would fork them. The `id-caps` ceiling audit is the piece most OCAP systems lack and ID already has; wiring it to graph reads (IDEA-0502) is higher-value than any import.

### Zanzibar and the freshness problem

Google's Zanzibar separates content positions from authorization positions ("zookies") precisely so a read can state _the policy view it was checked against_. The graph chapter adopts the same split for ID. **Steal:** the position token as a user-visible freshness statement on sensitive reads. **Avoid:** Zanzibar's centralised consistency assumption; an isolated peer cannot attest to global revocation freshness, so ID's honest answer is a _declared freshness contract per namespace_ — serve with the position you have, name it, and fail closed only where the namespace's profile demands a newer proof (IDEA-0503).

### Live query systems: RethinkDB, Firebase, Meteor, differential dataflow

Changefeeds (RethinkDB), listener snapshots (Firebase), and Meteor's livedata all converge on the same product shape — subscribe to a query, receive a consistent initial snapshot plus an ordered change stream — and all three struggle with the same two failures: unbounded server-side subscription state, and clients that cannot tell a complete answer from a partial one. ID's substrate answers the second failure better than any of them (signed completeness, position-stamped results) and must answer the first with the tools it already has: subscriptions are journal folds with quotas (`account_quota.rs` exists in `id-caps`), so a live query's cost is attributable to a capability holder from the start. **Steal:** snapshot-then-changes as the only live-query contract. **Avoid:** per-client server state with no quota or expiry — the failure mode that made changefeeds an operational hazard upstream.

### GraphQL subscriptions and the Falcor join

Track B adopts Falcor's path-set reads for one-shot graph access; the live version of the same idea is a path-set _subscription_ — the client names the paths it is watching, the host resolves and re-resolves them as the journal advances. GraphQL subscriptions in the wild mostly degenerate into "re-run the query on any change", which is the poll loop with better marketing. The path-set form is strictly better for ID because the watched set is enumerable, quota-able and attenuable — it is a capability-shaped object (IDEA-0500).

## The composition that is missing

Each piece exists; the join does not. A **query capability** (IDEA-0500) is the join: an unforgeable, attenuable reference naming {namespace, declared query or path-set, frontier ceiling, freshness contract, expiry, live-or-one-shot}. Holding it is the whole authority to run that read; the store never sees an ambient credential; results carry their journal position and completeness claim; delegation attenuates and is ceiling-audited. At 3 months a user wants to hand an app "watch my shared map" without handing it their store; at 1 year, to audit what they handed out (the ceiling audit becomes a user surface); at 2 years, to revoke and _know the freshness terms_ under which the revocation propagates; at 5 years, to re-check a 5-year-old delegated read against the journal and get the same answer or an honest retraction. That is the reflection this track leaves for the aggregation phase: graph access is where ID's capability story either becomes the product, or remains an internal discipline users never see.

## Inventory entries added by this track

IDEA-0500 to IDEA-0505, appended to `idea-inventory.toml`: query capabilities as the graph-access unit (0500), cursor-resume authority recheck as an implemented contract (0501), ceiling audit wired to graph reads (0502), per-namespace revocation-freshness contracts (0503), the area-of-interest vs B09 scoped comparison fixture (0504), and live queries as declared query + journal position with attributed retractions (0505). Numbering follows this lane's Track B entries (IDEA-0492–0499, PR #18824) and renumbers on rebase if a sibling track lands first, per the standing protocol.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm ABI v1 & native stdio platform:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm guest contract (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.

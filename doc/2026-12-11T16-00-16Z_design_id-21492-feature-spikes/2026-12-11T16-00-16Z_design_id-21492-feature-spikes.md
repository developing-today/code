# Issue #21492: Design spikes for creator authoring, offline deltas, and pure-world reflection

- Status: draft
- Date: 2026-12-11T16:00:16Z
- Roadmap item: none
- Issues: [#21492](https://github.com/developing-today/code/issues/21492), [#6282](https://github.com/developing-today/code/issues/6282), [#5674](https://github.com/developing-today/code/issues/5674), [#13880](https://github.com/developing-today/code/issues/13880)
- Source research: [Phase 1 Track A](../2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md), ideas `IDEA-TA-06`, `IDEA-TA-10`, and `IDEA-TA-13`.

## Intent

Issue #21492 combines a read-only Inspector, Glk-style semantic I/O and a portable snapshot profile with three supporting design spikes: a creator authoring gradient, offline `IDBUNDLE` delta sync, and Croquet-style input reflection. This record settles the boundaries and observable checks for those three spikes. It does not claim that the Inspector or the Glk/Quetzal work is implemented.

The repository already has a semantic presentation tree with text fallbacks, a versioned program-state snapshot envelope, signed graph journals, `IDBUNDLE` work, capability-scanned world programs, and pure-world profiles. The proposals below build on those mechanisms rather than adding parallel persistence, scripting, or authority systems.

## Design

### 1. Five-tier creator authoring gradient (`IDEA-TA-06`)

Keep one world and one capability model across the five entry levels:

1. **Browse and play:** read a published world under its existing grants.
2. **Annotate and post:** add signed graph notes or posts through the normal writer-set and moderation checks.
3. **Customize layout and tilesets:** edit `id-layout` state and attach validated, content-addressed asset patches through declared slots.
4. **Build declarative behavior:** author loop-free trigger rules and visual passage graphs; validate them into a bounded typed representation.
5. **Fork pure Roc source:** inspect and fork source only when the program's purity and capability profile permits it; rescan the resulting program before it can be shared or run.

**Decision:** Tier 4 uses a finite declarative rule representation with explicit triggers, predicates, targets, and effects. It has no general recursion, dynamic evaluation, or ambient capability access. Its evaluator must prove a finite upper bound from rule count and per-event limits. Tier 5 remains ordinary typed Roc source and goes through the same static capability and resource checks as other programs. Lower tiers edit data or that bounded rule representation; they do not silently mutate a running program image.

The common seam is a versioned authoring artifact that names its world/source revision, tier, capability requirements, resource budget, and content-addressed inputs. A change promoted to a higher tier creates a new signed revision. Existing worlds retain their current revision until an explicit update is accepted.

**Alternatives considered:** A new unrestricted softcode VM would simplify authoring but repeat injection, runaway-loop, and capability-escalation problems. Jumping directly from visual editing to arbitrary source would create a usability cliff. The finite rule layer preserves gradual access while keeping the runtime model singular.

**Verified when:** one conformance fixture expresses the same bounded interaction at tiers 3, 4, and 5 and produces the same observable state transition; static capability scan rejects an undeclared effect; the rule evaluator refuses any artifact whose worst-case rule and effect count exceeds its budget; a revision round-trip preserves its source and asset digests.

**Implementation dependencies:** `id-layout`, asset-slot declarations, pure Roc program profiles, `id-caps::used_caps`, and signed world revisions. Do not start the tier-4 editor until the typed rule representation and its totality test are pinned.

### 2. FidoNet/QWK `IDBUNDLE` delta sync (`IDEA-TA-10`)

Treat a delta packet as a deterministic transfer from a receiver's declared causal frontier to a chosen target frontier. The new profile adds a signed canonical export descriptor identifying the source world, base and target frontiers, included record identities, and required content hashes. Relay-specific signed hop receipts travel in a separate envelope alongside the descriptor; relays append receipts without changing the descriptor, original records, or referenced blobs. The profile uses the existing `IDBUNDLE/1` archive only as an integrity-checked container: that format hashes its manifest and payloads but does not authenticate its plain-text `author` field or define graph-history semantics.

**Decision:** Add delta generation as a versioned entry profile over `IDBUNDLE/1`; keep existing `id-env/1` carrier entries unchanged. A bundle with a genesis base is the bootstrap form, so both bootstrap and delta share one closure and verification path. Include the complete causal predecessors needed to replay each selected record, and deduplicate by stable record identity. Import verifies the canonical export descriptor, relay envelope and receipt chain, record signatures, writer-set authority, blob digests, and closure before applying anything. An unknown base, missing predecessor, invalid hop, oversized packet, or mixed-world closure is rejected without partial import.

Reader watermarks remain reader state, separate from authored event history. A `.REP`-style reply packet contains new signed records plus its base frontier; it does not overwrite or infer a reader's local cursor. When the receiver cannot provide a trustworthy frontier, use the genesis-base form rather than guessing a delta.

**Alternatives considered:** Creating a separate ZIP/QWK wire container would duplicate `IDBUNDLE/1` framing and digest checks, while reusing `IDBUNDLE/1` without a typed entry profile leaves causal meaning unspecified. Sending only records newer than a scalar counter is smaller but loses multi-writer causal history. A vector of per-writer frontiers is the minimum base that preserves independent writers.

**Verified when:** two peers with the same frontier and target produce byte-identical canonical export descriptors; relay envelopes are verified separately and are byte-compared only when their receipt histories match; importing the delta twice is idempotent; a genesis-base packet and an incremental packet converge to the same graph and blob closure; truncated, altered, replayed-through-a-loop, missing-predecessor, and over-budget packets fail before journal mutation; an unauthenticated `author` label never substitutes for record or relay signatures.

**Implementation dependencies:** the existing `id_core::idbundle::IdBundleV1` container and digest verifier, ID-ENV's `id-env/1` carrier profile, signed journal frontier APIs, writer-set admission, blob digest verification, and relay hop authentication from `id-sync`. The export descriptor, closure rules, and atomic world import are new work; keep `#13880` and `#5674` as the transport/graph integration owners.

### 3. Croquet-style input reflector (`IDEA-TA-13`)

Offer an optional sequencer for pure and journal-pure worlds only. The reflector accepts an authenticated input for a leased session, assigns it a monotonically increasing sequence and virtual tick within a world epoch, and forwards the exact ordered event to peers. It does not run guest logic, choose outcomes, or hold hidden world state. Each peer runs the same pinned program and dependency closure against that ordered input stream.

Late join uses a state snapshot at tick `T`, labelled with the world epoch, program and dependency digests, journal frontier, and state digest, followed by the ordered tail after `T`. The joining peer verifies the snapshot and replays the tail before it is admitted to the live input stream. Peers periodically compare state digests; a mismatch suspends reflective execution and falls back to the ordinary host-authoritative route after preserving the last agreed checkpoint.

**Decision:** Pure worlds are eligible only when they exclude external fetches, private host-only values, wall-clock reads, and unseeded randomness. Journal-pure worlds may consume wall-clock values and unseeded randomness only when those values enter through the sequenced event log, so each peer replays the same recorded inputs. Both profiles exclude external fetches and private host-only values. The host or relay is an ordering service, not an execution authority. Hidden-information games and other impure worlds remain host-authoritative; client replication is never a way to disclose secret state.

**Alternatives considered:** Running a full authoritative simulation on the relay preserves compatibility with impure worlds but does not reduce host compute. Unsequenced peer gossip is cheaper to begin but permits different event orders and divergent state. A global reflector requirement would unnecessarily constrain worlds that need host-only secrets.

**Verified when:** two independent peers replay the same pinned snapshot and ordered inputs to identical state digests; reordering, duplicating, or omitting a sequence is detected; a lost reflector lease starts a new epoch without accepting stale input; an impure or hidden-state program is refused reflective mode; a late join at `T` matches a peer that replayed from genesis.

**Implementation dependencies:** pure/journal-pure program profiles, deterministic execution inputs, world journal sequencing and checkpoint snapshots, session leases, and replicated state-digest comparison. The first implementation should use a single reflector; failover consensus is a later design question.

## Decisions

- Keep all authoring tiers capability-checked and revisioned; no mutable live heap or unrestricted softcode.
- Make the delta packet a transfer over signed journal history and content-addressed blobs, not a second event format.
- Restrict input reflection to worlds whose state is fully reproducible from a pinned program, checkpoint, and ordered public inputs.
- Treat these spikes as independent slices. None is a hard prerequisite for the other two; the issue's Inspector and semantic-I/O acceptance areas remain separate work.

## Alternatives considered

The three ideas could each have received a separate issue and design record. This one record keeps the aggregate issue's third acceptance criterion reviewable in one place while preserving separate interfaces, owners, and verification gates. Implementation should still split by feature and file ownership.

## Consequences

The authoring gradient depends on a bounded declarative rule representation and acceptance artifact format. Delta sync depends on receiver frontiers and verified causal closure, with full bundles as the recovery path. Input reflection depends on deterministic execution and exposes state to every participant, so it cannot run hidden-information or impure worlds. Each slice has an observable oracle and can be implemented and reviewed without waiting for the others.

## Open questions

- Which concrete artifact schema will carry authoring tier, rule budget, and revision lineage? Settle this in the tier-4 implementation plan against `id-layout` and the current program bundle manifest.
- Does the existing `IDBUNDLE` receiver expose per-writer frontiers and atomic import at the needed seam? Confirm before choosing a delta wire version; if not, land that journal/frontier slice first.
- What execution profile guarantees bit-identical state across supported Wasm engines, especially for numeric operations? Prove it with cross-engine fixtures before enabling reflector mode beyond a controlled prototype.
- Which actor may renew or replace a reflector lease, and how is a new epoch announced to disconnected peers? Settle in the session-lease implementation design before failover work.

## Verified when

- **Authoring gradient:** the tier-transition and capability/budget fixtures in spike 1 pass.
- **IDBUNDLE delta sync:** deterministic export, duplicate import, causal closure, and loop/tamper rejection fixtures in spike 2 pass.
- **Input reflector:** same-state replay, sequence rejection, lease-epoch fencing, and impure-world refusal fixtures in spike 3 pass.
- The document criterion for #21492 is complete when this record is indexed in `doc/README.md` and linked from the issue's progress note. The Inspector and Glk/Quetzal runtime criteria remain open.

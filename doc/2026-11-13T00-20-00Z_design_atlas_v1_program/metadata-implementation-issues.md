# Metadata implementation issues — Atlas side (#9095 §7)

**Accepted filing set: C-META-01 through C-META-05**, dated 2026-12-04.
Derived from [`metadata-gap-audit.md`](metadata-gap-audit.md); verified issue,
queue and dependency identities are in [filing receipts](metadata-issue-receipts.json).
Parent: #9095; program #9091/#8983. These five issues were created by this
pass, not preexisting duplicate owners.

PM/VFS implementations are **not** refiled; existing owners remain #9073,
#9074, #14177, #18487. Fresh review **unqualifiedly approves C01–C05** and
accepts C-META-06 as one small residual PM projection/conformance parity
item, not another implementation of their landed store/stamp paths.
C-META-07 remains an **unaccepted, unfiled audit proposal** preserved for
its disposition: changed-section/no-restamp already belongs to #12405;
corpus reader dispatch is #19503. Do not file C07 as written.

## Mapped to existing issues

| Existing        | Already covers                                                                                                      | Amendment this program leaves                                                                                                                        |
| --------------- | ------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| #9095           | Design record, doctrine, parking lot                                                                                | Link the five filed Atlas slices from §7.1; no schema change                                                                                         |
| #9073           | PM `fleet gh` create/stamp path (closed)                                                                            | None; PM reader/stamp already landed                                                                                                                 |
| #9074           | PM metadata store + query adapter (closed)                                                                          | None                                                                                                                                                 |
| #14177 / #18487 | VFS `atlas.vfs-location/v1` registry + reader (closed)                                                              | None; the VFS reader proves the projection pattern                                                                                                   |
| #12405          | `classify::review_schema_change`: changed-section selection, skipped unchanged sections and breaking-event handling | Reuse, not duplicate. Corpus version dispatch is #19503; graph closure needs a separately demonstrated gap and input contract before any new ticket. |
| #13527          | Conformance fixture set (closed)                                                                                    | C-META-03 extends its test, does not replace it                                                                                                      |

## ISSUE C-META-01: design(atlas): freeze the Atlas corpus metadata v1 field registry

```meta
parent: #9095
kind: design
size: M
blocked-by: none
relates: #9095, #9097, #14177, #18487
searched: atlas field registry; corpus metadata profile; atlas metadata schema; atlas producer profile; exact-byte metadata identity
```

### Problem

Design note §3.1 requires every surface to publish a versioned registry of
declared fields, types, required/optional status, indexing policy, enum
policy (closed/open) and safety effect. The note says Atlas's registry
"is owned by its corpus producer profile", but no such registry exists.
Without it a reader cannot consistently tell a declared field from an extra.
The three unasserted fixture projections do provide expected values, but the
complete producer field/type/enum registry needed to implement them is absent.

### Scope

One registry annex under
`doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/` (for example
`field-registry-v1.md`). It covers the Atlas item envelope, embed record and
classification record, and it fixes two boundaries the design currently
leaves implicit:

1. **Exact metadata byte boundary.** For a metadata file, the hashed bytes
   are the file bytes unchanged. For a staged row, they are the `meta`
   column's exact JSON text bytes as stored, never a coerced or
   pretty-printed rewrite. PM block extraction stays in the PM reader
   (`fleet gh_metadata`); the Atlas registry must not restate or duplicate
   it.
2. **Historic unversioned encoding.** Today's producer bags
   (`stage_artifact`, `stage_sweep_item`, `stage_classified_artifact`,
   `session_stage`, `repo_docs`, `notes`, `memory`, `reports`) carry no
   envelope version; nested classification records keep their own versions. Record them as one named legacy shape
   ("legacy-unversioned"), with their existing keys and types, and **do not
   invent a version number for them**. A legacy row reads as unversioned/
   unknown-compatibility, not as v0.

Also freeze the V1 enum inventories and policies for `kind`, `area`,
`group`; `sensitivity` stays closed and safety-critical.

### Acceptance criteria

- [ ] Every field in all 7 `atlas-metadata-v1.json` cases is declared with
      path, type, required/optional, index policy and enum policy, or is
      explicitly allowed only in `extras`.
- [ ] `sensitivity` is marked closed with the ladder values and the
      fail-closed rule; `kind`/`area`/`group` each state closed or open.
- [ ] The registry names the exact byte boundary for file and staged-row
      metadata, and states that parsed/reserialized bytes are never the hash
      source.
- [ ] Legacy unversioned producer shapes are documented without a synthetic
      schema version.
- [ ] A reader can decide declared-versus-extra for every key used by the
      fixture and by all eight writer paths (including the three distinct staging writers).

### Tests and oracle

No code. Oracle: the 7 fixture cases plus the §3.1/§3.2 rules as the
reference; cross-check each legacy key against the producer code named in
the audit (`stage.rs:491-501,575-581,839-850`, `session_stage.rs:107-131`,
`repo_docs.rs:82-87`, `notes.rs:227`, `memory.rs:297`, `reports.rs:229`).
A reviewer diff must show every fixture key is covered.

### Out of scope

Reader/writer code; any schema version bump; PM registry (owned by #9074);
VFS location registry (#14177).

## ISSUE C-META-02: impl(atlas): Atlas corpus metadata envelope reader (slice 2)

```meta
parent: #9095
kind: impl
size: L
blocked-by: C-META-01, C-META-04
relates: #9095, #18487, #13527
searched: atlas metadata reader; metadata projection; metadata extras coercion; schema version reader; lossless coercion; metadata version adapter
```

### Problem

No Atlas corpus reader dispatches on `schema_version` and projects
`{schema_version, fields, extras}` through the doctrine. The staging
reader returns `meta` byte-exact but projects nothing, and
`ClassificationRecord::parse` handles only one record shape. The VFS
profile reader (`id_core::vfs_location::project`) is profile-specific and
lives in `pkgs/id`; it must not be stretched over corpus records.

### Scope

New `pkgs/atlas-search/crates/atlas-core/src/metadata.rs`, exported from
`lib.rs`. It reads one Atlas metadata value and returns a projection
object: compatibility status, typed view or partial view, extras after
relocation, and reports. Rules from §3.1-§3.2:

- Dispatch on the carried version. Accept every **published** prior version
  indefinitely. A version newer than the reader is preserved and reported
  unsupported, and does not project (fail-closed); never guess its fields.
- Legacy unversioned rows (C-META-01) read as unversioned, not fabricated
  into v1.
- Preserve unknown fields and enum tokens; relocate declared-field
  mismatches and non-converting values into `extras` with
  `unknown-field`/`unknown-enum`/`type-mismatch`/`unconvertible` reasons.
- Relocation never overwrites: a colliding key appends to
  `extras["$relocated"]` as `{path, value, reason}`.
- Registered lossless coercions only, all-or-nothing; partial conversion
  relocates the whole original value.
- Missing/ill-typed/unknown `sensitivity` resolves to the most restrictive
  ladder value while the original stays in `extras`; this fallback never
  applies to `kind`/`area`/`group`.
- Reads never rewrite the stored bytes and never mint a new artifact ID.

Parsing must be bounded: initial profile budget ≤1 MiB input and depth 32
(counting containers; match the existing PM depth convention), with explicit
budget-exceeded status and original bytes retained. Exceeding a projection
budget never deletes data or widens disclosure. Borrow slices and avoid
whole-document clones per record; test read-boundary integration rather than
assuming today's raw `list_staged_items` is a production search hot path.

### Acceptance criteria

- [ ] All three non-executable fixture cases project exactly to their
      `doctrine_projection`.
- [ ] An unsupported/newer version is reported and not projected; a
      legacy-unversioned row is reported as such, not as v1.
- [ ] Reading any executable fixture case leaves the stored `meta`
      byte-identical and returns the same artifact ID.
- [ ] Unknown optional fields and unknown enum tokens survive a read
      unchanged.
- [ ] Coercion succeeds only when every element converts; otherwise the
      whole value moves to `extras` with `unconvertible`.
- [ ] Deeply nested / oversized input is rejected at the declared bound,
      not stack-overflowed or fully cloned.

### Tests and oracle

Reader owns the property tests (in `metadata.rs` or a sibling test):
(a) unknown fields/enums round-trip; (b) relocation is collision-safe and
`$relocated` keeps both values; (c) coercion is lossless or whole-value
relocation; (d) sensitivity fallback never widens; (e) projection never
changes the artifact ID or stored bytes. Oracles: the fixture
`doctrine_projection` values (golden) and these invariants.

### Out of scope

Fixture assertion and drift guard (C-META-03); producer adoption
(C-META-05); PM body parsing (stays with #9074/fleet).

## ISSUE C-META-03: test(atlas): assert all conformance cases and guard the vendored fixture

```meta
parent: #9095
kind: test
size: S
blocked-by: C-META-02, C-META-04
relates: #9095, #13527
searched: metadata conformance; atlas conformance; doctrine_projection; digest vectors metadata
```

### Problem

`metadata_conformance.rs` skips the three `executable:false` cases and only
round-trips `meta`; it has no drift guard between the vendored fixture and
the design copy, unlike the PM test. The digest vectors also have no
consumer.

### Scope

`pkgs/atlas-search/crates/atlas-core/tests/metadata_conformance.rs` and
`pkgs/atlas-search/fixtures/atlas-metadata-v1.json`:

- Run all 7 cases: the 4 executable cases keep the byte-exact staging
  round-trip; the 3 projection cases assert the C-META-02 projection
  against `doctrine_projection`.
- Add the design-copy drift guard used by the PM test (compare vendored
  bytes to `doc/2026-11-21T.../fixtures/atlas-metadata-v1.json` when the
  checkout has it; enforce the vendored copy in the sandbox).
- Add the digest-vector assertion for the two vectors in
  `doc/.../fixtures/digest-vectors.json`, through the C-META-04 helper.

### Acceptance criteria

- [ ] The test executes 7 cases and fails if any projection expectation
      regresses.
- [ ] Changing either fixture copy alone fails the drift guard.
- [ ] Both digest vectors reproduce byte-exactly.
- [ ] `cargo test --manifest-path pkgs/atlas-search/Cargo.toml -p atlas-core
    --test metadata_conformance` runs the integration target and passes in
      the package Nix sandbox. Assert seven cases ran; a zero-test filtered
      invocation is not evidence.

### Tests and oracle

Golden fixture and digest vectors; the drift guard is the oracle for
copy equality. Conformance owns fixture edits and the guard; the reader
(C-META-02) owns the property tests.

### Out of scope

New cases for unpublished versions; producer tests.

## ISSUE C-META-04: impl(atlas): exact-byte metadata artifact identity (slice 2/6)

```meta
parent: #9095
kind: impl
size: S
blocked-by: C-META-01
relates: #9095, #13527
searched: exact-byte metadata identity; MetadataArtifactId; digest vectors metadata; artifact identity sha256 metadata
```

### Problem

Design §2 defines `MetadataArtifactId = "sha256:" + lowercase hex of
SHA-256(exact metadata bytes)`, and the fixture records two vectors, but no
code computes it. The design also forbids hashing a parsed-and-reserialized
value.

### Scope

A small identity helper in its own `metadata_identity.rs` module (and an
export in `lib.rs`), reused by C-META-02. This lands before the reader so
shared exports have an explicit file-collision ordering. Hash exact bytes only:

- Metadata file: the file bytes unchanged.
- Staged row: the `meta` column's exact JSON text bytes.
- **Never** the parsed-then-reserialized value, never a normalized
  line-ending/whitespace form.
- Different bytes produce a different ID; projection does not re-mint the
  ID, so an item keeps its original ID through any projected view.
- The helper does **not** re-implement PM body/marker extraction. PM block
  bytes are supplied by the PM reader (`pkgs/fleet/.../gh_metadata.rs`);
  Atlas only hashes the bytes it is handed.

### Acceptance criteria

- [ ] Both `digest-vectors.json` vectors reproduce byte-exactly.
- [ ] Reformatting the same semantic object (spaces, key order, line
      endings) yields a different ID; a parsed/reserialized object is never
      accepted as the hash source.
- [ ] A projected read returns the original ID unchanged.
- [ ] No PM marker/fence parsing exists in the Atlas helper.

### Tests and oracle

Golden digest vectors plus an independent SHA-256 reference over generated
raw byte strings; controlled whitespace/key-order/line-ending mutations must
match that reference and must not be normalized. This is not a mathematical
claim that a finite digest is collision-free.

### Out of scope

Signing, signature companions, custody; PM extraction.

## ISSUE C-META-05: impl(atlas): producers write the v1 envelope via one shared writer

```meta
parent: #9095
kind: impl
size: L
blocked-by: C-META-01, C-META-02
relates: #9095, #9097, #18487
searched: atlas producer profile; corpus metadata profile; atlas item metadata; metadata reader
```

### Problem

Every Atlas producer writes an unversioned open `meta` bag, so the corpus
never carries the versioned envelope the reader expects.

### Scope

Two ordered steps in one issue:

1. **Shared writer helper** (in `metadata.rs`): build
   `{"schema_version":1,"fields":{…},"extras":{…}}` from a typed producer
   input, writing only registered fields and putting producer-specific data
   in declared optional fields or `extras`. One implementation, used by all
   producers.
2. **Adapters**, one commit each, for all eight writer paths:
   `stage_artifact` (`stage.rs:491`), `stage_sweep_item` (`stage.rs:575`),
   `stage_classified_artifact` (`stage.rs:839`), session staging, repository
   documents, notes (`notes.rs:227`), memory (`memory.rs:297`), and reports
   (`reports.rs:229`). New/legitimately changed source rows use the helper;
   preserve nested classification records and their versions.
   **No rewrite merely to re-stamp metadata**; staging DDL (`meta TEXT`)
   remains unchanged. All four mutable adapters (notes, memory, reports,
   repo_docs) must compare old legacy bags and new envelopes through the shared
   projection: neither top-level `.get` on envelopes nor repo_docs' whole-meta
   string equality is valid change detection. Compare source text and all
   source-owned semantic fields, including `updated_at`, agent/category/
   importance/sensitivity. An unchanged legacy repo_docs row must not be
   rewritten or have its chunks deleted/reinserted merely to wrap metadata.
   A legitimate source update is not a forbidden restamp.

### Acceptance criteria

- [ ] New rows from all eight writer paths parse through C-META-02 and
      carry envelope `schema_version: 1`, preserving nested classifications.
- [ ] Pre-change rows still read byte-exact and are not rewritten.
- [ ] Each producer's existing tests pass or are updated to the envelope.
- [ ] No producer fabricates a version for the legacy shape and no adapter
      performs a metadata-only rewrite/restamp of an unchanged source row.
- [ ] Re-staging an unchanged source with fixed semantic inputs is idempotent
      and byte-stable. Operational `now` alone does not trigger rewriting.
- [ ] Changed `updated_at`, agent/category/importance/sensitivity metadata
      (with unchanged text) is not skipped for legacy→envelope or
      envelope→envelope updates; tests cover all four mutable adapters.
- [ ] An unchanged legacy repo_docs row retains exact meta bytes, item ID and
      chunk rows after adoption; genuine semantic source changes still update.

### Tests and oracle

Golden fixture per writer path plus a round-trip; legacy/envelope regression
cases in a separate `producer_metadata.rs` integration test (leave C-META-03's
conformance test file to its owner); property tests for semantic-change
recognition and idempotent re-staging. Oracle: the registry (C-META-01) as
field reference plus unchanged source bytes/item/chunk IDs as persistence
oracle.

### Out of scope

Changing what content each producer captures; schedules (#7969); reader
and conformance work already in C-META-02/03.

## ISSUE C-META-06: impl(pm-stack): complete PM Metadata projection and registered coercion

Fresh-review disposition: **accepted as one small residual conformance/parity
item**, not a refiling of #9073/#9074's already-landed store/stamp paths.

```meta
parent: #9095
kind: impl
size: S
blocked-by: none
relates: #9095, #9073, #9074, #16096
searched: pm metadata projection; pm metadata coercion; metadata coercion; metadata version adapter
```

### Problem

PM parse/preserve/reject conformance is asserted, and the current TypeScript
and Rust readers already extract some unknown/malformed values into extras.
Do not reimplement that support. The remaining gap is collision-safe canonical
projection plus explicitly registered coercion and executable projection
expectations; two PM `doctrine_projection` descriptions remain unasserted.
#9073/#9074 are closed and the dedupe audit found no open owner for this tail.

### Scope

`pm-stack/aggregator/src/metadata-store.ts` and the fleet mirror
`pkgs/fleet/crates/fleet/src/gh_metadata.rs`: add registered lossless
coercions (all-or-nothing, round-trip checked), project `extras` per §3.2,
and assert the PM `doctrine_projection` cases. Keep the source object
untouched and keep the artifact ID stable through projection.

### Acceptance criteria

- [ ] Turn both prose PM `doctrine_projection` descriptions into explicit
      expected-object fixtures and assert them in both readers; preserve the
      existing parse/preserve tests and source JSON unchanged.
- [ ] Flatten existing extras without overwriting them; collisions and reserved
      keys follow §3.2's `$relocated` rule and retain every input value.
- [ ] An explicitly registered lossless coercion succeeds; a partly convertible
      value moves whole to `extras` as `unconvertible`. Exercise generic array
      coercion using a named test profile, not by inventing a new PM core field
      or coercing PM `links` from an object into an array.
- [ ] The source `metadata` object is unchanged by a projected read.
- [ ] The existing PM conformance test still passes, including the drift
      guard.

### Tests and oracle

PM golden fixture `doctrine_projection`; property tests in the store test
for coercion totality and immutability. Oracle: the fixture plus the §3.2
rules.

### Out of scope

Atlas envelope (C-META-02); schema version change; hosted durable store
(#16096).

## ISSUE C-META-07: impl(atlas): dry-run metadata compatibility and affected-section planner (slice 5)

**Disposition: not accepted, do not file.** Preserve this proposal as audit
history, not an active implementation spec. #12405 and
`classify::review_schema_change` already implement changed-section selection,
unchanged-section skipping and review provenance; #19503 owns permanent
published-version reading. A first v2 candidate on #9095 must supply its
adapter and any genuinely missing provenance dependency graph then, with an
explicit input contract. No v2 event, new graph or second planner is authorized
or required merely to close the design-and-ticketing starter.

```meta
parent: #9095
kind: impl
size: M
blocked-by: C-META-02
relates: #9095, #12405, #9096
searched: reclassification schema; schema reclassification; affected-section; no-restamp; reclassify everything; metadata compatibility
```

### Problem

§5.1/§5.2 and §7 slice 5 require version adapters, affected-section
selection, a bounded section-by-section review, provenance manifests,
retry/failure states, and no-restamp tests for unchanged sections.
#12405 (closed, D) delivered the classification operation procedure, not
the metadata-version compatibility layer, and nothing open owns this.

### Scope

A side-effect-free planner in
`pkgs/atlas-search/crates/atlas-core/src/metadata_compatibility.rs` with
its own tests, plus export from `lib.rs`. Reuse C-META-02's published-version
reader dispatch; do not build a second reader or publish a new version.
Inputs: an explicit change set, bounded section/dependency inventory,
source bytes/IDs, target profile and review budget. Output: deterministic
selected/unaffected/unsupported sets and a versioned dry-run manifest.

Selection includes changed fields/enums/coercions/interpretations plus their
provenance dependents; use a visited set to handle cycles and enforce the
inventory/budget limit. Record original version/ID, change-set digest,
selection reason, intended review profile, and pending/succeeded/failed/
retryable disposition. Use synthetic next-version adapters only in tests.
The output is a plan, never a receipt claiming an LLM review actually ran.

### Acceptance criteria

- [ ] Published versions use the existing reader; unsupported versions remain
      visibly unsupported. Historic unversioned rows are never stamped v1.
- [ ] Exact affected-section membership matches an independent small-graph
      reference model, including dependency cycles and duplicate inputs.
- [ ] Unchanged sections keep their source bytes, ID and carried version;
      bounded/cancelled/failed plans cannot report batch completion.
- [ ] Identical inputs produce identical plan IDs; a retry retains provenance
      of the previous attempt and does not silently drop failed sections.
- [ ] A checked-in manifest example and test show the #9095 batch authority
      and #12405 classification handoff without running either operation.

### Tests and oracle

Model-based tests against a simple graph-closure reference plus golden
manifests; property tests for permutation/idempotence, budget adherence and
no-restamp. The §5.1/§5.2 rules and #12405 procedure are contract oracles.
Run the targeted atlas-core planner tests through the package test surface.

### Out of scope

LLM calls, production reads/writes or reclassification, signing/custody,
enabling a breaking batch, publishing v2, changing the doctrine, or
reimplementing #12405's classifier/review operation.

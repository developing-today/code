# Metadata gap audit — Atlas-side reader and producer adoption (#9095 / §C)

Date: 2026-12-04. Lane: task 15341, starter #9091. Scope: independent
recheck of the r8 design-set ledger §1.1 claim, actual code and callers,
live #9095 state, and duplicate search. Read-only; no reader implemented.
This file is the evidence record referenced by #9095 §7.1 (filing amendment).
Sections 2–6 record the **pre-filing audit/proposals**, not the current issue
census. Five Atlas follow-ups have since been filed and verified; their
accepted scope is in [ticket specs](metadata-implementation-issues.md) and
[read-back receipts](metadata-issue-receipts.json). In particular the accepted
producer inventory has **eight writer paths**, including sweep and classified
staging, and includes legacy/envelope change-detection regression tests.
C-META-01 is #19497, created by this filing pass, not a preexisting duplicate.

## 1. Verdict on ledger §1.1

The core claim is **confirmed with two precision corrections**.

Confirmed:

- The Atlas conformance fixture at
  `pkgs/atlas-search/fixtures/atlas-metadata-v1.json` has 7 cases; exactly
  three are `executable: false` (`atlas-v1-invalid-sensitivity`,
  `atlas-v1-coercion`, `atlas-v1-unknown-closed-enum`). Each carries a
  `doctrine_projection` oracle and no `stage_row` [code: fixture json].
- The vendored fixture is byte-identical to the design copy under
  `doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/fixtures/`
  (verified with `cmp`) [measured: cmp, 2026-12-04].
- `pkgs/atlas-search/crates/atlas-core/tests/metadata_conformance.rs` skips
  every case whose `executable` is not true at line 63 and asserts only
  byte-exact `meta` round-trip via `list_staged_items` (lines 93-108).
  Its header states the three cases are "deliberately not asserted here"
  (lines 16-20) [code: metadata_conformance.rs:16-20,63,93-108].
- `list_staged_items` is a raw SELECT returning `meta` unchanged; it does
  no projection [code: pkgs/atlas-search/crates/atlas-core/src/stage.rs:898-927].
- No reader projects the Atlas corpus item/embed/classification envelope
  through §3.1-3.2. `ClassificationRecord::parse` handles one record
  shape only: it preserves unknowns and fails closed on bad sensitivity,
  but does not relocate wrong-typed declared fields or apply registered
  lossless coercions [code: atlas-core/src/classification.rs:60-137].
- Atlas producers still write unversioned open JSON bags:
  `stage_artifact` writes `{repo,path,commit_sha,kind,language,unit,
embedded_at,chunks}` with no `schema_version` [code: stage.rs:491-501];
  `session_stage` writes `MessageMeta` with no version [code:
  session_stage.rs:107-131]; `repo_docs`, `notes`, `memory`, `reports`
  likewise build versionless `meta` bags [code: repo_docs.rs:82-87,
  notes.rs:227, memory.rs:297, reports.rs:229]. Fresh review additionally
  verified `stage_sweep_item` (stage.rs:575) and
  `stage_classified_artifact` (stage.rs:839): eight writer paths in total.
  Nested classification records keep their existing carried version.

Corrections:

1. **"No Atlas reader projects" is too broad.** The VFS location-profile
   reader `id_core::vfs_location::project` does implement version dispatch,
   extras relocation (including `$relocated` on collision), unknown-field /
   unknown-enum / type-mismatch / unconvertible reasons, and fail-closed
   `access_class` [code: pkgs/id/crates/id-core/src/vfs_location.rs:424-530,
   +tests]. It is a profile-specific reader for `atlas.vfs-location/v1`,
   not the general corpus envelope, and it lives in `pkgs/id`, not
   `pkgs/atlas-search`. The gap is the **general Atlas corpus envelope
   reader**, not the total absence of any projector.
2. **"PM side of both landed" overstates slice 2/6 on PM.** The PM reader
   `parsePmMetadata` does version gating, unknown-key extraction, and
   relocation of wrong-shaped registered values [code:
   pm-stack/aggregator/src/metadata-store.ts:309-398], and fleet's
   `parse_metadata_block`/`extract` mirror it [code:
   pkgs/fleet/crates/fleet/src/gh_metadata.rs:150-260,772-903]. But no
   registered lossless coercion exists, and the PM fixture cases with
   `doctrine_projection` are explicitly unasserted ("no current reader
   projects") [code: pm-metadata-v1.json; README "Doctrine-projection
   cases"; gh_metadata.rs:2454-2456]. PM parse/preserve/reject conformance
   _is_ asserted; PM full projection is not.

Additional concrete finding: the Atlas conformance test has **no drift
guard** between the vendored fixture and its design copy, unlike the PM
test (gh_metadata.rs:2463-2479). Its comment says "update both copies
together" but nothing enforces it [code: metadata_conformance.rs:27-33].

## 2. Slice → state map (design note §7)

| Slice | What §7 asks                                                                                                                              | Current state                                                                                                                                                                                                                                                                                                | Owner           |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------- |
| 1     | Freeze PM and Atlas registries, enums, examples, hash vectors, extras/coercion cases                                                      | PM registry/doctrine landed (#9095, PR #12259). Atlas corpus field registry **does not exist**; the note says it "is owned by its corpus producer profile" but no such registry was filed. VFS location registry exists (#14177/#18487). Digest vectors file exists (2 vectors) but **no test consumes it**. | unowned         |
| 2     | Shared readers/writers: version dispatch, preserve unknowns, mismatch reporting, lossless coercions, exact-byte identity, immutable reads | PM reader landed (#9073/#9074) minus coercions. VFS profile reader landed (#18487). **Atlas corpus envelope reader absent.**                                                                                                                                                                                 | unowned         |
| 3     | PM `fleet gh` create/update                                                                                                               | Landed (#9073, closed 2026-11-24)                                                                                                                                                                                                                                                                            | #9073           |
| 4     | Metadata store/query                                                                                                                      | Landed (#9074, closed 2026-11-24)                                                                                                                                                                                                                                                                            | #9074           |
| 5     | Compatibility adapters + reclassification                                                                                                 | Fresh-review correction: #12405 / `review_schema_change` already own changed-section selection and no-restamp. Corpus published-version dispatch is C-META-02. Do not duplicate those owners.                                                                                                                | #12405 + #19503 |
| 6     | Conformance and safety: exact-byte IDs, parse/serialize, enums, coercion, prior-version, links, signatures                                | PM executable cases asserted; **Atlas 3 projection cases unasserted**; digest vectors unasserted; drift guard missing                                                                                                                                                                                        | unowned         |

## 3. Live issue and PR state (2026-12-04)

- #9095 OPEN, 0 native sub-issues; deliberately open as the breaking-change
  parking lot (design §5.2). Design PR #12259 merged 2026-11-22; fixture PR
  #13527 merged 2026-11-23 [issue #9095; PR views].
- #9073 and #9074 CLOSED (2026-11-24), both implemented.
- #9091 OPEN, 0 native sub-issues. Ledger r8 is live on `main` (revision 8,
  last touched by PR #18987 / a4b8d5d); no open PR follows it.
- #9095 §7.1 amendment exists only as an **uncommitted worktree draft**;
  it is not yet on `main` (checked `git show origin/main:.../note.md`).

## 4. Duplicate search

Searched open and closed issues for: `atlas metadata reader`, `metadata
conformance`, `atlas metadata schema`, `metadata extras coercion`, `atlas
projection reader`, `metadata projection`, `schema version reader`,
`lossless coercion`, `atlas producer profile`, `corpus metadata profile`,
`atlas field registry`, `exact-byte metadata identity`, `digest vectors
metadata`, plus `9095 in:body`. Results: only #9095 itself and unrelated
profile/filter/registry issues (#13583 reader-profile visibility, #6228
filter surface, #18611 D1 migration version registry, #17142 secrets,
#14177/#18487 VFS location profile). **No existing issue owns an Atlas
corpus reader, its conformance wiring, or producer adoption.** Nothing
should be refiled for PM (#9073/#9074) or VFS (#14177/#18487).

## 5. Amendment needed?

Yes, but only the routing statement. The original §7 sentence — "These are
design slices, not new queue issues" — is true of the 2026-11-21 record,
but #9091 acceptance box 3 requires granular implementation issues under
each workstream. Leaving the only Atlas reader in a parking-lot design
issue does not satisfy box 3. The parent's drafted §7.1 (routing-only,
explicitly not a schema revision) is the correct minimal amendment: the
envelope, identity, extras/coercion, enum, and evolution rules above stay
unchanged. #9095 remains the design record and parking lot; the new issues
are implementation slices under the Atlas program. No other design text
needs changing.

## 6. Remaining independently workable issues

Only the still-unowned Atlas corpus gap. PM and VFS implementations are
not refiled. Prefix suggested: `C-META-*` (workstream C, #9095).

### C-META-01: design(atlas) — freeze the Atlas corpus metadata v1 field registry

- **Problem:** §3.1 requires each surface to publish a versioned registry;
  the Atlas one is referenced but unwritten. Without it, a reader cannot
  know declared fields, types, required/optional, index policy, or enum
  policy.
- **Scope:** one registry doc for the Atlas item, embed, and classification
  envelopes: path, type, required/optional, index policy, enum policy
  (closed/open), safety effect; V1 enum inventories for `kind`, `area`,
  `group`; the `extras` and coercion rules already fixed by §3.2. Owned
  path: `doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/` (new
  registry annex) or a `doc/atlas-metadata-v1-registry.md`. No code.
- **Acceptance:** every field used by the 7 fixture cases is either
  declared or explicitly allowed in `extras`; each enum names closed/open
  and its V1 values; the fixture's three projections have a written
  expected mapping. Oracle: fixture cases + the §3.1/3.2 rules as the
  reference, cross-checked against `PKGS/.../atlas_stage_v1.sql` and the
  producer meta bags.
- **Blocked-by:** none. **Relates:** #9095, #14177.

### C-META-02: impl(atlas) — Atlas corpus metadata envelope reader (slice 2)

- **Problem:** no reader dispatches on `schema_version` and projects
  `{schema_version, fields, extras}` for Atlas corpus records.
- **Scope:** new `atlas-core/src/metadata.rs` (exported in `lib.rs`): read
  version, preserve unknown fields and enum tokens, relocate wrong-typed
  declared values and non-converting values into `extras` with
  `unknown-field` / `unknown-enum` / `type-mismatch` / `unconvertible`
  reasons and the `$relocated` collision rule; apply registered lossless
  coercions only; fail closed on missing/ill-typed/unknown `sensitivity`
  to the most restrictive ladder value while retaining the original in
  `extras`; expose compatibility status; never rewrite input bytes.
- **Acceptance:** the three non-executable fixture cases project exactly
  to their `doctrine_projection`; an unsupported `schema_version` fails
  closed; a read of every executable case leaves `meta` byte-identical;
  unknown optional fields survive; coercion is all-or-nothing.
- **Tests/oracle:** golden fixture `doctrine_projection` as the oracle;
  property tests for (a) unknown fields/enums round-trip unchanged,
  (b) relocation never overwrites and `$relocated` preserves both values,
  (c) coercion is lossless or whole-value relocation, (d) sensitivity
  fallback never widens. Reference projection may reuse the VFS
  `project()` relocation semantics, but not its profile fields.
- **Blocked-by:** C-META-01. **Relates:** #9095, #18487.

### C-META-03: test(atlas) — conformance wiring + vendored-fixture drift guard (slice 6)

- **Problem:** the three projection cases are unasserted, and the vendored
  fixture can drift from the design copy.
- **Scope:** `pkgs/atlas-search/crates/atlas-core/tests/metadata_conformance.rs`
  and `pkgs/atlas-search/fixtures/atlas-metadata-v1.json`: assert all 7
  cases through the C-META-02 reader; add the design-copy drift guard used
  by the PM test; keep the executable round-trip cases.
- **Acceptance:** test executes all 7 cases; drift guard fails when either
  copy changes; `cargo test -p atlas-core metadata_conformance` green in
  the package sandbox (Nix closure rooted at `pkgs/`).
- **Tests/oracle:** golden fixture; drift assert; the same property tests
  from C-META-02 run through this test entry point.
- **Blocked-by:** C-META-02. **Relates:** #9095, #13527.

### C-META-04: impl(atlas) — exact-byte metadata artifact identity (slice 2/6)

- **Problem:** `digest-vectors.json` records the §2 `MetadataArtifactId`
  rule but no test or code consumes it.
- **Scope:** identity helper (in `atlas-core/src/metadata.rs` if C-META-02
  lands, else its own small module): `sha256:` + lowercase hex over the
  exact metadata bytes, with the PM body extraction rule for PM blocks.
  Owned paths: the helper module + `metadata_conformance.rs` or a sibling
  test. No schema change.
- **Acceptance:** both vectors in
  `doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/fixtures/digest-vectors.json`
  reproduce byte-exactly; controlled whitespace/key-order changes are hashed
  as changed bytes. Never hash a parsed-then-reserialized projection as a
  substitute for original metadata bytes; projection keeps the original ID.
- **Tests/oracle:** golden digest vectors; property test that no
  normalization step is applied.
- **Blocked-by:** C-META-01 (for the envelope boundary); can land with
  C-META-02. **Relates:** #9095.

### C-META-05: impl(atlas) — Atlas producers emit the v1 envelope (slice 1/2)

- **Problem:** every Atlas producer writes an unversioned open `meta` bag
  (`stage_artifact`, `session_stage`, `repo_docs`, `notes`, `memory`,
  `reports`), so no producer adopts the versioned envelope.
- **Scope:** one shared writer helper plus call-site migration in
  `stage.rs:478-601`, `session_stage.rs:66-145`, `repo_docs.rs:82-115`,
  `notes.rs:299+`, `memory.rs:374+`, `reports.rs:305+`. New rows carry
  `{"schema_version":1,"fields":{…},"extras":{…}}`; preserve producer-
  specific keys as declared fields or extras.
- **Acceptance:** each producer's new rows parse through C-META-02;
  pre-change rows still read byte-exact (no rewrite on read); every
  existing producer test passes or is updated to the envelope; the
  `atlas_stage` v1 schema is unchanged (still `meta TEXT`).
- **Tests/oracle:** golden producer fixtures (one per producer) + round-
  trip; old-bag regression case in `metadata_conformance`; property test
  that re-staging the same source is idempotent and byte-stable.
- **Blocked-by:** C-META-01, C-META-02. **Relates:** #9095, #9097 (E legs
  write through these producers), #18487.

The original audit proposed a later slice-5 design. Fresh review found
`classify::review_schema_change` (classify.rs:1451+) already selects changed
`SchemaDoc` sections and skips unchanged ones under #12405. Do not refile
that behavior. C-META-02 owns corpus version dispatch. Any genuinely new
provenance-graph closure or metadata migration manifest must first name its
input graph/profile and demonstrate a gap beyond those existing owners;
an unaccepted C-META-07 draft is not evidence of missing implementation.

## 7. Observations the parent should carry

- Correct ledger §1.1 wording: "no **general Atlas corpus envelope**
  reader" (the VFS profile reader exists) and "PM reader landed; PM
  registered lossless coercion and full projection did not".
- Add the drift-guard gap to ledger §1.1 or the C row.
- #9095 §7.1 draft should be committed with this file; it is routing
  only, so no schema/version change and no ledger decision change.
- After the issues are filed, ledger §1.1 and the C row should link them;
  do not close #9095 (it is the parking lot).

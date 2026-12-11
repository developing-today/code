# Design: the state payload of a two-source hosted export (#15538 slice 12)

**Issue:** #15538, slice 12 (tenant D1 dual-watermark export/import).
**Builds on:** the #15482 tenant data split record
(`doc/2026-11-26T09-00-00Z_design_id15482_tenant_data_split/`, §3.2, §3.5, §5),
the export format in `pkgs/id/src/hosted_export.rs` (spec §6), and PR #20422,
which made the manifest sign both watermarks.
**Status:** proposed format. This record changes no code. The three legs it
unblocks are listed in §8.

## 1. What was needed

PR #20422 made a two-source export stamp and sign two replay targets: the
event store's applied-event count and the UserDO's committed mutation head
(`ExportWatermarks.state`). The event half travels in the export as objects
and blobs. The state half does not travel at all: `HostedExport` has no field
for it, so `hosted_ingest` reports `pending_state_watermark` and
`ImportReport::is_complete()` stays false for every two-source export.

The 2026-12-08 slice-12 verdict on #15538 (comment 7524259871) names the
missing piece: a versioned state-payload format. Without it, the live-producer
leg, the replay leg and the conformance leg cannot start. This record defines
that format, what it carries, how the manifest commits to it, and how an
import replays it.

## 2. The decision in one table

| Question                    | Decision                                                                                                                                                                               |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| What the state half carries | Every row of the UserDO `kv` table, key and value verbatim. Nothing from `meta` (§3).                                                                                                  |
| Where it travels            | A new optional `state` section on `HostedExport`, present exactly when `manifest.watermarks` is present and the producer read the state half.                                          |
| How it is authenticated     | The manifest commits to the section's format tag, entry count and digest by extending `canonical_bytes`, the same way #20422 added the watermarks. No second signature.                |
| Encoding                    | JSON on the wire, like the rest of `HostedExport`. Entries sorted by key bytes. Values are opaque UTF-8 strings, never parsed or re-encoded.                                           |
| Consistency                 | The producer reads every `kv` row and the head in one synchronous Durable Object turn, before the first `await`, so the rows are exactly the state at `watermarks.state`.              |
| Import                      | A typed state sink applies the payload as a full-snapshot replace into an empty target. Replaying the same payload again is a no-op. A non-empty, different target is refused by name. |
| Completeness                | `pending_state_watermark` clears only after the sink reports the payload durably applied.                                                                                              |
| Legacy exports              | Exports with no `watermarks` and two-source exports with no `state` section verify exactly as today. The second kind still reports the state half pending.                             |

## 3. What the state half carries, and what it leaves out

The #15482 record keeps three families in UserDO SQLite: KV, metering detail
and export bookkeeping (§3.2, §3.4, §3.5). Only KV is tenant content. The
existing unsigned `GET /v1/export` route already draws the same line: it
returns `kv` and the head watermark and no `meta` rows.

`kv` (key `[A-Za-z0-9._-]{1,128}`, value TEXT) is the tenant's small working
state. It is the whole state payload in v1.

Every `meta` key the UserDO writes today is the producing object's own
operational state. None of it may be replayed into another store, because
replaying it would import the source's fences, budgets or counters into a
target that has its own:

| `meta` key(s)                                                                     | Why it stays out                                                                                                   |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `store_seq`, `store_seq_at`, `mutation_seq`                                       | The source's head and mutation counter. The head travels as `watermarks.state`; the target keeps its own counters. |
| `schema_version`                                                                  | The source's SQLite schema. The payload has its own format tag.                                                    |
| `binding_id`, `jurisdiction`, `client_side_encryption`                            | Come from the signed binding record and manifest already in the export.                                            |
| `migration_fence`, `migration_target`, `migration_activated`, `fence_epoch_floor` | The source's migration state. Importing a fence would freeze the target.                                           |
| `budget_step`, `d1_budget_step`, `backend_manifest`                               | The source's budget ladder and backend manifest (#15483). The target derives its own.                              |
| `request_window_start_ms`, `request_window_count`, `requests`                     | Metering detail. Usage rollups live in the tenancy DB (#15482 §3.4).                                               |
| `event_log_residency`                                                             | Where the source's log lives. It travels as `watermarks.events.residency`.                                         |

Also out: the `blobs` reference table (blobs already travel as `ExportBlob`s,
and the importer rebuilds references from them), the bridge tables (their
content is the exported objects), `SYNC_COORD_SCHEMA` resume watermarks (a
peer resumes against the target's own log) and `bridge_ws_sessions` (live
sockets never move).

A future `meta` key that is tenant content, not operational state, needs a
new payload version (§6). It is never added to v1 by widening an allowlist.

## 4. Wire shape

```rust
/// The state half of a two-source full snapshot (#15538).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportState {
    /// Payload format tag. v1 is exactly "hosted-state/v1".
    pub format: String,
    /// The UserDO head these rows were read at. Must equal
    /// manifest.watermarks.state.
    pub watermark: u64,
    /// Every kv row, sorted by key bytes, keys unique.
    pub kv: Vec<StateKvEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateKvEntry {
    pub key: String,
    pub value: String,
}

pub struct HostedExport {
    // existing fields unchanged
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ExportState>,
}
```

The TypeScript producer emits the same shape beside `watermarks` in the
`GET /v1/bridge/export` response: `state: { format, watermark, kv: [{ key, value }] }`.

**Digest.** `state_digest` is SHA-256 over the domain string
`hosted-state/v1`, then for each entry in order the 8-byte big-endian length
and bytes of the key, then the same for the value. Length prefixes make the
encoding unambiguous, as `canonical_bytes` already does for manifest fields.
Values are hashed as the UTF-8 bytes the DO stored. Under client-side
encryption those bytes are whatever the client wrote, and the format never
looks inside them.

## 5. How the manifest commits to it

`ExportManifest` gains two optional fields, present exactly when `state` is:

```rust
#[serde(default, skip_serializing_if = "Option::is_none")]
pub state_count: Option<u64>,
#[serde(default, skip_serializing_if = "Option::is_none")]
pub state_digest: Option<String>,
```

`canonical_bytes` appends, after the existing two-source extension and only
when the fields are present: `fingerprint_field("hosted-state/v1")`,
`fingerprint_field(state_count)` and `fingerprint_field(state_digest)`. An
export without the fields produces byte-identical canonical bytes to today's,
so every existing signature still verifies.

`export_fingerprint` also covers the state entries, so a `VerifiedImport`
token cannot be replayed against an export whose state was swapped.

`verify_import` gains these refusals, each a typed `ExportError` variant that
names its rule:

- `StateWithoutWatermarks`: a `state` section with no `manifest.watermarks`.
- `StateManifestMismatch`: `state` present and the manifest fields absent, or the reverse.
- `StateFormatUnsupported`: a `format` other than `hosted-state/v1`.
- `StateWatermarkMismatch`: `state.watermark` differs from `manifest.watermarks.state`.
- `StateCountMismatch` / `StateDigestMismatch`: the entries disagree with the signed count or digest.
- `StateEntryInvalid`: entries out of order, a duplicate key, or a key outside `[A-Za-z0-9._-]{1,128}`.

As everywhere in §6.2, a refused export ingests nothing.

## 6. Versioning

The tag `hosted-state/v1` appears in three places: the payload's `format`,
the digest domain and the canonical-bytes extension. A v2 (for example one
that adds a tenant-content `meta` family) gets a new tag in all three places.
A verifier that does not know a tag refuses the export with
`StateFormatUnsupported`. It never ingests the event half and quietly drops
state it cannot read.

## 7. Producer and import semantics

**Producer.** In `GET /v1/bridge/export`, read `SELECT key, value FROM kv
ORDER BY key` and `this.head().watermark` together in the synchronous part of
the handler, before `produceTwoSourceExport` is awaited. The Durable Object
runs one turn at a time and `commitPoint` commits each mutation synchronously,
so no write can land between the two reads. SQLite `ORDER BY key` compares
with BINARY collation by default, which matches the verifier's ordering by
key bytes. A producer that cannot read the state half omits both `state` and
the manifest's state fields. It never sends a partial payload.

**Import.** `hosted_ingest` gains a `StateSink` seam. After the object and
blob ingest, if the verified export carries `state`, ingest hands it to the
sink:

- **Empty target:** write every entry, then report `StateOutcome::Applied`.
- **Target already holding exactly these entries:** report `AlreadyPresent`.
  This is what makes a re-import of the same export a no-op.
- **Any other target:** refuse with `state_target_not_empty`, naming the
  binding, and write nothing. Merging two tenants' working state has no right
  answer, so the operator gets a named refusal.

`pending_state_watermark` becomes `None` only on `Applied` or
`AlreadyPresent`. A refusal or sink error leaves it set and records the rule
in the report, so `is_complete()` stays false.

**Sinks.** The hosted sink is the target UserDO: a fenced, single-turn replace
into its `kv` table through the normal `commitPoint` and `commit` path, so the
target's own head advances. The native sink, on a self-hosted node, has no
hosted KV to restore into. Its chosen default is to keep the verified payload
durably, verbatim, keyed by binding ID, and report `Applied` once it is
written. What a native node does with that state afterwards is outside this
slice (open question 1).

## 8. The three slice-12 legs, now unblocked

1. **Live producer:** read the state half as §7 describes in the bridge
   export route, and pass the route's `watermarks` and `state` through to
   `build_two_source_export` at the assembly caller, which today has no
   production caller.
2. **State replay:** add `ExportState`, the manifest fields, the
   `verify_import` refusals and the `StateSink` seam with the hosted sink.
   Then `pending_state_watermark` clears on a complete import.
3. **Conformance:** one harness drives the same export through the
   DO-resident and D1-resident event sources and asserts identical object
   sets, identical `state_digest` and `is_complete()` on import into an empty
   target.

## 9. Verified when

- A round-trip test exports a UserDO holding kv rows, imports it into an empty
  target, and sees identical `kv` rows, `state_digest` equal on both sides, and
  `is_complete() == true`.
- Golden tests show that an export without `watermarks`, and a two-source
  export without `state`, produce the same `canonical_bytes` as before this
  change, and that their existing signatures still verify.
- One negative test for each refusal in §5. Each one asserts the named
  `ExportError` and that nothing was ingested.
- A sink test re-imports the same export and gets `AlreadyPresent`. Importing
  a different export into the now non-empty target gets
  `state_target_not_empty`, and the target's rows are unchanged.
- A producer test interleaves a kv `PUT` with the export request and shows
  that the exported rows match `watermarks.state` exactly: either the write
  and the head that counts it are both in the export, or neither is.

## 10. Open questions and chosen defaults

1. **What a native node does with imported hosted KV.** Default: keep it
   verbatim per binding, available to a later re-export or rehome. Serving it
   as native app state needs its own design, because the native node has no
   hosted KV surface today.
2. **Size.** The state payload is bounded by the UserDO's KV headroom
   (`kvHeadroom`), so v1 has no separate chunking. If KV limits grow beyond
   what one response can carry, streaming the section is a v2 concern.
3. **Delta exports.** Out of scope, as `ExportEventWatermark` already says
   for events. v1 state is a full snapshot only.

## 11. Rejected alternatives

| Alternative                                 | Why not                                                                                                                                                              |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Copy all of `meta` alongside `kv`           | Imports the source's fences, budgets and counters into the target (§3).                                                                                              |
| A separate signature over the state section | Two signatures over one export would need two key paths and could disagree. Extending `canonical_bytes` keeps a single commitment, as #20422 did for the watermarks. |
| Carry state as an `ExportBlob`              | Blobs are content-addressed bytes cited by objects. An uncited blob is not exported (§6.2's unreferenced-blob rule), and a state blob would need its own exception.  |
| Merge into a non-empty target               | Two tenants' working state has no correct merge. A named refusal is safer than a guessed one.                                                                        |

# Atlas corpus Metadata V1 field registry

Status: contract annex for #9095 §3.1–3.3 and #19497. This freezes the
Atlas corpus field shapes used by the seven conformance cases and the eight
existing metadata writers. It does not change the schema doctrine or claim
that the reader or writers already use the V1 envelope.

## Envelope and identity

Canonical Atlas V1 objects have this outer shape:

```json
{ "schema_version": 1, "fields": {}, "extras": {} }
```

| Path             | Type             | Presence                                                        | Index policy                                    | Enum policy                                                           | Safety effect                                                                      |
| ---------------- | ---------------- | --------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `schema_version` | positive integer | required; this registry defines exactly `1`                     | reader dispatch only; not indexed               | closed singleton `{1}`; unsupported or malformed versions fail closed | selects the interpretation, never inferred from the producer or file name          |
| `fields`         | object           | required                                                        | indexes are selected by the field entries below | not an enum                                                           | declared, typed corpus metadata                                                    |
| `extras`         | object           | required in canonical V1 writes; empty when there are no extras | never automatically indexed                     | open map of original JSON values                                      | preserves unknown, mismatched, and unclassified input; it does not grant semantics |

The canonical field set is selected by record profile. A partial `fields`
object in cases 5–7 is a projection input for testing fail-closed handling,
not a complete writer record. An unknown top-level field or an unknown key
under `fields` is retained in root `extras` with its source path. Unknown
values are never promoted to a declared field by inference.

`MetadataArtifactId` uses `sha256:` plus lowercase hexadecimal SHA-256 over
the source bytes. For a metadata file, hash the file bytes unchanged. For an
`atlas_stage.items` row, hash the exact UTF-8 bytes stored in the `meta` TEXT
column. Do not parse and reserialize, pretty-print, normalize line endings,
or coerce values before hashing. PM metadata block extraction belongs to the
PM reader and is not repeated here.

## Record profiles

`required` and `optional` below describe canonical V1 writes. Readers still
apply §3.1–3.2 when a field is absent, malformed, or unknown. “Equality” means
an exact typed filter may be derived; it does not require a physical index
in the staging database. All indexes are rebuildable projections; the full
JSON and source bytes remain authoritative.

### Item envelope (`atlas-v1-item-envelope`)

| Path                          | Type                                | Presence                     | Index policy                    | Enum policy                                                         | Safety effect                                                                                                            |
| ----------------------------- | ----------------------------------- | ---------------------------- | ------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `fields.identity`             | string, `sha256:<64 lowercase hex>` | required                     | exact identity lookup           | none                                                                | stable item identity; not authorization                                                                                  |
| `fields.content_hash`         | string, `sha256:<64 lowercase hex>` | required                     | exact content lookup            | none                                                                | content identity; mismatch is integrity failure                                                                          |
| `fields.source`               | string                              | required                     | exact source lookup             | none                                                                | provenance pointer; not proof of trust                                                                                   |
| `fields.kind`                 | string                              | required                     | categorical equality            | **closed**: `prose`, `code`, `config`                               | descriptive classification only; unknown values move to `extras` and stay unclassified                                   |
| `fields.sensitivity`          | string                              | required in canonical writes | safety filter / disclosure gate | **closed**: `shareable`, `personal`, `local-only`, `secret-bearing` | safety-critical; missing, wrong-typed, or unknown resolves to `secret-bearing`, retaining the original value in `extras` |
| `fields.chunking`             | object                              | required                     | not indexed                     | none                                                                | chunking description only                                                                                                |
| `fields.chunking.strategy`    | string                              | required                     | not indexed                     | none; `boundary-safe` is the fixture value, not a closed inventory  | does not change source bytes                                                                                             |
| `fields.chunking.chunk_count` | non-negative integer                | required                     | not indexed                     | none                                                                | descriptive count                                                                                                        |
| `fields.provenance`           | object                              | required                     | not indexed by default          | none                                                                | audit context only                                                                                                       |
| `fields.provenance.producer`  | string                              | required                     | not indexed                     | none                                                                | identifies the producer; not an authority grant                                                                          |
| `fields.provenance.staged_at` | RFC 3339 UTC string                 | required                     | not indexed                     | none                                                                | records observation time                                                                                                 |

### Embed record (`atlas-v1-embed-record`)

| Path                             | Type                                | Presence | Index policy           | Enum policy | Safety effect                                     |
| -------------------------------- | ----------------------------------- | -------- | ---------------------- | ----------- | ------------------------------------------------- |
| `fields.item`                    | string item identity                | required | exact item lookup      | none        | links the embed to its source item                |
| `fields.content_hash`            | string, `sha256:<64 lowercase hex>` | required | exact content lookup   | none        | content identity; mismatch is integrity failure   |
| `fields.chunk`                   | object                              | required | not indexed            | none        | chunk position only                               |
| `fields.chunk.index`             | non-negative integer                | required | not indexed            | none        | chunk position                                    |
| `fields.chunk.of`                | positive integer                    | required | not indexed            | none        | total chunks for the item                         |
| `fields.embedder`                | object                              | required | not indexed by default | none        | records embedding provenance, not model authority |
| `fields.embedder.id`             | string                              | required | not indexed            | none        | producer identity                                 |
| `fields.embedder.model`          | string                              | required | not indexed by default | none        | model identity                                    |
| `fields.embedder.model_revision` | string                              | required | not indexed            | none        | model revision                                    |
| `fields.dims`                    | positive integer                    | required | not indexed            | none        | vector shape                                      |
| `fields.provenance`              | object                              | required | not indexed            | none        | audit context only                                |
| `fields.provenance.embedded_at`  | RFC 3339 UTC string                 | required | not indexed            | none        | records embedding time                            |

### Classification record (`atlas-v1-classification-record`)

| Path                              | Type                 | Presence                      | Index policy                                    | Enum policy                                                                                                              | Safety effect                                                                             |
| --------------------------------- | -------------------- | ----------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------- |
| `fields.item`                     | string item identity | required                      | exact item lookup                               | none                                                                                                                     | identifies the classified item                                                            |
| `fields.kind`                     | string               | required in canonical records | categorical equality                            | **closed**: `prose`, `code`, `config`                                                                                    | descriptive only; unknown values are preserved in `extras`                                |
| `fields.area`                     | string               | required in canonical records | categorical equality for registered values only | **open**; V1 registered value: `atlas`; unknown tokens are preserved in `extras` and have no registered index semantics  | descriptive only; never weakens `sensitivity`                                             |
| `fields.group`                    | string               | required in canonical records | categorical equality for registered values only | **open**; V1 registered value: `ingest`; unknown tokens are preserved in `extras` and have no registered index semantics | descriptive only; never weakens `sensitivity`                                             |
| `fields.sensitivity`              | string               | required in canonical records | safety filter / disclosure gate                 | **closed**: `shareable`, `personal`, `local-only`, `secret-bearing`                                                      | missing, wrong-typed, or unknown resolves to `secret-bearing`; original stays in `extras` |
| `fields.classifications`          | array of objects     | required; may be empty        | not indexed by default                          | none                                                                                                                     | evidence labels do not override sensitivity                                               |
| `fields.classifications[].scheme` | string               | required per element          | not indexed                                     | none                                                                                                                     | names the classification scheme                                                           |
| `fields.classifications[].label`  | string               | required per element          | not indexed                                     | none                                                                                                                     | scheme-specific label; not a safety override                                              |
| `fields.provenance`               | object               | required                      | not indexed                                     | none                                                                                                                     | audit context only                                                                        |
| `fields.provenance.classifier`    | string               | required                      | not indexed                                     | none                                                                                                                     | producer identity                                                                         |
| `fields.provenance.classified_at` | RFC 3339 UTC string  | required                      | not indexed                                     | none                                                                                                                     | records decision time                                                                     |

### Projection-coercion fields

Case `atlas-v1-coercion` exercises typed conversion even though these fields
do not occur in the current eight writer bags. They are optional V1 fields in
the projection registry; neither is automatically indexed.

| Path            | Canonical type    | Input handling                                                                                                                                                 | Enum/index policy               |
| --------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------- |
| `fields.tags`   | array of strings  | a whole array of integers may convert to canonical decimal strings; partial conversion is forbidden                                                            | no enum; not indexed by default |
| `fields.counts` | array of integers | strings convert only if every element parses and re-encodes identically; otherwise retain the entire original array under `extras` with reason `unconvertible` | no enum; not indexed by default |

The fixture's `tags: [1,2,3]` projects to `fields.tags: ["1","2","3"]`;
`counts: ["10","x"]` is kept unchanged in `extras.counts` because the
whole array cannot convert.

## Core enum policy

| Field         | V1 inventory                                            | Policy                     | Unknown/missing behavior                                                                                                         |
| ------------- | ------------------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `kind`        | `prose`, `code`, `config`                               | closed                     | retain original at `extras` with source path; report unclassified; never guess a kind                                            |
| `area`        | registered: `atlas`                                     | open                       | preserve an unregistered token in the explicit extension area (`extras`) without typed-index behavior until registered           |
| `group`       | registered: `ingest`                                    | open                       | preserve an unregistered token in the explicit extension area (`extras`) without typed-index behavior until registered           |
| `sensitivity` | `shareable`, `personal`, `local-only`, `secret-bearing` | closed and safety-critical | missing, ill-typed, or unknown resolves to the most restrictive V1 rung, `secret-bearing`; retain the original value in `extras` |

The three-area/group inventories are intentionally small: they record the
only V1 values established by the conformance corpus and do not invent a
taxonomy from producer or path names. Registering additional values for the
open fields adds semantics only for those values; unknown tokens remain
unclassified extensions. Changing the closed `kind` or `sensitivity` sets is
a breaking candidate under §3.1.

## Historical writer shapes

All eight current producer paths below write the named
`legacy-unversioned` shape: an open JSON bag with **no root
`schema_version`**. Do not read these rows as V0, infer V1 from their keys,
or stamp a version while reading. Preserve their exact `meta` bytes until a
writer-adoption slice explicitly writes the V1 envelope. Index policy is
“none from the metadata bag”; the separate `atlas_stage.items` columns keep
their existing storage/query behavior.

| Writer path                                        | Legacy `meta` keys and JSON types                                                                                                          | Presence / enum policy                                                                                                                                    |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `stage_artifact` (`stage.rs:491-501`)              | `repo:string`, `path:string`, `commit_sha:string`, `kind:string`, `language:string`, `unit:string`, `embedded_at:string`, `chunks:integer` | All emitted. `kind` is closed to `prose`/`code`/`config` by `ArtifactEntry`; `unit` is closed to `whole-file`/`declaration`. Other strings are not enums. |
| `stage_sweep_item` (`stage.rs:575-581`)            | `source_class:string`, `source_ref:string`, `content_address:string`, `chunks:integer`                                                     | All emitted. `source_class` is closed to `boot-records`, `session-logs`, `chat-logs`, `statistics`, `reports`, `code-repo`; other strings are not enums.  |
| `stage_classified_artifact` (`stage.rs:839-850`)   | Same keys as `stage_artifact`, plus `classification:array<object>`                                                                         | All emitted; `unit` is the literal `boundary`. Each nested record has its own `schema_version:1` and the nested shape below.                              |
| `session_stage` (`session_stage.rs:48-60,107-120`) | `client:string`, `session_id:string`, `session_title:string                                                                                | null`, `session_created_at:string                                                                                                                         | null`, `session_source:string`, `message_id:string`, `sequence:integer`, `role:string`, `message_timestamp:string                                    | null`, `content_hash:string`, `chunks:integer` | All emitted, nullable fields serialize as JSON `null`. `role` is closed to `user`, `assistant`, `human`. |
| `repo_docs` (`repo_docs.rs:82-87`)                 | `corpus:string`, `agent:string                                                                                                             | null`, `source_ref:string`, `updated_at:string`, `sensitivity:string`, `zone:string`, `repo:string`, `path:string`, `language:string`, `chunks:integer`   | All emitted. `corpus`=`repo-docs`, `zone`=`fleet`, `language`=`markdown`; `agent` may be null. Legacy sensitivity is the physical `Tier` enum below. |
| `notes` (`notes.rs:227-237`)                       | `corpus:string`, `agent:null`, `source_ref:string`, `updated_at:string                                                                     | null`, `sensitivity:string`, `zone:string`, `rel_path:string`, `staged_at:string`, `chunks:integer`                                                       | All emitted. `corpus`=`zettelkasten`, `agent`=`null`, `zone`=`fleet`. Legacy sensitivity is the physical `Tier` enum below.                          |
| `memory` (`memory.rs:297-309`)                     | `corpus:string`, `agent:string                                                                                                             | null`, `source_ref:string`, `updated_at:string                                                                                                            | null`, `sensitivity:string`, `zone:string`, `category:string                                                                                         | null`, `importance:number                      | null`, `lancedb_id:string`, `staged_at:string`, `chunks:integer`                                         | All emitted; nullable source values serialize as JSON `null`. `corpus`=`agent-memory`, `zone`=`fleet`. Legacy sensitivity is the physical `Tier` enum below. |
| `reports` (`reports.rs:229-238`)                   | `corpus:string`, `agent:null`, `source_ref:string`, `updated_at:string                                                                     | null`, `sensitivity:string`, `zone:string`, `staged_at:string`, `chunks:integer`                                                                          | All emitted. `corpus`=`research-reports`, `agent`=`null`, `zone`=`fleet`. Legacy sensitivity is the physical `Tier` enum below.                      |

The legacy `sensitivity` above is the staging database's physical `Tier`
(`public`, `internal`, `secret`). It is **not** the V1 classification
sensitivity ladder; no reader may relabel one as the other without an
explicit adapter. Row columns `items.kind` and `items.sensitivity` are not
JSON `meta` fields and do not add fields to these bags.

### Nested legacy classification record

`stage_classified_artifact` stores one current `ClassificationRecord` per
chunk under its legacy `classification` array. These nested records keep
their own version `1`, independent of the root unversioned metadata bag:

| Path                                                                                                | Type                      | Presence / policy                                                                                                   |
| --------------------------------------------------------------------------------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `classification[].schema_version`                                                                   | integer                   | required, literal `1`                                                                                               |
| `classification[].embed_id`                                                                         | string                    | required                                                                                                            |
| `classification[].sensitivity`                                                                      | string                    | required; closed V1 sensitivity ladder; bad values resolve to `secret-bearing` and are preserved in nested `extras` |
| `classification[].disposition`                                                                      | string                    | omitted when absent; if present, closed to `included` or `excluded_personal_life`                                   |
| `classification[].provenance`                                                                       | object                    | required                                                                                                            |
| `classification[].provenance.actor`, `.decided_at`, `.method`, `.method_version`, `.config_version` | strings                   | required                                                                                                            |
| `classification[].provenance.evidence_refs`                                                         | array of strings          | required                                                                                                            |
| `classification[].provenance.previous_decision_id`                                                  | string or null            | emitted as null when absent                                                                                         |
| `classification[].start`, `.end`, `.uncertain`                                                      | integer, integer, boolean | optional writer-added extras; the current serializer flattens the in-memory extras map into the record object       |

The nested classification reader does not turn these legacy records into the
general corpus V1 envelope. Its in-memory extras map is flattened into the
record object on serialization; `start`, `end`, and `uncertain` are not under
an `extras` JSON key. A later adapter may project them only by an explicit,
lossless rule. `ClassificationProvenance.extras` is likewise flattened into
the nested `provenance` object; it is empty in the current staging writer.

## Fixture coverage and sources

The seven Atlas fixture cases are covered as follows:

| Fixture case                     | Registry coverage                                        |
| -------------------------------- | -------------------------------------------------------- |
| `atlas-stage-v1-producer-meta`   | `legacy-unversioned` / `stage_artifact`                  |
| `atlas-v1-item-envelope`         | Item envelope                                            |
| `atlas-v1-embed-record`          | Embed record                                             |
| `atlas-v1-classification-record` | Classification record                                    |
| `atlas-v1-invalid-sensitivity`   | Closed sensitivity fallback and original-value retention |
| `atlas-v1-coercion`              | `tags` and `counts` coercion table                       |
| `atlas-v1-unknown-closed-enum`   | Closed `kind` fallback and original-value retention      |

The fixture's `stage_row` fields are database columns, not `meta` keys. The
three `doctrine_projection` objects are projection oracles, not claims about
today's reader. The fixture wrapper's `id`, `historical_source`, and
`executable` fields describe the test case, not Metadata. Its supplied
`stage_row` shape is `unit_id:string`, `kind:string`, `source:string`,
`sensitivity:string`, `text:string`, and `meta:string`; the Atlas staging DDL
owns those columns. Only the bytes in `stage_row.meta` are governed by this
registry.

Sources: the contract is `note.md` §§2–3.3; fixtures are
`fixtures/atlas-metadata-v1.json`; writer shapes are the source ranges named
in the issue and the nested classification serializer is
`pkgs/atlas-search/crates/atlas-core/src/stage.rs:670-700`. The closed
`SourceClass` inventory comes from `pkgs/atlas-search/crates/atlas-core/src/sweep.rs:70-104`;
artifact kinds come from `stage.rs:340-362`; the legacy physical tier comes
from `pkgs/atlas-search/crates/atlas-core/src/shards/mod.rs:64-90`.

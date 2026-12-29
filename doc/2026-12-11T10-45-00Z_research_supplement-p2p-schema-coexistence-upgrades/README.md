# Supplement — Multi-Version P2P Schema Coexistence, Unknown-Field Preservation, and Rolling Upgrades

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track I record, §2.2–2.3 — [`doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md`](../2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md)
- **Cells covered:** `I13`–`I15` (batch `21513-b13`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track I §2.3 frames ID's core schema-evolution scenario: **Friend A upgrades a world app to schema `v2` while Friend B is offline on `v1`, edits records, and reconnects days later.** In a centralized SaaS database, a stop-the-world SQL migration rewrites every row once. In a local-first P2P system (and across rolling multi-node hubs), `v1` and `v2` nodes MUST read, edit, and re-sync the same graph concurrently without corrupting each other's data.

## 2. Four complementary mechanisms from established schema systems

### 1. Unknown-field preservation (Protobuf & Cap'n Proto, sources S2, S5)

- **The silent-drop hazard:** If a `v1` client deserializes a `v2` record into a typed struct, modifies one `v1` field, and re-serializes, it silently strips all new `v2` fields unless unknown fields are preserved.
- **Wire-level solution:** Protocol Buffers (source S2) and Cap'n Proto (source S5) carry explicit field tags/wire types so older decoders can parse, skip, and **round-trip unknown fields verbatim** when re-encoding.
- **CBOR mapping (RFC 8949, source S3):** Because CBOR maps are self-describing (each key and value carries its major type and length, source S3), ID's graph/app codecs should retain an explicit `unknown_fields: BTreeMap<Key, CborValue>` bag on typed records (or better, apply **field-level CRDT/patch deltas** rather than whole-record overwrites) so `v1` peers never clobber `v2` attributes.

### 2. Reader-vs.-Writer schema resolution (Apache Avro, source S4)

- **Dual-schema decoding (source S4):** Every Avro data file embeds the exact **writer schema** used to serialize it; when a newer or older peer reads the file with its **reader schema**, Avro resolves field renames (via `aliases`), defaults for newly added fields, and safe numeric promotions deterministically at read time without rewriting historical records.
- **ID mapping:** Tagging each journal entry or graph node with its content-addressed `schema_digest` lets any peer resolve historical records lazily on read without mutating immutable append-only history.

### 3. Bidirectional schema lenses (Ink & Switch Cambria, source S1)

- **Cambria (source S1)** models schema evolution as a graph of composable **bidirectional lenses** (`rename`, `add_default`, `hoist`, `plunge`, `wrap`, `convert`) that translate **edit patches** (not just static snapshots) forward (`v1 -> v2`) and backward (`v2 -> v1`) on the fly.
- **Why lenses fit ID:** When Friend A on `v2` renames `title` -> `name` and Friend B on `v1` edits `title`, a declared Cambria lens translates B's incoming `v1` patch to `name` for A and A's `v2` patch back to `title` for B — preserving real-time multi-version collaboration without forcing simultaneous upgrades (source S1).

### 4. Expand-and-contract discipline for breaking changes

- **Additive-first rule:** Adding optional fields with defaults is always safe; deleting or changing the semantics of an existing field requires a two-phase expand-and-contract window (dual-write old + new fields while active peers span `v1` and `v2`, deprecating the old field only after peer-version telemetry or epoch rollover confirms convergence).

## 3. Multi-Version Coexistence Design Matrix

| Schema Change            | Mechanism                                        | `v1` Peer Behavior                        | `v2` Peer Behavior                             |
| ------------------------ | ------------------------------------------------ | ----------------------------------------- | ---------------------------------------------- |
| Add optional field       | Unknown-field preservation / patch delta (S2–S3) | Preserves unknown field untouched on edit | Reads default if absent on `v1` records        |
| Rename / reshape field   | Bidirectional Cambria lens (S1)                  | Continues reading/writing old field name  | Translates `v1` patches to new shape on ingest |
| Historical record replay | Embedded `schema_digest` (Avro pattern, S4)      | Reads with `v1` reader schema             | Promotes lazily via `v2` reader schema         |
| Semantic breaking change | New predicate/type URI + expand-contract         | Ignores new type safely                   | Dual-writes during transition window           |

## 4. Verified Primary Sources

- **S1:** Ink & Switch (Geoffrey Litt et al.), _Project Cambria: Translate Your Data with Lenses_ — <https://www.inkandswitch.com/cambria/>
- **S2:** Google, _Protocol Buffers Encoding (Unknown Fields & Forward Compatibility)_ — <https://protobuf.dev/programming-guides/encoding/>
- **S3:** IETF, _RFC 8949: Concise Binary Object Representation (CBOR)_ — <https://www.rfc-editor.org/info/rfc8949/>
- **S4:** Apache Software Foundation, _Apache Avro Specification (Schema Resolution)_ — <https://avro.apache.org/docs/current/specification/>
- **S5:** Kenton Varda, _Cap'n Proto Schema Language & Evolution Rules_ — <https://capnproto.org/language>
  | Schema Change | Mechanism | `v1` Peer Behavior | `v2` Peer Behavior |
  |---|---|---|---|
  | Add optional field | Unknown-field preservation / patch delta (S2–S3) | Preserves unknown field untouched on edit | Reads default if absent on `v1` records |
  | Rename / reshape field | Bidirectional Cambria lens (S1) | Continues reading/writing old field name | Translates `v1` patches to new shape on ingest |
  | Historical record replay | Embedded `schema_digest` (Avro pattern, S4) | Reads with `v1` reader schema | Promotes lazily via `v2` reader schema |
  | Semantic breaking change | New predicate/type URI + expand-contract | Ignores new type safely | Dual-writes during transition window |
- **S1:** Ink & Switch (Geoffrey Litt et al.), _Project Cambria: Translate Your Data with Lenses_ — <https://www.inkandswitch.com/cambria/>
- **S2:** Google, _Protocol Buffers Encoding (Unknown Fields & Forward Compatibility)_ — <https://protobuf.dev/programming-guides/encoding/>
- **S3:** IETF, _RFC 8949: Concise Binary Object Representation (CBOR)_ — <https://www.rfc-editor.org/info/rfc8949/>
- **S4:** Apache Software Foundation, _Apache Avro Specification (Schema Resolution)_ — <https://avro.apache.org/docs/current/specification/>
- **S5:** Kenton Varda, _Cap'n Proto Schema Language & Evolution Rules_ — <https://capnproto.org/language>

# Data stores and schemas

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-store/src/event_types.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-events/src/event_store/mod.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-store/src/tags.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-sync/src/fileops.rs, https://github.com/developing-today/code/blob/main/pkgs/id/test-vectors/schema.json, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/tenancy/migrations/0001_tenancy_baseline.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/tenancy/migrations/0002_identity_link.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/tenancy/migrations/0003_d1_database_id.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/tenancy/migrations/0004_event_log_residency.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/tenancy/migrations/0005_tenant_worker_activation.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/src/identity-link.ts, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/migrations/0001_hosted_accounts.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/migrations/0002_legacy_hosted_accounts.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/migrations/0003_migration_leases.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/references/migrations/0001_reference_record.sql, https://github.com/developing-today/code/blob/main/pkgs/id/hosted-worker/src/persistent-account-directory.ts, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-store/src/instance_persistence/store.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-core/src/idbundle_v2.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-store-postgres/src/lib.rs

This chapter is the inventory of named, versioned formats a reader, operator or implementer will meet on disk or on the wire: about 35 of them. Paths are relative to the data directory unless stated; the data directory itself is covered in [Configuration and environment](configuration.md).

## The blob and name store (id-store)

| Item           | Value                                                                                |
| -------------- | ------------------------------------------------------------------------------------ |
| Implementation | iroh-blobs `FsStore`: a redb database plus data files.                               |
| Path           | `.iroh-store/`; the iroh-docs store lives under `.iroh-store/docs/`.                 |
| Open rule      | Single-opener: the redb file lock admits one process.                                |
| Ephemeral form | An in-memory variant backs `id serve --ephemeral` and the other `--ephemeral` paths. |
| Node key       | The `.iroh-key` file family sits alongside the store, in the data directory.         |

A "file" in ID is a name (an iroh-blobs tag) pointing at an immutable blob hash, plus TagStore metadata. That model is implemented once, in FileOps (below), and shared by the CLI, the REPL, the meta protocol and the web layer.

When `id serve` has an explicit `[storage] fetched_blob_cache_bytes` cap, it runs periodic mark/sweep GC over untagged fetched blobs; tagged files are outside the cache cap and remain ordinary Iroh GC roots. The LRU uses successful range-transfer starts as touches. The active blob-gate reference index is a conservative GC root: all world-referenced content is retained, and the pass aborts if that index is unavailable. Since runtime holder discovery is not wired into serve, this retains more referenced content than just a public world's sole copy.

## The tag store and registry

| Item             | Value                                                                                                                                                  |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Backing          | iroh-docs α/Ω namespace pairs: a global namespace, a node-private namespace, and custom paired or single namespaces.                                   |
| Registry file    | `.iroh-meta/registry.json`                                                                                                                             |
| Registry version | `REGISTRY_VERSION = 1` (`crates/id-store/src/tags.rs`). The file records the namespaces and one-time migration completion.                             |
| Values           | Arbitrary bytes. Display and wire forms use lossy UTF-8, plus `value_b64` where binary fidelity is required; see [WebSocket protocols](websockets.md). |

Other named hash domains in `id-store`: `id.name-candidate/v1`, `id.name-curation/v1`, `id.location-tombstone/v1`, and `id.local-claim.v1` (the tag-claims hash domain).

## The graph index

| Item           | Value                                                                                                                                                                                                                                                                                                    |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Backing        | redb (`crates/id-store/src/graph_index/`).                                                                                                                                                                                                                                                               |
| Schema version | `INDEX_SCHEMA = 2` (stored under `schema` in `graph_index_meta`; schema `1` is rejected with `IndexError::UnsupportedSchema(1)`).                                                                                                                                                                        |
| Tables: 8      | Primary triple indexes: `graph_spo`, `graph_pos`, `graph_osp`; secondary covering indexes: `graph_type_time`, `graph_author_seq`, `graph_willow_3d`; incremental tombstones: `graph_retractions`; metadata: `graph_index_meta` (11 meta keys covering schema plus per-family counts and BLAKE3 digests). |
| Sort profile   | `address-asc/v1` (big-endian `u64` key encoding across secondary indexes; `Null` vs `Int(u32)` assertion/whole-record retraction keys; O(log N) zig-zag seek on `graph_willow_3d`).                                                                                                                      |

## The blob object and migration store (`id-store::blob_object_store`)

| Item                 | Value                                                                                                                                                                                                                                                        |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Backing              | `redb` (`crates/id-store/src/blob_object_store.rs` and `crates/id-store/src/blob_migration/mod.rs`).                                                                                                                                                         |
| Schema marker        | `BLOB_STORE_SCHEMA_VERSION = 1`, stored under key `"schema_version"` in `blob_meta_v1`.                                                                                                                                                                      |
| Core tables (7)      | `blob_meta_v1`, `blob_objects_v1`, `blob_by_content_v1` (content-digest refcount index across sibling `BlobObjectV1` envelopes), `blob_by_logical_v1`, `blob_lineage_v1`, `blob_payloads_v1`, `blob_pins_v1` (reserves `migration:` pins).                   |
| Migration tables (3) | Additive Pass 4 `id-store::blob_migration` tables (v1-compatible, 10 tables total): `blob_migrations_v1` (`id.blob-migration-record/v1`), `blob_migration_staged_v1` (`id.blob-migration-staged/v1`), `blob_migration_pins_v1` (`id.blob-migration-pin/v1`). |
| Sealed framing       | `IDBM` v1 (`SEALED_BLOB_VERSION = 1`, `SEALED_CIPHER_XCHACHA20_POLY1305 = 1`, XChaCha20Poly1305 + HKDF-SHA256 in `id-core::graph::blob_migration`).                                                                                                          |
| Partition-safe GC    | `id-store::graph_gc` (`BlobGcStorage` trait + `PartitionGcBarrier` with 6 `PinHoldReason` variants, wired into `BlobObjectStore::gc_delete_blobs` and atomic `delete_unpinned_blob`).                                                                        |

## The graph-native journal and maintenance store (`id-store::graph_journal_store`)

| Item                   | Value                                                                                                                                                                                                                                                                                                                                                                                                            |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Backing                | `redb` (`crates/id-store/src/graph_journal_store.rs` and `crates/id-store/src/graph_journal_maintenance/mod.rs`).                                                                                                                                                                                                                                                                                                |
| Schema marker          | `JOURNAL_STORE_SCHEMA_VERSION = 1`, stored under key `"schema_version"` in `gj_meta_v1`.                                                                                                                                                                                                                                                                                                                         |
| Core tables (6)        | `gj_meta_v1`, `gj_genesis_v1`, `gj_entries_v1`, `gj_by_writer_prev_v1`, `gj_checkpoints_v1`, `gj_high_water_v1`.                                                                                                                                                                                                                                                                                                 |
| Maintenance tables (6) | Additive Pass 4 `id-store::graph_journal_maintenance` tables (v1-compatible, 12 tables total): `gj_handovers_v1` (`id.gj-handover-record/v1`), `gj_prune_tombstones_v1` (`id.gj-prune-tombstone/v1`), `gj_retention_pins_v1` (`id.gj-retention-pin/v1`), `gj_writer_fences_v1` (`id.gj-writer-fence/v1`), `gj_fork_resolutions_v1` (`id.gj-fork-resolution/v1`), `gj_fork_archive_v1` (`id.gj-fork-archive/v1`). |

## The game/utility instance persistence store (`id-store::instance_persistence`)

| Item          | Value                                                                                                                                                                                                                            |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Backing       | `redb` (`crates/id-store/src/instance_persistence/store.rs`, #22304, #18437).                                                                                                                                                    |
| File          | `.game-persistence.redb` (`DEFAULT_GAME_PERSISTENCE_FILE_NAME`) in the data directory.                                                                                                                                           |
| Schema marker | `GAME_PERSISTENCE_SCHEMA_VERSION = 1`, persisted in `gp_meta_v1`.                                                                                                                                                                |
| Tables (8)    | `gp_meta_v1`, `gp_instances_v1`, `gp_policy_history_v1`, `gp_autosaves_v1`, `gp_replay_headers_v1`, `gp_replay_frames_v1`, `gp_replay_segments_v1`, `gp_blobs_v1`.                                                               |
| CLI & backup  | Managed by `id instance {list, policy, autosave, replay}` and compacted in place by `id compact --redb` (`crates/id-cli/src/cli/backup.rs`); staged and verified online by `id backup create` (`id-store::node_backup`, #22035). |

## Sidecar snapshots

| Item           | Value                                       |
| -------------- | ------------------------------------------- |
| Head file      | `hash.metadata`.                            |
| Snapshot files | `hash.metadata.<hex digest of content id>`. |
| Record format  | CBOR records with `RECORD_VERSION = 1`.     |
| Head domain    | `id.sidecar-head/v1`.                       |

Related links are stored in the sidecar payload addressed by `hash.metadata`,
with no separate index required to preserve them. The public
`id_store::related_links` module orders links canonically so input order
does not change the snapshot ID. Path references are normalized relative to
their namespace, and unresolved targets remain explicit dangling links on
rewrite. The [shipped implementation](https://github.com/developing-today/code/pull/13801)
has conformance coverage for these rules.

## The event store (id-events)

| Item          | Value                                                                                                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| File          | `events.redb`, in the event-store directory (CLI `--event-store`, default `events` in the data directory). The temporary write name is `events.redb.tmp`.                |
| Format marker | **`id.events.store.v9`**, stored in the `meta` table. `id.events.store.v8` is also accepted: a v8 store is a v9 store with no `bodies` table and nothing else different. |
| Key encoding  | Big-endian, so one author's events sort in sequence order.                                                                                                               |
| Chain rows    | A fixed 41-byte encoding: next sequence (big-endian `u64`) ‖ head hash (32 bytes) ‖ frozen flag (`0`/`1`).                                                               |

### Tables: 20

```text
events            hashes            chains            forks
groups (multimap) proof_ids         proof_headers     waiting
waiting_by_dep (multimap)           meta              blocks
writer_set_bodies actions           device_ops        applied
bodies            talk_body_material                  tag_fold
compacted         first_receipts
```

`talk_body_material` (`crates/id-events/src/event_store/body_material.rs`) stores opaque commitment-keyed talk salt/body material independently of event payload bodies and is added on open without a format version bump. `compacted` and `first_receipts` are created lazily on first compaction or receipt write (`crates/id-events/src/event_store/mod.rs`), so older v9 stores gain them without a format version bump.

The `blocks` table holds the operator block list. It is data, not configuration: no server-config key writes it (see [Configuration and environment](configuration.md)).

### The event wire format

Every event is a p2panda-core `Header<ChainExt>` in **canonical CBOR** (`crates/id-store/src/chain.rs`):

| Field        | Rule                             |
| ------------ | -------------------------------- |
| Domain tag   | **`id.events.v1`**               |
| Operation ID | BLAKE3 over the received bytes.  |
| Signatures   | `verify_strict`.                 |
| `ChainExt`   | `{kind, group, after}`.          |
| `after`      | At most 32 hashes (`MAX_AFTER`). |
| `kind`       | 1–64 bytes, NFC-normalised.      |

Ingest outcomes are `accepted`, `duplicate`, `fork`, `waiting` and `refused` — the same five outcomes the hosted bridge returns in [The hosted Worker API](hosted-worker.md).

### Event-kind constants

34 `kind` values are named as `*_KIND` constants across `id-store` (20), `id-events` (12), `id-sync` (1), and `id-worlds` (1):

```text
chat.message.v1              chat.anchor.v1               chat.resolution.v1
chat.proposal.v1             chat.proposal-rejection.v1   chat.proposal-withdrawal.v1
talk.post.v1                 document.put                 document.remove
media.put                    media.remove                 note.create
note.revise                  note.set_access              note.link
tag.set                      tag.clear                    session.checkpoint
identity                     issuer.rotation              device.add
device.revoke                attestation.genesis          attestation.claim
attestation.witness_decision attestation.objection        attestation.audit_report
attestation.receipt          attestation.closure          idset.writer
idset.rescind                idset.view                   chained.message
world.move
```

In addition, the group operation kinds are carried by `id_events::groups` — group create, member and role operations, validated in the event store's resolve and ingest paths. The group commands that produce them are in [Groups, documents, claims and keys](cli-groups-identity.md).

## The directory journal (id-directory)

| Item         | Value                                                                                                                                                                                          |
| ------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| File         | `directory.jsonl`, in the server-config directory.                                                                                                                                             |
| Format       | One JSON `DirectoryEntry` per line. Serde-tagged on the field `entry`, snake_case. Replayed through the same `apply` path as live changes, so replay and live writes cannot diverge in effect. |
| Secrets rule | Account secrets enter only as SHA-256 digests. The account key domain is `id-account-v1`.                                                                                                      |

### Signed replica log records

The separate [signed directory log](../../crates/id-directory/src/directory_log.rs)
wraps an entry with its author, Lamport counter, digest, and signature. Its
JSONL loader parses the outer line, then recomputes the signed body from the
typed `author`, `lamport`, and `entry` fields. SHA-256 and Ed25519 cover that
body, not whitespace, key order, or the newline in the outer JSONL record.
A byte-for-byte copy is still useful for archival provenance; it is not the
signature check used by this log.

[RFC 7464 JSON text sequences](https://www.rfc-editor.org/rfc/rfc7464.html) use a
record-separator byte before each JSON text. That is a different framing
choice from this line-wise loader. Keep the existing signed-body format;
changing framing would require an explicit adapter and must not silently
change what a signature covers. This is not a claim that every ID journal uses
the same signing format.

### DirectoryEntry kinds: 17

```text
account_signed_up       account_keyed           account_verified
account_key_added       account_key_removed     account_email_confirmed
account_email_removed   group_created           group_updated
group_visibility        group_deleted           member_set
tier_set                friend_requested        friend_accepted
friend_removed          friend_removal_noted
```

Supporting enums in the same records: `Member`, tagged on `kind`, with variants `account` and `group`; `Level` with variants `access`, `read`, `write`, `manage`, `moderator`, `admin`; `Tier` with variants `anonymous`, `registered`, `verified`.

### Keyset files

| File                      | Content                                    |
| ------------------------- | ------------------------------------------ |
| `.id-keyset.jsonl`        | JSONL key records for the server identity. |
| `.id-keyset-client.jsonl` | JSONL key records for the client identity. |

## Signed artifacts

Envelope wire types live in `id-sync::artifact` and are re-exported by `id-directory`.

| Item                 | Value                                                                                                                                   |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Kinds: 4             | `friend_remove`, `home_declared`, `document`, `tag`. Their wire-name constants are `FRIEND_REMOVE`, `HOME_DECLARED`, `DOCUMENT`, `TAG`. |
| Signed-bytes profile | **`id-artifact-serde-json/v1`** (the `LEGACY_PROFILE` constant).                                                                        |
| Signed body          | `SignedBody{author, seq, prev, kind, body, after}` serialised as compact `serde_json`. The `after` field is omitted when empty.         |
| Hash                 | SHA-256, hex.                                                                                                                           |
| Signature            | Ed25519, hex.                                                                                                                           |

The profile is pinned by a conformance vector file; see "Test vectors" below.

## Listing, suspension and delisting records

No listing, suspension or delisting record kind exists in `crates/id-directory`. That family lives in three other places:

| Location                                                     | Format                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/id-sync/src/registry.rs`                             | Signed registry lists: a canonical-CBOR body with a registry-key Ed25519 signature. Entries are `RegistryEntry{announcement, included_at, registry_seq}`, where `announcement` is verbatim and world-key-signed. Delistings are `Tombstone{world_id, removed_at, reason, registry_seq}`; `reason` is at most 200 characters. The policy statement is at most 2000 characters. Unlisted worlds are refused at inclusion and skipped on import.                                                                                                                                                                                                                        |
| `crates/id-caps/src/declaration.rs`                          | Provider declaration lifecycle: `Filed → Admitted → Live → Suspended / Superseded / Stale → Tombstoned`. Suspension is registry state; the provider's contents are unchanged. Signing domains: `id.provider-manifest.v1`, `id.provider-withdrawal.v1`, `id.host-attested-provider:`.                                                                                                                                                                                                                                                                                                                                                                                 |
| `crates/id-caps/src/platform_declaration.rs`                 | Platform declaration artefact (#18876): one signed, versioned declaration per platform in the provider format family — ed25519 over a domain-separated canonical encoding (signing domain `id.platform-manifest.v1`), forward-only epochs, offered capabilities checked against the `world_caps` catalogue. V1 declares components + offered capabilities; specializations, companion processes and performance class are named reserved extensions, not fields.                                                                                                                                                                                                     |
| `crates/id-caps/src/world_facts.rs`                          | Pre-join world facts record (#18843 step 2): one signed, versioned facts record per world in the platform declaration format family — ed25519 over a domain-separated canonical encoding (signing domain `id.world-facts.v1`), forward-only epochs, SHA-256 digest stated on the record (`digest_bytes` is the raw 32 bytes a discovery `facts_hash` binding carries). States operator identity, ruleset/facet, exercised capabilities (catalogue-checked and validated exercised ⊆ offered against the cited platform declaration) and the persistence policy (`ephemeral` / `local-durable` / `replicated-durable`); cites the platform declaration by its digest. |
| `crates/id-worlds/src/program_gallery_admission.rs`          | Gallery listing decisions and transparency entries (removal, refusal, reinstatement) behind the routes in [The web UI: pages and HTTP API](web-ui.md).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `crates/id-sync/src/federation/slices/b02_key_revocation.rs` | Key suspension records: operator maintenance suspension, bounded or indefinite.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |

## FileOps and the archive naming rule

FileOps (`crates/id-sync/src/fileops.rs`) is the single put/rename/copy/delete implementation for the CLI, the REPL, the meta protocol and the web UI.

### Archive naming

When a rename or replace archives the old file, the archive name is:

```text
{name}.archive.{unix-ts}
```

- On a same-second collision, the suffix is bumped — `{ts+1}`, then `{ts+2}`, and so on — until the name is free. The claim happens under an in-process lock.
- The shape `{stem}.archive.{digits}`, where the digits fit a `u64`, is a **reserved namespace at the writer**: such names are refused as user files, with the error `ReservedArchiveName`. Non-numeric lookalikes such as `a.archive.notes` stay valid user names.

### Archive and identity metadata keys

| Key                    | Placed on     | Meaning                                      |
| ---------------------- | ------------- | -------------------------------------------- |
| `archive.rename`       | —             | Records a rename archive relationship.       |
| `archive.replace`      | The live name | Names the archives the live name owns.       |
| `archive.owner`        | The archive   | Names the archive's owner.                   |
| `name`, `file`, `path` | The file      | Identity keys, refreshed on rename and copy. |
| `origin`               | The file      | Stamped at first write.                      |

Archives are dropped only with their owner. There is no per-archive delete.

### Delete semantics

`FileOps::delete` is a **hard** delete of the name, its metadata and its archives. The blob bytes survive until garbage collection. The web layer's soft-delete/restore pair (`/api/delete`, `/api/restore`) is built on top of FileOps and is not FileOps behaviour.

## Other id-sync formats

| Format                       | Value                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Envelope ALPN                | `/id-envelope/1`                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Record-store envelope domain | `id-sync/record-store-envelope/v1`                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Bridge authentication domain | `id.bridge-auth.v1` (the hosted bridge in [The hosted Worker API](hosted-worker.md))                                                                                                                                                                                                                                                                                                                                                                              |
| Federation record store      | `federation/record_store.rs`, with `RecordStatus`, and slices B01–B09, B15–B24, B28, B31, B32 covering key lifecycle and revocation, the replay guard, signature suites, signer binding, rejection events, conflict reports, sync scope, anti-entropy, peer priority, fanout budget, query grants and privacy, signed receipts, request identity, result dedup, loop inform, routing state, topology probe, takeover response, peer classes, and the ingest gate. |

## The tag registry

Covered above with the tag store: `.iroh-meta/registry.json`, format **`registry.json` v1** (`REGISTRY_VERSION = 1`), recording namespaces and one-time migration completion.

## Hosted Durable Object SQLite schema

The hosted Worker's `UserDO` (see [The hosted Worker API](hosted-worker.md)) uses SQLite with **`SCHEMA_VERSION = 3`**:

| Tables                                                                                                                                                                                                                                                                                                                                                                                                 | Group                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `meta`, `kv`, `blobs`, `blob_content`, `blob_content_unknown`, `usage_meter`                                                                                                                                                                                                                                                                                                                           | Core object state: metadata, per-user KV, blob references, SHA-256-to-BLAKE3 content-hash mapping (`blob_content` and trigger-maintained `blob_content_unknown`), and trigger-maintained per-plane `kv`/`blobs`/`bridge` usage counters (`usage_meter`).                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `bridge_events`, `bridge_chains`, `bridge_forks`, `bridge_proof_ids`, `bridge_proof_headers`, `bridge_waiting`, `bridge_waiting_by_dep`, `bridge_meta`, `bridge_event_count`, `bridge_author_tops`, `bridge_author_tops_state`, `bridge_heads_version`, `bridge_log_offsets`, `bridge_consumer_groups`, `bridge_range_buckets`, `bridge_range_index_state`, `bridge_range_total`, `bridge_ws_sessions` | The bridge store: signed-object sync peer state (mirroring the native event store's table roles), trigger-maintained event counter (`bridge_event_count`), per-author highest-sequence index (`bridge_author_tops`, `bridge_author_tops_state`) and heads-change counter (`bridge_heads_version`), dense tenant-wide commit order and fan-out consumer-group cursors (`bridge_log_offsets`, `bridge_consumer_groups`, #22870), range-reconciliation index and trigger-maintained single-row count/XOR-fingerprint rollup (`bridge_range_buckets`, `bridge_range_index_state`, `bridge_range_total`, #31302), and persisted bridge WebSocket session state (`bridge_ws_sessions`). |
| `sync_coord`, `sync_coord_heads`                                                                                                                                                                                                                                                                                                                                                                       | Per-`(tenant_id, peer_id)` live sync session ownership and per-`(tenant_id, peer_id, author)` watermark rows (`sync_coord_heads`, #30582), committed alongside tenant data.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |

Three sibling SQLite-backed Durable Objects live in `pkgs/id/hosted-worker/src/` (`wrangler.toml` and `wrangler.deploy.toml`):

| Durable Object                                                                                        | Migration | Tables                                                                                                                                                                                                                                                                             | Role                                                                                                                          |
| ----------------------------------------------------------------------------------------------------- | --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `TenantOpsDO` (`TENANT_OPS`, `src/tenant-ops.ts`, #12797)                                             | `v2`      | `ops_meta`, `ops_journal`, `consumed_door_proofs`                                                                                                                                                                                                                                  | Per-tenant provisioning lifecycle journal and single-use door proof ledger (plus local tenancy migrations in scaffold tests). |
| `PublicPlaneDO` (`PUBLIC_PLANE`, `src/public-plane-do.ts`, #12807)                                    | `v3`      | `content_reference`, `reference_outbox`, `reference_index_entry`, `reference_index_cursor`, `reference_index_location`, `reference_index_reconciliation`, `gc_epoch`, `gc_candidate`, `gc_sequence`, `gc_audit`, `gc_erasure_note`, `publication_cdn_epoch`, `publish_index_entry` | Per-jurisdiction public reference store, derived index, publication CDN epoch, publish index, and GC sweeper state.           |
| `BlobHolderDO` (`BLOB_HOLDERS`, `src/blob-holder-do.ts`, backing ledger `src/blob-holder.ts`, #29536) | `v4`      | `blob_holder_meta` plus `ReferenceStore` (`content_reference`, `reference_outbox`), `ReferenceIndex` (`reference_index_*`), and `GcSweeper` (`gc_*`) tables                                                                                                                        | Per-jurisdiction, two-hex-shard plaintext blob holder ledger (`<jurisdiction>:<two hex>`) for deferred R2 GC.                 |

When a tenant's event log is D1-resident (`event_log = 'd1'` in `0004_event_log_residency.sql`, #15538), the per-tenant Cloudflare D1 database stores the authoritative event log and blob-reference record (`pkgs/id/hosted-worker/src/d1-bridge-store.ts` and `pkgs/id/hosted-worker/src/d1-blob-refs.ts`), while `UserDO`'s `blobs` table acts as a rebuildable serving index:

| Module                                             | Tables                                                                                                                                                                                                                                                                                                                                                   | Role                                                                                                                                                                                                                                                                                                                                                                                 |
| -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `D1BridgeStore` (`src/d1-bridge-store.ts`, #15538) | `bridge_events`, `bridge_topic_members`, `bridge_chains`, `bridge_forks`, `bridge_proof_headers`, `bridge_waiting`, `bridge_waiting_by_dep`, `bridge_waiting_ready`, `bridge_meta`, `bridge_log_offsets`, `bridge_unnumbered`, `bridge_consumer_groups`, `bridge_append_guard`, `bridge_range_buckets`, `bridge_range_index_state`, `bridge_range_total` | Per-tenant D1 signed-object bridge log: mirrors the Durable Object bridge tables and adds topic membership (`bridge_topic_members`), releasable-waiting index (`bridge_waiting_ready`, #29890), unnumbered-entry counter (`bridge_unnumbered`, #29940), probe-recheck write guard (`bridge_append_guard`, #29880), and single-row range-index rollup (`bridge_range_total`, #31321). |
| `D1BlobRefs` (`src/d1-blob-refs.ts`, #15538)       | `blob_refs`                                                                                                                                                                                                                                                                                                                                              | Authoritative per-tenant D1 blob reference ledger (`hash`, `size`, `owner`, `created_at`) reconciled against `UserDO`'s serving `blobs` index via `reconcileServingIndex`.                                                                                                                                                                                                           |

Two related proof-of-concept schemas, neither a production format:

| Schema                           | Value                                                                                            |
| -------------------------------- | ------------------------------------------------------------------------------------------------ |
| worker-poc `WorldObject` journal | An unversioned SQLite `journal` table; the source of truth for that PoC.                         |
| d1-journal-poc journal header    | Version `1`; entries include `created` and `caps_granted`. A D1 bookmark is not a stream cursor. |

## The central tenancy database

The hosted control plane's database (schema home: `pkgs/id/hosted-worker/tenancy/`): a Cloudflare D1 SQLite database (`TENANCY_DB` / `id-hosted-tenancy` in `wrangler.toml` and `wrangler.deploy.toml`, with legacy Turso compatibility columns preserved) holding the account registry, the binding pointers, the tenant/database registry, role grants, peer policy, publish records, credential metadata and the SSO identity links — and nothing else. The standing invariant (tenancy design §2.3, "never central") is that it holds no user content, no keys and no token values; `test/tenancy-schema.test.ts` applies the migrations and fails if a content/key/token column ever appears. The schema is numbered, append-only migrations applied in order; `meta` is a name/value table whose `schema_version` records the applied version — `5` once all five migrations below have run. In production (`wrangler.deploy.toml`, #27686), these five migrations are applied to the provisioned `TENANCY_DB` D1 database; in local scaffold tests, `TenantOpsDO`'s own SQLite storage with these migrations applied remains the local model of the database (see [The hosted edition](../concepts/hosted.md)).

Migration `0001_tenancy_baseline.sql` (E1 of #9083):

| Table            | Holds                                                                                                                                                                                                |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `meta`           | Name/value rows; carries `schema_version`.                                                                                                                                                           |
| `account`        | One row per identity that can own things: provider subject (`sub`, unique, never an email), contact email, state, tier.                                                                              |
| `binding`        | The account → identity/tenant pointer: `binding_id` (32 lowercase hex), current root key (`iroh_id`, public only), status; a partial unique index enforces at most one `active` binding per account. |
| `tenant_db`      | One row per data plane a tenant owns: `participant_kind` (`user_hosted` / `user_native` / `self_hosted_node` / `public`), jurisdiction, backend, provisioning state.                                 |
| `role_grant`     | Role grants keyed by (`binding_id`, role, scope); scope is a tenant or `*`.                                                                                                                          |
| `peer_policy`    | Peer configuration in the #9106/B31 shape: class, operations, relay grant, policy version.                                                                                                           |
| `publish_record` | What a tenant has offered to the public plane: content hash, kind, signed-artifact digest.                                                                                                           |
| `credential`     | Credential metadata only: scope (`read` / `readwrite` / `ddl`), expiry, and the `jti` revocation handle — never the token.                                                                           |

Migration `0002_identity_link.sql` (H2 of #9086) adds the SSO relying-party link tables beside the baseline's `account`/`binding` tables. A row holds a door name, the provider's stable subject for that door, and timestamps — the subject is an identifier, not a credential, and email never appears in either table.

| Column                    | `identity_link` rule                                                                                                                          |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `link_id`                 | Primary key.                                                                                                                                  |
| `account_id`              | References `account`; the account this door opens.                                                                                            |
| `door`                    | Closed vocabulary with a CHECK constraint: `github`, `google`, `microsoft`, `devtoday`.                                                       |
| `provider_sub`            | The provider's stable subject at that door. The (door, subject) pair is the identity; the same subject string at two doors is two identities. |
| `linked_at` / `linked_by` | When the link was made, and the `binding_id` that performed it.                                                                               |
| `unlinked_at`             | NULL while the link is active; set on unlink. Rows are retained, never hard-deleted while the account lives.                                  |

The table-level `UNIQUE (door, provider_sub)` spans **all** rows, active and historical — one account per door-identity, ever. A door-identity an account has unlinked is not free for another account; the owning account re-linking the same door-identity reactivates its retained row instead of inserting a second one.

`identity_link_event` is the append-only audit trail: one row per link and per unlink (`event_id`, `link_id`, `account_id`, `door`, `action` — `linked` or `unlinked` — `actor_binding_id`, `at`). Rows are never updated or deleted. The link/unlink API that maintains both tables, and the ceremony it enforces, are covered in [The hosted edition](../concepts/hosted.md) and [The hosted Worker API](hosted-worker.md).

Migrations `0003` through `0005` extend `tenant_db` additively (preserving the never-central invariant — identifiers, residency states, timestamps, and activation proofs only, never user content or credentials):

| Migration                                    | Column(s) added to `tenant_db`                                                                        | Purpose                                                                                                                                   |
| -------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `0003_d1_database_id.sql` (#15538)           | `database_id TEXT`                                                                                    | Records the per-tenant Cloudflare D1 database ID when `backend = 'd1'` (leaving `turso_db_id`/`turso_db_url` NULL).                       |
| `0004_event_log_residency.sql` (#15538)      | `event_log TEXT NOT NULL DEFAULT 'do' CHECK (event_log IN ('do', 'd1'))`, `event_log_rehomed_at TEXT` | Tracks whether a tenant's event log is Durable Object-resident (`do`) or D1-resident (`d1`) and when a verified rehome flipped residency. |
| `0005_tenant_worker_activation.sql` (#20353) | `tenant_worker_activation TEXT`                                                                       | Records the verified target activation proof required before front-door dispatch switches to a Workers for Platforms `UserDO`.            |

## The hosted account directory D1 schema

Separate from the `TenantOpsDO` tenancy migrations above, `pkgs/id/hosted-worker/migrations/` defines three append-only D1 SQL migrations backed by `pkgs/id/hosted-worker/src/persistent-account-directory.ts`. Like the tenancy database, these tables hold jurisdiction-aware routing and migration coordination metadata only — never user content:

| Migration                                 | Table                    | Columns & invariants                                                                                                                                                                                                                     |
| ----------------------------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0001_hosted_accounts.sql`                | `hosted_accounts`        | `subject_key` (PK), 32-hex `binding_id` (UNIQUE), `jurisdiction` (`'us'`, `'eu'`, or `'fedramp'`), nullable `jurisdiction_pending`, `migration_id`, `phase`, `routing_epoch` (`>= 0`).                                                   |
| `0002_legacy_hosted_accounts.sql` (#3399) | `legacy_hosted_accounts` | `subject_key` (PK), 32-hex `binding_id` (UNIQUE), `classification` constrained to `'legacy-unrestricted'`. Intentionally carries no `jurisdiction` column so pre-existing accounts cannot be relabelled outside the migration procedure. |
| `0003_migration_leases.sql` (#3404)       | `migration_leases`       | `subject_key` (PK), `owner`, monotonic fencing `token` (`>= 1`), `expires_ms` (`>= 0`); guards per-account migration steps so a coordinator that lost its lease cannot advance `hosted_accounts`.                                        |

## The hosted content reference schema (`references/migrations/`)

Separate from both the central tenancy database and the account directory above, `pkgs/id/hosted-worker/references/migrations/0001_reference_record.sql` (#12803, component F / #9084 slice 1) runs in each tenant and public data-plane database to store authoritative content references and their GC/index outbox:

| Table               | Key columns & invariants                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `content_reference` | `reference_id` (PK), `content_id` (64-hex SHA-256), `jurisdiction` (`'us'`, `'eu'`, `'fedramp'`), `sensitivity_tier` (`'public'`, `'tenant-private'`, `'tenant-restricted'`, `'staging'`), `class` (`'standard'`, `'restricted'`, `'publication'`), `created_by` (32-hex `binding_id`), `created_at`, nullable `tombstoned_at`. Partial unique index `content_reference_one_live` enforces at most one live reference per `(content_id, jurisdiction, sensitivity_tier, class, created_by)`; index `content_reference_by_content` supports partition-scoped lookup and GC mark scans. |
| `reference_outbox`  | `seq` (`INTEGER PRIMARY KEY AUTOINCREMENT`), `event_id` (UNIQUE), `event_type` (`'reference.created'` or `'reference.removed'`), `reference_id`, `content_id`, `jurisdiction`, `sensitivity_tier`, `class`, `actor`, `occurred_at`. Consumed at-least-once by the derived reference/location index (#12805) and GC worker (#12806).                                                                                                                                                                                                                                                   |

## Program bundles and world formats

| Format                         | Magic / version                                                      |
| ------------------------------ | -------------------------------------------------------------------- |
| Program bundle (`.idpb` files) | Magic line `developing-today/id-program-bundle/v1` followed by `\n`. |
| World snapshot                 | Magic `IDWS`.                                                        |
| World replication frame        | Magic `id-world-replication/v1` followed by `\n`.                    |
| World module signature domain  | `developing-today/id-world-module/v1` followed by a NUL byte.        |
| Program-registry ALPN          | `/id-program-registry/1`.                                            |

## Keys, invites and presence

| Format                                  | Magic / version                                   |
| --------------------------------------- | ------------------------------------------------- |
| Key envelope (also the backup envelope) | Magic `IDKEY`.                                    |
| Invite                                  | Magic `IDINV`, version 2.                         |
| Presence frame                          | Magic `id-presence/v1` followed by `\n`.          |
| Peer announcement frame                 | Magic `id-peer-announcement/v2` followed by `\n`. |

## Remaining named domains and versions

| Format                                                                                                                                                                                               | Value                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Match-audit format                                                                                                                                                                                   | Version `0`; domains `id.match-audit.v0/header`, `id.match-audit.v0/entry`, `id.match-audit.v0/footer`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Boundary evidence domain                                                                                                                                                                             | `id.boundary.evidence.v1`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Boundary declaration hash domain                                                                                                                                                                     | `id.boundary.declaration.v1`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Currency receipt domain                                                                                                                                                                              | `id.currency.receipt.v1`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Array address format (id-core)                                                                                                                                                                       | `FORMAT_VERSION 0x01`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Typed value format (id-core)                                                                                                                                                                         | `FORMAT_VERSION 0x02`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Config schema                                                                                                                                                                                        | `id-config` version `1`, plus the negotiation transcript domain `id-config/negotiation-transcript/v1`; see [Configuration and environment](configuration.md).                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Distributed lease & `QuotaCap` domains (`id-core::jini_lease`, `id-caps::quota_cap`)                                                                                                                 | NUL-terminated signing/digest domains `id.lease.v1`, `id.lease.cancel.v1`, `id.lease.delegate.v1` (plus digest domains) and `id.quota_cap.{v1,digest.v1}`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Blob migration framing & domains (`id-core::graph::blob_migration`)                                                                                                                                  | Magic `IDBM` v1 (`SEALED_BLOB_VERSION = 1`, `SEALED_CIPHER_XCHACHA20_POLY1305 = 1`); NUL-terminated domains `id.blob-migration.{plan,waiver,receipt,plan-digest,waiver-digest,receipt-digest,aead-salt,aead-key-info,aead-nonce-info,aead-aad,coaf-locator}.v1`.                                                                                                                                                                                                                                                                                                                                                            |
| Journal handover domains (`id-core::graph::journal_handover`)                                                                                                                                        | NUL-terminated domains `id.journal-handover.{outgoing-auth,incoming-ack,prune-tombstone,handover-id,tombstone-id,policy-digest,anchor-digest}.v1`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Journal reconciliation domains (`id-core::graph::journal_reconcile`)                                                                                                                                 | NUL-terminated domains `id.journal-reconcile.{fork-proof-digest,branch-digest,report-digest,scope-digest,archived-receipt-digest,reintegration-plan-digest,resolution,resolution-id}.v1`.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Pre-flight synthesis media type & domains (`id-caps::session_synth`)                                                                                                                                 | HTTP/Gemini JSON media type `application/vnd.id.preflight+json; version=1`, plus 5 NUL-terminated digest/signing domains.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Whole-node backup archive (`id-core::idbundle_v2`, `id-store::node_backup`, #22035)                                                                                                                  | Streaming `IDBUNDLE/2` (`.idb2`), media type `application/vnd.id.bundle.v2`, manifest entry `manifest.json` (`NODE_BACKUP_SCHEMA_V2 = "id.backup/v2"`), NUL-terminated digest domain `developing-today/id/node-backup-manifest/v2`, 64 KiB chunks (`IDBUNDLE_V2_CHUNK_BYTES`), 16 GiB default archive ceiling (`DEFAULT_MAX_ARCHIVE_BYTES`), and optional `BagIt` v1.0 companion (`bagit.txt`, `manifest-blake3.txt`, `tagmanifest-blake3.txt`).                                                                                                                                                                            |
| Journal maintenance gossip policy, exchange & transport (`id-core::graph::journal_gossip_verify`, `id-sync::journal_gossip_exchange`, `id-sync::journal_gossip_net`, #27653, #32277, #32287, #32298) | Per-journal `JournalGossipVerifier` (`MAX_WAITING = 64`, `Verdict`, `check`, `take_promoted`) paired with transport-agnostic `GossipPeer` four-step `GossipMessage::{Summaries, Ids, Records, Want}` canonical postcard exchange (`ExchangeError`, `HandleReport`, `MAX_MESSAGE_BYTES = 1 << 20`, `MAX_IDS_PER_MESSAGE = 4_096`, `MAX_JOURNALS_PER_MESSAGE = 1_024`) and turn-framed stream/Iroh transport (`JOURNAL_GOSSIP_ALPN = b"/id-journal-gossip/1"`, `MAX_TURNS = 8`, `MAX_MESSAGES_PER_TURN = 4_096`, `GossipState`, `JournalGossipProtocol`, `ExchangeTally`, `open_exchange`, `answer_exchange`, `gossip_with`). |
| Journal maintenance offline archive (`id-core::graph::journal_archive`, `IDEA-0687`, #27653, #32413)                                                                                                 | Self-contained `JournalArchive` with magic `JOURNAL_ARCHIVE_MAGIC = b"IDJARC01"`, `MAX_ARCHIVE_RECORDS = 65_536`, `MAX_ARCHIVE_ITEM_BYTES = 256 * 1024`, and offline `verify_archive` returning `ArchiveReport`.                                                                                                                                                                                                                                                                                                                                                                                                            |
| Schema lens blob catalog (`id-store::lens_catalog`, #22021, #23177, #32223)                                                                                                                          | `LensCatalog` (`CATALOG_VERSION = 1`, `MAX_ENTRIES = 4096`, `CatalogEntry`, `CatalogError`, `publish`, `encode`, `decode`, `load_graph`) storing v1 lens plan wire bytes in any `BlobBackend` with a canonical CBOR catalog sorted by schema pair and BLAKE3/`plan_hash` verification on load.                                                                                                                                                                                                                                                                                                                              |

## Distributed lease conformance

The [lease codec](../../crates/id-core/src/jini_lease/codec.rs) accepts closed,
canonical CBOR maps. Wire records express durations in milliseconds, not a
wall-clock expiration timestamp. After receipt, anchor the granted duration
once to the caller's local monotonic clock. Do not interpret its deadline as a
portable timestamp.

| Boundary                                                                       | Expected result                                                                                                            |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| Canonical signed token                                                         | Verify, decode and re-encode to the same bytes. Cancellation records and renewal delegates have separate round-trip cases. |
| Noncanonical CBOR or trailing bytes                                            | Return `LeaseError::Cbor` with the canonical codec's reason, such as `KeysOutOfOrder` or `TrailingBytes`.                  |
| Well-formed unsigned schema version other than 1                               | Return `LeaseError::UnsupportedVersion`, not a framing error.                                                              |
| Additional field in a closed map                                               | Return `LeaseError::UnknownField`; a receiver does not silently ignore an unsupported field.                               |
| Optional renewal delegate absent vs. explicit null                             | Omission is valid. An explicitly null value returns `LeaseError::InvalidField`.                                            |
| Monotonic instant at the grant or just before the deadline                     | Active. The interval includes the grant and excludes the deadline.                                                         |
| Monotonic instant at the deadline                                              | Expired, with zero remaining milliseconds.                                                                                 |
| Monotonic instant before the grant                                             | Not active. Remaining time is capped at the granted duration; renewal reports `MonotonicClockRegression`.                  |
| Deadline addition overflows                                                    | Saturate at `u64::MAX`; that instant is still outside the active interval.                                                 |
| Fence epoch at zero, behind the current epoch, or incremented past the maximum | Return `InvalidEpoch`, `StaleEpoch`, or `EpochOverflow`, respectively.                                                     |

The exact witnesses are in the [lease tests](../../crates/id-core/src/jini_lease/tests.rs):
`canonical_cbor_strict_decoding_and_tamper_detection`,
`local_lease_window_boundaries_saturation_and_regression`,
`wire_format_has_zero_wall_clock_timestamps_and_clock_skew_immunity`, and
`lease_fence_monotonicity_stale_rejection_and_u64_max_overflow`. Run
`cargo test --locked -p id-core --lib jini_lease::` from `pkgs/id` on the
[Fleet runner](../../../../pkgs/fleet/doc/agents/remote-build-and-test.md).
These cases describe the library boundary, not live host lease enforcement
or a guarantee that network delays are bounded.

## Sealed blob migration conformance

The [IDBM payload codec](../../crates/id-core/src/graph/blob_migration/crypto.rs)
is distinct from the [store's migration metadata codec](../../crates/id-store/src/blob_migration/codec.rs).
The former is a binary authenticated payload; the latter stores plans, staged
artifacts and pins as closed canonical CBOR records. Do not parse one as the
other.

| Wire region  | Meaning                                                                  |
| ------------ | ------------------------------------------------------------------------ |
| Bytes 0–7    | IDBM magic, version, cipher suite, encryption profile and reserved byte. |
| Bytes 8–39   | Big-endian encryption epoch and 24-byte nonce.                           |
| From byte 40 | Ciphertext followed by its 16-byte authentication tag.                   |

| Boundary                                                              | Expected result and witness                                                                                                                                                              |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Header too short or inconsistent with the expected encryption binding | `InvalidSealedFormat`, not an unsupported migration-plan schema. See `zero_key_receipt_and_verify_reject_plaintext_substitution_and_framing_violations`.                                 |
| Well-framed ciphertext or associated context fails authentication     | Reject opening. The authentication tag is not an independent checksum, and a content hash does not replace context authentication. See `aead_tamper_aad_mismatch_and_zero_key_rejected`. |
| Multiple authorized epoch rotations                                   | Each verified migration keeps its own lineage link and preserves the logical object. See `multi_hop_aead_rotation_chain_and_lineage_graph`.                                              |
| Restart after plan or stage, before commit                            | The source remains intact and the migration can be recovered. See `crash_after_planned_and_crash_after_staged_recover_cleanly`.                                                          |
| Staged payload bytes fail verification                                | Refuse commit without writing the target. See `commit_migration_rejects_corrupted_staged_payload_bytes_without_writing_target`.                                                          |

The first three cases live in the [core migration tests](../../crates/id-core/src/graph/blob_migration/tests.rs);
the last two are in the [store migration tests](../../crates/id-store/src/blob_migration/tests.rs).
Run the `blob_migration::` library filter in `id-core` and `id-store` separately
on Fleet. These tests cover codec and local durable state boundaries, not live
cross-host key rotation or the deletion of previously distributed copies.

## Opt-in Postgres record-store capability profile (`id-store-postgres`)

The non-default workspace crate `pkgs/id/crates/id-store-postgres` (ID/Atlas 9110-10, `#10175`, linked by the root `id` package only when the explicit `postgres-profile` feature is enabled) declares the conservative `RecordStorePort` capability profile (`PostgresProfile`) that a Postgres adapter must satisfy without opening a database connection or embedding credentials.

| Item                  | Value                                                                                                                                                                                         |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Feature gate          | `postgres-profile` on the root `id` package (excluded from default builds and default workspace members).                                                                                     |
| Constructor / traits  | `PostgresProfile::new(resource_id, scope)` implementing `id_core::port::Port` and `RecordStorePort` (`PortKind::RecordStore`, `PORT_CONTRACT_VERSION`).                                       |
| Optional capabilities | `CapabilityId::SCAN`, `TXN_MULTI_RECORD` (`"store.txn.multi-record"`), `TXN_WHOLE_DATABASE` (`"store.txn.whole-database"`).                                                                   |
| Guarantees            | `SemanticGuarantees { durable: false, atomic_commit: true, .. }` — makes no unconditional durability claim because durability depends on server storage and synchronous-commit configuration. |

## Test vectors

`pkgs/id/test-vectors/` contains exactly 4 files. They are conformance fixtures, not stores.

| File                              | Schema / content                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `schema.json`                     | A JSON Schema (draft 2020-12) titled "ID/Atlas shared conformance test vectors", with `schema_version` const `1`. `port_kind` is one of `record_store`, `blob_store`, `event_log`, `world_store`, `object_bucket`, `message_stream`, `request_transport`. Operations are `negotiate`, `append`, `read`, `ack`. Negotiation outcomes are `granted`, `unsupported_capability`, `version_mismatch`. |
| `atlas-content-hash-v1.json`      | `"schema": "atlas-content-hash-compatibility-v1"`. It records the Atlas `chunks.content_hash` field as `producer_unavailable` with empty vectors, and states the interop claim verbatim: "forbidden: do not equate Atlas chunks.content_hash with any ID ContentId profile".                                                                                                                     |
| `legacy-artifact-signatures.json` | `"schema": "id-atlas-signed-artifact-profiles/v1"`. It pins the legacy `id-artifact-serde-json` signed-bytes definition, the SHA-256 hash rule and the Ed25519 signature rule, using a test-only Ed25519 key (seed = 32 × `0x07`). The file itself warns that this key is never a production key.                                                                                                |
| `vfs-location-v1.json`            | `"profile": "atlas.vfs-location/v1"`. The golden vectors for the VFS location-record profile v1 (#14177): named records whose typed `LocationView` projections the `id-core` `vfs_location` reading is checked against. The file's own note says expectations are regenerated only by hand review against the profile note.                                                                      |

## `id compact`: event-store compaction

`id compact [--retain-recent <N>] [--json]` runs a one-shot retention pass over the local event store: it reclaims the bytes of live-class events — the chat-message kind is the one live class the node-wide policy declares — beyond each author's most recent `N` applied events, while durable kinds, checkpoints and the retained recent history are never touched. A compacted event keeps its presence, applied verdict and causal edges as a residue in the `compacted` table (see [Events](../concepts/events.md)). The command reports how many events lost their bytes (`reclaimed=<N>`). `--retain-recent` defaults to 100 (`DEFAULT_RETAIN_RECENT` in `crates/id-cli/src/commands/compact.rs`); `--json` prints one JSON object instead of the line. The store admits one opener, so the command fails while `id serve` holds the store rather than waiting on its lock.

## Worked example

Toy data: a node stores one file, renames it twice in the same second, and an operator reads the resulting on-disk state.

```text
> put report.txt report
> rename report report-v2
> rename report-v2 report-final
```

What exists afterwards:

| Place             | Entry                                                                                                                                                                                                                         |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.iroh-store/`    | One blob (the toy bytes), referenced by the live name `report-final`; the redb name index holds the archive names below.                                                                                                      |
| Tag store         | `report-final` carries the identity keys `name`, `file`, `path` and the first-write `origin` key, plus `archive.replace` naming its archives.                                                                                 |
| Archive names     | `report.archive.1700000000` and `report-v2.archive.1700000000`, each carrying `archive.owner`. Because both renames landed in the same second, the second archive's suffix was bumped until free if the first claim collided. |
| Name refusal      | A later attempt to store a user file literally named `report.archive.1700000000` is refused with `ReservedArchiveName`; `report.archive.notes` would be accepted.                                                             |
| `events.redb`     | The `meta` table reads `id.events.store.v9`; the rename operations appear as events whose headers are canonical CBOR under the domain tag `id.events.v1`.                                                                     |
| `directory.jsonl` | Unchanged by file operations: it records account, group, member, tier and friend entries only — 17 kinds, none of them a file kind.                                                                                           |

## Canonical living specifications and CI

- **Plaza ABI v1 (`roc-world`):** [`ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`host.zig`](../../examples/roc-world/host/src/host.zig) and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** [`ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same `8` `roc_*` guest callbacks, verified in [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** [`platform.roc`](../../examples/roc-stdio/platform.roc) defines the `3`-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest `roc_wants` declarations, ceilings, and refusal semantics.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

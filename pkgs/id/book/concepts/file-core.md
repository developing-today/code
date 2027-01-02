# The file core: content addressing, names and tags

## Content addressing

The file core has two halves: immutable bytes and mutable names. Bytes are stored once, in the blob store, and addressed by hash. A name points at a hash. Changing a file writes new bytes under a new hash and moves the name; the old bytes stay in the store until garbage collection.

The store is iroh-blobs. On disk it is an `FsStore` (redb plus data files) in `.iroh-store/`, with the iroh-docs store under `.iroh-store/docs/`. `id serve --ephemeral` uses the in-memory variant and loses content on exit. `STORE_PATH = ".iroh-store"` and `open_store` / `StoreType` (`Persistent(FsStore)` or `Ephemeral(MemStore)`) are the library entry points in `id-store`.

A hash is the only content identity the CLI exposes. Commands that take a hash take 64 hex characters: `id get-hash` takes a hash and an output path, `id put-hash` stores a single source hash-only, and the gallery commands reject a hash that is not 64 hex characters with `invalid hash: expected 64 hex characters`. Storing the same bytes twice produces the same hash and one stored blob. Two store modes exist for names: `id put` stores bytes and binds a name; `id put --hash-only` and `id put-hash <SOURCE>` store bytes with no named tag. In the second mode the hash is the only handle the caller holds.

Both the blob store and the signed event chain use BLAKE3-256. In `id-store`, `iroh_blobs::Hash::new` computes unkeyed BLAKE3-256 over the exact blob bytes (`crates/id-store/src/content_store.rs`, matching `raw-blake3-256`), printed as 64 lowercase hex characters; the signed event chain likewise computes each operation ID as BLAKE3 over the received event bytes.

## Names

A file, in the FileOps definition, is a name bound to an immutable blob hash, plus tag-store metadata for that name (web-config survey §5.4). The name binding is an iroh-blobs tag. `id put notes.txt` stores the file `notes.txt` under the name `notes.txt`; `id put notes.txt:archive-copy` stores the same bytes under the name `archive-copy`, because the put syntax is `path:name`. Retrieval resolves the name to its current hash: `id get archive-copy` writes the current bytes for that name.

FileOps is the single implementation behind every surface: CLI, REPL, meta protocol and web all call the code in `crates/id-sync/src/fileops.rs` (facade path `src/fileops.rs`). Rename, copy and delete are FileOps operations, and FileOps maintains three identity metadata keys on write, rename and copy: `name`, `file` and `path`. On write, FileOps also stamps `created` and `origin` at first write (`PROVENANCE_TAG_KEYS`, with `origin` recording the origin node per #4973 and omitted on legacy files that already have `created`) and refreshes `modified` on every write.

The CLI has no top-level delete, rename or copy command. Those operations exist in the REPL (`delete`, `rename`, `copy`/`cp`), in the web API (`/api/rename`, `/api/copy`, `/api/delete`, `/api/restore`, `/api/hard-delete`) and in FileOps itself. The command surface is in [File commands: put, get, find and kin](../reference/cli-files.md).

## Two tag systems with one word

The word tag names two distinct systems, and this book keeps them apart.

The first system is metadata tags, run by `id tag`. A metadata tag is a key/value pair attached to a file name. The store is the tag store in `id-store`, backed by iroh-docs namespace pairs: a global namespace, a node-private namespace, and custom paired or single namespaces. Tag values are arbitrary bytes. On the web wire, a binary value travels as `value_b64`.

The second system is tag claims, run by `id claim`. A claim is a signed statement in the event store that a subject carries a name, with a scope of `shared` or `local`. Claims live in `id-store` (`tag_claims`) and the event log, they replicate with the log, and they carry authorship. Metadata tags carry no signature and no author. The claim commands are in [Groups, documents, claims and keys](../reference/cli-groups-identity.md); the identity and group model behind claims is in [Identity, the directory and groups](identity-directory.md). The design record that models claims as atomic-triple projections (decision of 2026-11-06) and the tag-scope design (#1793) are carried in [Design: capabilities and providers](../design/capabilities-providers.md).

## Metadata tags: set, delete, list

`id tag set <FILE> <KEY> [VALUE]` sets one value. Multiple values per key are allowed: setting the same key twice with two values leaves both values on the file. With no value, the command sets a key-only tag. Two binary-safe input forms exist. `--value-hex <HEX>` takes the value as hex, and `--value-file <PATH>` reads the value from a file, with `-` meaning stdin. The two flags conflict with each other and with the positional value.

`id tag del <FILE> <KEY> [VALUE]` deletes one value, or, with `--value-hex <HEX>`, the value named in hex. With no value at all, it deletes every value for the key plus the key-only tag.

`id tag list [FILE]` lists tags for one file, or for all files when the file argument is omitted. By default, a value that is not valid UTF-8 prints as `<binary N bytes>`, and values truncate at 256 bytes. `--no-truncate` prints full values, `--hex` prints non-UTF-8 values as hex (`0x...`), and `--binary` prints non-UTF-8 values as lossy UTF-8 text. The REPL forms of the tag commands have none of the `--value-hex`, `--value-file`, `--hex`, `--binary` or `--no-truncate` flags; those are clap-only (CLI survey §2.1).

Tag changes broadcast on the web surface as `TagEvent` JSON frames on `/ws/tags` (`#[serde(tag = "type")]` in `crates/id-store/src/tags.rs`), all carrying `type` and `ns`: `set` and `del` carry `subject`, `key` and an optional `value`; `del_all` carries only `ns` and `subject`; and `transfer` carries `ns`, `from`, `to` and `count`. The frame format is in [WebSocket protocols](../reference/websockets.md).

## Tag search

`id tag search <QUERY>...` takes structured terms, and all terms must match (logical AND). The term forms are:

- `key:` — the file has the key, with any value.
- `:value` — the file has the value, under any key.
- `key:value` — the file has that key with that value.
- `"literal"` — a quoted literal term.
- A bare term — matched case-insensitively across subject, key and value.

Quoted key and value positions are supported inside the `key:value` forms. Like `id tag list`, the CLI `id tag search` command (alias `find`) accepts `--hex`, `--binary` and `--no-truncate`. The same query syntax runs in the REPL (`tag search`, alias `tag find`) and in the web API at `GET /api/tags/search`, which takes `q` and `ns` parameters. The full tag command family is in [The tag family](../reference/cli-tags.md).

File search is a different matcher. `id find` and `id search` match queries against names and hashes with quality ordered exact, then prefix, then contains, case-insensitively. There is no glob or wildcard matching anywhere in `commands/find.rs`. The README once showed `id find "*.rs"` as if it were a glob pattern (disagreement CLI-8, resolved — `pkgs/id/README.md` now uses `id find ".rs"`); the literal query `*.rs` matches only a name or hash containing that exact character run.

## The tag registry

Namespaces are recorded in a registry file: `.iroh-meta/registry.json`, with `REGISTRY_VERSION = 1` (`crates/id-store/src/tags.rs`). The registry records the namespaces in use and the completion of the one-time migration described below. The registry is local node state. It is not a replicated document, and no command in the CLI survey reads or writes it directly; the tag commands operate on namespaces the registry tracks.

## Auto-tags and `id migrate-tags`

System-maintained keys are written automatically rather than typed by the user: `name`, `file` and `path` (the identity keys refreshed on write, rename and copy), `created` and `origin` (provenance keys stamped at first write), and `modified` (refreshed on every write). Files stored before the auto-tag rules existed can lack the identity keys.

`id migrate-tags` (alias `migrate`) repairs that state. It adds the `name` and `file` auto-tags where they are missing. It never overwrites an existing value. The REPL has the same command as `migrate-tags` / `migrate`. The command is idempotent in effect: a second run finds the tags present and adds nothing.

## Archives and the archive naming rule

Rename and replace do not destroy the previous binding. FileOps archives it. The archive name is `{name}.archive.{unix-ts}`: the live name, the literal segment `.archive.`, and the Unix timestamp in seconds. If that name is taken in the same second, the suffix is bumped (`{ts+1}`, then higher) until a free name is found, claimed under an in-process lock (#1612/#2462).

Archives carry metadata. The live name records `archive.rename` and `archive.replace` keys naming the archives it owns. Each archive records an `archive.owner` key naming its owner. Archives are dropped only with their owner. There is no per-archive delete operation.

The archive namespace is reserved at the writer, and the reservation test is exact. A candidate user file name whose final segment matches `{stem}.archive.{digits}` is refused with `ReservedArchiveName` when two conditions both hold: the characters after `.archive.` are all digits, and those digits parse as a `u64`. A name such as `field-notes.archive.draft` stays valid, because `draft` is not digits. A digit string too large for `u64` fails the second condition and is not an archive name under the rule. This digit-plus-`u64`-fit test is the finding recorded against #13291 and #4767: classification of an existing name as an archive turns on the suffix parsing as a `u64`, not on the `.archive.` segment alone. The web layer builds its soft-delete and restore pair on top of the same FileOps archive machinery; `FileOps::delete` itself is a hard delete of name, metadata and owned archives, while blob bytes survive until garbage collection. The delete, copy and transfer rules in full are in [Sync, replication and FileOps](sync.md).

## Two-tier blob storage and cross-namespace reachability

`crates/id-store/src/tiered_blobs.rs` (`TieredBlobs`, `ObjectTier`, `WritePolicy::WriteThrough`, `WritePolicy::WriteBack`, `TierStats`; IDEA-0494, #22834 / #32053) layers an S3-compatible object store (tier 2) behind the local blob backend (tier 1) using content-hash-only keys (`tier2_key`), verifying every tier-2 read against its hash before promoting it locally.

Because namespaces share one content-addressed blob store, [`crates/id-store/src/shared_blob_reachability.rs`](../../crates/id-store/src/shared_blob_reachability.rs) (`ReachabilityLedger`, `SweepPlan::Incomplete`, `MIN_GRACE_SECS = 86_400`, rejecting shorter grace windows with `ReachabilityError::GraceTooShort`; IDEA-0499, #22834 / #32053) plans garbage collection across all participating namespaces: nothing is collected while any namespace report is missing, reports never move a namespace's journal head backwards, unreachable blobs wait out at least `MIN_GRACE_SECS`, and actual deletion stays fenced through [`crates/id-store/src/gc.rs`](../../crates/id-store/src/gc.rs).

## Canonical living specifications and CI

- **Core file & tag implementation:** [`fileops.rs`](../../crates/id-sync/src/fileops.rs) (facade [`src/fileops.rs`](../../src/fileops.rs)), [`tags.rs`](../../crates/id-store/src/tags.rs) (`META_DIR = ".iroh-meta"`, `REGISTRY_FILE = "registry.json"`, `REGISTRY_VERSION = 1`), and [`tiered_blobs.rs`](../../crates/id-store/src/tiered_blobs.rs).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest file/storage capability `wants` declarations and provider side-contracts.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.

## Host ABI & Capability Boundary

Guest apps reading or mutating content-addressed files, names, and tags target three living Roc host ABI contracts (audited at `5ae638acf5e4`):

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).

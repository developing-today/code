# Behavioural Drift Audit: `id-bridge-irc`, `id-transport-nats`, `id-platform-gemini`, `id-import-atproto`, `id-import-notion`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `997aca18c49d0f431ba9bc88b1196b500a976a02`
- **Crate scope**:
  - `pkgs/id/crates/id-bridge-irc/src/{line,bridge}.rs`
  - `pkgs/id/crates/id-transport-nats/src/lib.rs`
  - `pkgs/id/crates/id-platform-gemini/src/{lib,curator}.rs`
  - `pkgs/id/crates/id-import-atproto/src/{lib,repo,blobs,live}.rs`
  - `pkgs/id/crates/id-import-notion/src/{lib,fidelity,reimport}.rs`
- **Summary**: **9 holds**, **0 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-bridge-irc` line parser enforces `MAX_LINE_BYTES = 8191 + 512`, `MAX_CHANNEL_LEN = 50`, `MAX_NICK_LEN = 32`, and `source_nick` strips before `!` or `@`. | `pkgs/id/crates/id-bridge-irc/src/line.rs:13-21, 36-45` | `pkgs/id/crates/id-bridge-irc/src/line.rs:13-21, 36-45` | `holds` | All three length constants and `source_nick` prefix stripping match the documented behaviour. |
| 2 | `id-bridge-irc` uses `BRIDGE_HOLDER = "irc"`, enforces `cap.holder == BRIDGE_HOLDER` in `admits()`, exposes `CreationDenial::QuotaExhausted` via `quota_exhausted()`, and provides `import`, `post`, and `record_posted`. | `pkgs/id/crates/id-bridge-irc/src/bridge.rs:28-31, 52-53` | `pkgs/id/crates/id-bridge-irc/src/bridge.rs:224-225, 455-457, 568, 594, 755` | `holds` | Holder check (`224-225`), `quota_exhausted()` (`455-457`), and `import`/`post`/`record_posted` (`568, 594, 755`) all match. |
| 3 | `id-transport-nats` defaults to `DEFAULT_DUPLICATE_WINDOW_MS = 120_000`, advertises `IDEMPOTENT_APPEND` only when `config.duplicate_window_ms > 0`, and `NatsStream::restart()` rebuilds the dedup index for file storage while clearing it for memory storage. | `pkgs/id/crates/id-transport-nats/src/lib.rs:33-40, 50-55` | `pkgs/id/crates/id-transport-nats/src/lib.rs:70, 161-162, 260-264` | `holds` | Constant (`70`), conditional capability advertisement (`161-162`), and storage-dependent restart dedup handling (`260-264`) match. |
| 4 | `id-platform-gemini` bounds metadata to `MAX_GEMINI_META_BYTES = 1024`, stripping control characters and truncating UTF-8 safely. | `pkgs/id/crates/id-platform-gemini/src/lib.rs:35-53` | `pkgs/id/crates/id-platform-gemini/src/lib.rs:35-53` | `holds` | Control-char stripping and UTF-8 boundary-safe truncation at 1024 bytes match the module docs. |
| 5 | `id-platform-gemini` curator fixes `CURATOR_HOLDER = "gemini-viewer"`, `PAGE_KIND = "gemini-page"`, `LINK_KIND = "gemini-link"`, `MAX_CAPTURE_BYTES = 1024 * 1024`, checks capture size before creation in `file_capture()`, and exposes `quota_exhausted()`. | `pkgs/id/crates/id-platform-gemini/src/curator.rs:13-26, 43-53` | `pkgs/id/crates/id-platform-gemini/src/curator.rs:310-312, 375-385` | `holds` | Constants match; `file_capture()` checks `MAX_CAPTURE_BYTES` before creating the record (`375-385`), and `quota_exhausted()` is implemented (`310-312`). |
| 6 | `id-import-atproto` exposes CAR ingestion (`ingest_car`), blob reference extraction and fetching (`blob_references`, `fetch_missing_blobs`), and live stream parsing/application (`parse_jetstream_event`, `parse_firehose_frame`, `apply_event`). | `pkgs/id/crates/id-import-atproto/src/lib.rs:15-48` | `pkgs/id/crates/id-import-atproto/src/repo.rs:126`, `blobs.rs:66, 164`, `live.rs:157, 294, 555` | `holds` | Every documented entry point exists at the corresponding module location. |
| 7 | `id-import-notion` pins `NOTION_API_VERSION = "2025-09-03"` and injects transport via the `NotionApi` trait. | `pkgs/id/crates/id-import-notion/src/lib.rs:35-45` | `pkgs/id/crates/id-import-notion/src/lib.rs:35-45` | `holds` | `NOTION_API_VERSION = "2025-09-03"` and `NotionApi` trait abstraction match. |
| 8 | `id-import-notion` `generate_report()` calls `manifest.validate_inventory_reconciles()?` and `bail!`s if `!report.reconciles()`. | `pkgs/id/crates/id-import-notion/src/fidelity.rs:10-14` | `pkgs/id/crates/id-import-notion/src/fidelity.rs:135-136, 274-276` | `holds` | Both reconciliation checks are enforced in `generate_report()` (`135-136, 274-276`). |
| 9 | `id-import-notion` `reimport::import_ids()` maps `data_source` changes to `parent_id` and excludes `MissingFromSource`. | `pkgs/id/crates/id-import-notion/src/reimport.rs:33-55` | `pkgs/id/crates/id-import-notion/src/reimport.rs:33-55` | `holds` | `import_ids()` maps `data_source` changes to `parent_id` and omits `MissingFromSource` entries. |
| 10 | Caller-provided `NotionApi` transport neither retains nor logs the bearer token. | `pkgs/id/crates/id-import-notion/src/lib.rs:39-41` | External `NotionApi` transport implementation (outside `id-import-notion`) | `unverifiable` | `id-import-notion` defines only the trait boundary; token retention/logging must be audited in the concrete caller transport crate. |

## Follow-Up Findings

No behavioural drift was found across `id-bridge-irc`, `id-transport-nats`, `id-platform-gemini`, `id-import-atproto`, or `id-import-notion`. All 9 statically checkable claims match the implementation at `997aca18c49d`.

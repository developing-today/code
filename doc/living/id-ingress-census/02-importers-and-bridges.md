# pkgs/id Ingress-Path Census — Part 2: External Importers & Protocol Bridges

- **Snapshot commit**: `a403639abde997202067f6d84122eee251e46386`
- **Generated (UTC)**: `2026-12-09T18:38:33Z`
- **Tracking**: Refs #20791, Refs #10192, Refs #20785
- **Method**: Derived from public ingress, import, apply, parse, and publish entry points across `pkgs/id/crates/id-import-atproto/`, `pkgs/id/crates/id-import-notion/`, `pkgs/id/crates/id-bridge-irc/`, `pkgs/id/crates/id-android-remote/`, `pkgs/id/src/hosted_ingest.rs`, and `pkgs/id/src/device_bridge.rs`, cross-referenced against `pkgs/id/tests/operation-path-inventory.md` and `pkgs/id/crates/id-store/src/admission.rs`.

## Discovered Ingress Paths

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| ATProto CAR repository ingest | `crates/id-import-atproto/src/repo.rs:126` (`ingest_car`) | Decoded ATProto repo records & CAR blocks | **No** | **No** | Unit tests in `repo.rs` | File issue: wire ATProto CAR/live import through `AdmissionPipeline` and add inventory row. |
| ATProto apply ingest to store | `crates/id-import-atproto/src/apply.rs:137` (`apply_ingest`) | Local `id` store records & blob refs | **No** | **No** | Unit tests in `apply.rs` | Same follow-up issue as ATProto CAR ingest. |
| ATProto file-backed CAR apply & manifest save | `crates/id-import-atproto/src/store_file.rs:208` (`apply_car`), `:175` (`save_manifest`) | File-backed store & import manifest | **No** | **No** | Unit tests in `store_file.rs`; `tests/live_file_inventory.rs` | Same follow-up issue as ATProto CAR ingest. |
| ATProto live Jetstream / Firehose event apply | `crates/id-import-atproto/src/live.rs:555` (`apply_event`), `parse_jetstream_event` (`:157`), `parse_firehose_frame` (`:294`) | Live-applied external ATProto events into local store | **No** | **No** | Unit tests in `live.rs` | Same follow-up issue (external network stream writing retained records). |
| Notion export reimport & atomic save | `crates/id-import-notion/src/reimport.rs:72` (`plan_reimport`), `crates/id-import-notion/src/lib.rs:932` (`save_atomic`) | Imported Notion pages, databases, comments, rows | **No** | **No** | 12 integration tests under `crates/id-import-notion/tests/recorded_*.rs` | File issue: add `AdmissionPipeline` adapter & inventory row for Notion import/reimport. |
| IRC bridge message import | `crates/id-bridge-irc/src/bridge.rs:594` (`import`), `:224` (`admits`) | Bridged IRC channel messages written into `id` store | **No** (custom `admits` filter only) | **No** | `crates/id-bridge-irc/tests/bridge.rs` | File issue: wrap IRC bridge `import` behind `AdmissionPipeline` and add inventory row. |
| Hosted export downstream ingest | `src/hosted_ingest.rs:272` (`ingest_import`) | Local node store hydrated from hosted export bundle | **No** (consumes raw `hosted_export::verify_import` token, bypassing `HostedImportAdmission`) | Partial overlap with `P-ING-05` (`src/hosted_export.rs :: verify_import`) | Unit tests in `src/hosted_ingest.rs` | File issue: migrate `ingest_import` to require `HostedImportAdmission` receipt so `P-ING-05` can close `partial` -> `gated`. |
| Device bridge manifest & wants publish | `src/device_bridge.rs:298` (`publish_manifest`), `:325` (`publish_wants`) | Cross-device sync manifest / wants state | **No** | **No** | Unit tests in `src/device_bridge.rs` | Evaluate in follow-up issue: classify whether device-bridge manifests require an inventory row and pipeline gate. |
| Android remote session & view frame ingress | `crates/id-android-remote/src/lib.rs:174` (`parse_session_update`), `:388` (`parse_view_frame`) | Remote client session state (non-retained UI/input frames) | **No** | **No** | Unit tests in `crates/id-android-remote/src/lib.rs` | Document as non-retained UI input boundary unless remote sessions persist state. |

## Key Findings

1. **Three full external-importer crates (`id-import-atproto`, `id-import-notion`, `id-bridge-irc`) are completely absent from `pkgs/id/tests/operation-path-inventory.md`** and write externally-originated data (including live network streams via ATProto Jetstream/Firehose and IRC bridge lines) without passing through `AdmissionPipeline` (`pkgs/id/crates/id-store/src/admission.rs`).
2. **`src/hosted_ingest.rs :: ingest_import` directly explains why `P-ING-05` remains `partial`**: `hosted_ingest.rs` accepts a `VerifiedImport` token directly from `hosted_export::verify_import` rather than requiring an `AdmissionReceipt` minted by `HostedImportAdmission::admit_import`.

# Ingress-path census for pkgs/id — code#20791

- Census date: 2026-12-11 (lane 0722-V, delta PRESS). Issue:
  developing-today/code#20791 ("Ingress-path census for pkgs/id",
  spec-gen producer programme seed, epic #20785, refs #10192).
- Base: `main` of developing-today/code as read live on 2026-12-11
  via the GitHub API (recursive tree of `pkgs/id`, 5,873 entries /
  5,146 blobs, not truncated; file contents read raw for the files
  named below).

## Method

1. Enumerated candidate ingress surfaces from the code tree itself,
   not from the existing inventory: every crate under
   `pkgs/id/crates/`, the root crate's `src/` modules, and
   `hosted-worker/src/`, screened for entry points by which
   externally-originated data can reach a store (ingest, import,
   sync, restore, relay, upload, replication, bridge surfaces).
2. Read the existing inventory
   (`pkgs/id/tests/operation-path-inventory.md`, 39,260 B) in full
   and the canonical path-ID list in
   `pkgs/id/tests/admission_path_coverage.rs`.
3. For every inventory row, verified against the tree at this base:
   the named entry-point file exists, and the named bypass test file
   exists.
4. Code-read (full file) the candidate surfaces the inventory does
   not name: `crates/id-import-atproto/src/lib.rs`,
   `crates/id-import-notion/src/lib.rs`, `src/hosted_ingest.rs`,
   `crates/id-sync/src/relay_ingest.rs`. Surfaces identified from
   the tree only are marked "tree-derived" and were not code-read;
   they carry proposals, not verdicts.

## A. Inventory rows confirmed (17 of 17)

Every row of `tests/operation-path-inventory.md` maps to a real path
at this base: entry-point file present, bypass-test file present
(except the two rows the inventory itself marks MISSING). No row is
orphaned. Statuses are the inventory's own (this census does not
re-audit gate quality).

| ID        | Path                                 | Entry point (verified present)                | Bypass test (verified present)                      | Status (per inventory) |
| --------- | ------------------------------------ | --------------------------------------------- | --------------------------------------------------- | ---------------------- |
| P-ING-01  | Signed envelope admission            | `crates/id-sync/src/envelope.rs`              | `tests/friend_envelope_admission.rs`                | partial                |
| P-ING-02  | Peer envelope protocol accept        | `crates/id-sync/src/envelope_net.rs`          | MISSING (per inventory)                             | partial                |
| P-ING-03  | Meta protocol request/response       | `crates/id-sync/src/protocol.rs`              | `tests/meta_protocol_admission.rs`                  | partial                |
| P-ING-04  | Web HTTP routes                      | `crates/id-web/src/routes.rs`                 | `crates/id-web/tests/web_route_admission.rs`        | partial                |
| P-ING-05  | Hosted export import                 | `src/hosted_export.rs`                        | `tests/hosted_export_admission.rs`                  | partial                |
| P-ING-06  | Backup mesh upload/delete            | `src/backup.rs`                               | `tests/backup_admission.rs`                         | gated                  |
| P-WR-01   | Group membership operation admission | `crates/id-core/src/membership/gate.rs`       | `tests/membership_scenarios.rs`                     | gated                  |
| P-WR-02   | Event store ingest                   | `crates/id-events/src/event_store/ingest.rs`  | `hosted-worker/test/bridge-do.test.ts`              | gated                  |
| P-WR-03   | World journal commit                 | `crates/id-worlds/src/world_store.rs`         | `crates/id-worlds/tests/world_journal_admission.rs` | partial                |
| P-WR-04   | Grant and key presentation           | `src/grant_service.rs`                        | inline in `src/grant_service.rs`                    | gated                  |
| P-RD-01   | Blob fetch                           | `src/blob_gate.rs`                            | `tests/blob_gate.rs`                                | gated                  |
| P-RD-02   | Blob observe                         | `src/blob_gate.rs`                            | `tests/blob_gate.rs`                                | gated                  |
| P-SY-01   | Event log sync between peers         | `crates/id-sync/src/log_sync.rs`              | inline in `crates/id-sync/src/log_sync.rs`          | gated                  |
| P-SY-02   | DHT discovery                        | `crates/id-sync/src/dht.rs`                   | `tests/dht_opt_in.rs`                               | gated                  |
| P-QY-01   | Federated query slices               | `crates/id-sync/src/federation/slices/mod.rs` | MISSING (per inventory)                             | unmigrated             |
| P-BU-01   | Object bucket adapters               | `crates/id-core/src/port.rs`                  | `tests/port_contract.rs`                            | unmigrated             |
| P-PORT-01 | Store port boundary                  | `crates/id-core/src/port.rs`                  | `tests/store_port_boundary.rs`                      | gated                  |

The canonical list in `tests/admission_path_coverage.rs` contains
exactly these 17 IDs — inventory and coverage test agree.

## B. Code-derived paths with no inventory row (misses)

Each miss has a follow-up artifact, per the census acceptance
criteria: a filed issue for the code-read gaps, a proposal in this
document for the tree-derived candidates.

| #   | Path                                                                    | Code location (evidence)                                                                                                                                                                 | Admission adapter?                                                                                                    | Inventory row?                                                             | Tests?                                                                       | Follow-up          |
| --- | ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ------------------ |
| B-1 | AT Protocol import (CAR ingest, PDS blob fetch, live firehose follow)   | `crates/id-import-atproto/src/lib.rs` (modules `repo::ingest_car`, `apply`, `blobs`, `live`); applies into `apply::RecordStore` / file-backed store; CLI `id-import-atproto apply\|show` | No — own verification (CAR block-hash, commit signature, MST walk); live ops explicitly not commit-signature verified | No                                                                         | Yes — `crates/id-import-atproto/tests/live_file_inventory.rs` + module tests | Filed: #22434      |
| B-2 | Notion workspace import (API crawl + export-archive reading + reimport) | `crates/id-import-notion/src/lib.rs` (modules `content`, `comments`, `databases`, `rows`, `export`, `reimport`, `harness`); 0 `admission` references in lib.rs                           | No                                                                                                                    | No                                                                         | Yes — `crates/id-import-notion/tests/recorded_*.rs` suites                   | Filed: #22435      |
| B-3 | Chained-message relay ingest                                            | `crates/id-sync/src/relay_ingest.rs`; gate is `crate::relay_gate::RelayGate::decide`; ALPN `/id-chained-relay/1`; forwarded messages are delivered locally by the host's `ChainedSink`   | No — relay gate, not the admission pipeline                                                                           | No (P-ING-02 covers `envelope_net::answer_frames`, a distinct entry point) | Inline ingest acceptance tests in the module                                 | Filed: #22436      |
| B-4 | World replication receiver                                              | `crates/id-worlds/src/world/replication_receiver.rs`                                                                                                                                     | Unknown — tree-derived, not code-read                                                                                 | No                                                                         | Unknown                                                                      | Proposal P-1 below |
| B-5 | IRC bridge                                                              | `crates/id-bridge-irc/src/bridge.rs`, `line.rs`; tests `crates/id-bridge-irc/tests/bridge.rs`                                                                                            | Unknown — tree-derived, not code-read                                                                                 | No                                                                         | Yes (bridge tests)                                                           | Proposal P-2 below |
| B-6 | Hosted tenant worker upload; hosted transfer/migration                  | `hosted-worker/src/tenant-worker-upload.ts`; `src/hosted_transfer.rs`; `src/hosted_migration.rs`                                                                                         | Unknown — tree-derived, not code-read                                                                                 | No (P-ING-05 covers `hosted_export::verify_import` only)                   | Unknown                                                                      | Proposal P-3 below |

Proposals (for the inventory's owning lanes; each asks the same
question as the filed issues — add a row + canonical-list entry
stating the path's gate honestly, or record a scoped exclusion):

- P-1 (B-4): confirm whether `replication_receiver.rs` accepts
  externally-originated world data into a store outside the
  P-WR-03 journal-admission path; if it does, it needs a row.
- P-2 (B-5): confirm whether the IRC bridge writes externally
  originated messages into any id store; if it is display-only,
  record the exclusion.
- P-3 (B-6): confirm whether tenant-worker upload and
  hosted transfer/migration move externally-originated data into a
  store outside P-ING-05/P-WR-02; inventory the apply step or
  record the exclusion.

## C. Derived path checked and found covered

- Hosted import apply step — `src/hosted_ingest.rs` (code-read):
  downstream of P-ING-05's `hosted_export::verify_import`; applies
  each verified object through the event store's normal ingest
  (`EventStore::ingest`, the P-WR-02 path) and places blobs into the
  node's blob store by content hash. Not a separate gap; noted here
  so a later census does not re-flag it. A one-line cross-reference
  from P-ING-05's row to `hosted_ingest.rs` would make this visible
  in the inventory itself.

## Completeness statement

The inventory's own verdict stands and this census agrees:
completeness is NOT COMPLETE — 2 rows are `unmigrated`, 6 are
`partial`, and this census adds 3 code-read un-inventoried ingress
paths (B-1…B-3, filed as #22434, #22435, #22436) plus 3
tree-derived candidates (B-4…B-6, proposals P-1…P-3) that the
inventory and the coverage test's canonical list do not mention.
No inventory row was found orphaned.

## Re-deriving this census

Re-run the method above at a new base: recursive tree of
`pkgs/id`, screen the same surfaces, diff against
`tests/operation-path-inventory.md` and the canonical list in
`tests/admission_path_coverage.rs`. Any new normal path added to
`pkgs/id` requires a new inventory row in the same change (the
inventory's own maintenance rule).

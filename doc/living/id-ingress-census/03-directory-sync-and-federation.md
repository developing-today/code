# pkgs/id Ingress-Path Census — Part 3: Directory, Sync, & Federation Surfaces

- **Snapshot commit**: `a403639abde997202067f6d84122eee251e46386`
- **Generated (UTC)**: `2026-12-09T18:38:33Z`
- **Tracking**: Refs #20791, Refs #10192, Refs #20785
- **Method**: Derived from `pkgs/id/crates/id-directory/src/`, `pkgs/id/crates/id-sync/src/`, and `pkgs/id/crates/id-sync/src/federation/`, cross-referenced against `pkgs/id/tests/operation-path-inventory.md` (`P-ING-01..03`, `P-SY-01..02`, `P-QY-01`) and `pkgs/id/crates/id-store/src/admission.rs`.

## 1. `crates/id-directory` Ingress Paths (All Uninventoried)

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Directory peer message receive & log append | `crates/id-directory/src/directory.rs:1375` (`receive`), `:650` (`append`), `:1317` (`accept_friend`), `:968` (`create_group`) | Directory state & append-only directory log | **No** | **No** | Unit tests in `directory.rs` (0 files in `crates/id-directory/tests/`) | File issue: route directory `receive`/`append` mutations through `AdmissionPipeline` and add inventory row. |
| Directory auth challenge/acceptance | `crates/id-directory/src/directory_auth.rs:397` (`accept`) | Authenticated directory session state | **No** | **No** | Unit tests in `directory_auth.rs` | Cover alongside directory ingress issue. |
| Seitan invite token admission & redemption | `crates/id-directory/src/seitan/admit.rs:155` (`admit`), `crates/id-directory/src/invites/event.rs:529` (`admits_redemption`) | Group/friend invitation redemption state | **No** (custom token verification only) | **No** | Unit tests in `invites/event.rs` (none in `seitan/admit.rs`) | File issue: integrate invite/seitan redemption with `AdmissionPipeline` + add bypass tests. |
| Keyset pairing & recovery rotation | `crates/id-directory/src/keyset_pairing.rs:156` (`accept`), `crates/id-directory/src/recovery.rs:440` (`apply_rotation`) | Persistent keyset file & identity key rotation state | **No** | **No** | Unit tests in `keyset_pairing.rs` and `recovery.rs` | File issue: gate identity/keyset rotation writes and add inventory row. |

## 2. Uninventoried `crates/id-sync` Surfaces (Outside `P-ING-01..03`, `P-SY-01..02`)

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Relay message forward / ingest | `crates/id-sync/src/relay_ingest.rs:74` (`forward_message`), `:204` (`forwarded`) | Relay forwarding queue / store | **No** | **No** | Unit tests in `relay_ingest.rs` | File issue: add inventory row and evaluate `AdmissionPipeline` wiring for relay ingest. |
| Artifact store receive & snapshot page apply | `crates/id-sync/src/artifact.rs:857` (`insert_received`), `:1290` (`apply_page`), `:1167` (`append`) | Synced artifact store & snapshot pages | **No** | **No** | Unit tests in `artifact.rs` | File issue: wire artifact receive/page-apply through `AdmissionPipeline` and add inventory row. |
| Peer registry import & publish | `crates/id-sync/src/registry.rs:433` (`import`), `:479` (`publish`) | Local peer/world registry state | **No** | **No** | Unit tests in `registry.rs` | File issue: wire registry `import` through `AdmissionPipeline` and add inventory row. |

## 3. `crates/id-sync/src/federation/` vs `P-QY-01`

`operation-path-inventory.md` row `P-QY-01` currently states that `crates/id-sync/src/federation/slices/mod.rs :: B_SLICE_REGISTRY` is registry-only and that query slices (query grants, query privacy, signed receipts) are not yet implemented. Code inspection at `a403639abde997202067f6d84122eee251e46386` shows substantial federation ingest and query-slice implementations are now checked in, none of which route through `AdmissionPipeline`:

| Path | Code location (verified at `a403639abd`) | Current gate mechanism | `AdmissionPipeline` adapter? | Inventory row? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- |
| Federation record store receive / version append | `crates/id-sync/src/federation/record_store.rs:1095` (`receive`), `:725` (`append_version`), `:741` (`put_report`) | Custom envelope decode + store check | **No** | **No** | File issue: add federation record-store ingress row & wire through `AdmissionPipeline`. |
| Slice B02 key revocation admit | `crates/id-sync/src/federation/slices/b02_key_revocation.rs:447` (`admit`), `:490` (`apply_revocation`) | Slice-local revocation check | **No** | **No** (referenced indirectly by `P-WR-02` hosted B02) | Track under federation admission reconciliation issue. |
| Slice B07 conflict report ingest | `crates/id-sync/src/federation/slices/b07_conflict_report.rs:568` (`ingest`) | Slice-local decode/ingest | **No** | **No** | Track under federation admission reconciliation issue. |
| Slice B09 anti-entropy receive | `crates/id-sync/src/federation/slices/b09_anti_entropy.rs:253` (`receive`) | Slice-local receive | **No** | **No** | Track under federation admission reconciliation issue. |
| Slice B18 query privacy admit | `crates/id-sync/src/federation/slices/b18_query_privacy.rs:392` (`admit`) | Slice-local privacy gate | **No** | Stale `P-QY-01` ("not yet implemented") | Update `P-QY-01` and wire B18/B19 into shared admission pipeline. |
| Slice B19 signed receipt accept | `crates/id-sync/src/federation/slices/b19_signed_receipt.rs:450` (`accept`) | Slice-local receipt verification | **No** | Stale `P-QY-01` ("not yet implemented") | Update `P-QY-01` and wire B18/B19 into shared admission pipeline. |
| Slice B23 routing state ingest | `crates/id-sync/src/federation/slices/b23_routing_state.rs:307` (`ingest`) | Slice-local routing ingest | **No** | **No** | Track under federation admission reconciliation issue. |
| Slice B27 claim log append | `crates/id-sync/src/federation/slices/b27_claim_log.rs:386` (`append`) | Slice-local claim log append | **No** | **No** | Track under federation admission reconciliation issue. |
| Slice B32 ingest gate | `crates/id-sync/src/federation/slices/b32_ingest_gate.rs:284` (`admit`) | Slice-local `Admission` struct (`:210`) | **No** | **No** | Reconcile `b32_ingest_gate::Admission` with `id-store::admission::AdmissionPipeline`. |

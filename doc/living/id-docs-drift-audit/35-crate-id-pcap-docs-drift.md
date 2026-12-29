# ID Docs Drift Audit -- Slice 35: Crate `id-pcap` Docs and Book Contract

- **Snapshot commit**: `4de1626b2c3146453f5c253e2395598c1c0978ec`
- **Generated (UTC)**: `2026-12-29T02:54:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-pcap/src/lib.rs:1-40` (crate module docs)
  - `pkgs/id/crates/id-pcap/src/receipts.rs:1-50` (B19 receipt binding docs)
  - `pkgs/id/crates/id-pcap/Cargo.toml:1-25` (description, features, dependencies)
  - `pkgs/id/book/concepts/architecture.md:7,43`
  - `pkgs/id/book/development/layout.md:59`
  - `pkgs/id/book/library/crates.md:5,90`
  - `pkgs/id/book/library/facade.md:100`
- **Claims extracted**: `10`
- **Verdicts**: `10` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `PC-01` | `pkgs/id/book/library/crates.md:90`; `layout.md:59` | `id-pcap` declares `1` public module (`pub mod receipts;`) gated on default-on feature `receipts = ["dep:ed25519-dalek", "dep:id-sync", "dep:sha2"]`. | `pkgs/id/crates/id-pcap/src/lib.rs:49-50` (`#[cfg(feature = "receipts")] pub mod receipts;`); `pkgs/id/crates/id-pcap/Cargo.toml:10-14` (`default = ["receipts"]`, exact dep list). | **holds** | None |
| `PC-02` | `pkgs/id/book/concepts/architecture.md:43`; `crates.md:90` | Production workspace dependencies are `id-core` and optional `id-sync`; `id-pcap` has no workspace dependents and is not a default member. | `pkgs/id/crates/id-pcap/Cargo.toml:16-24`; `pkgs/id/Cargo.toml:26` (in `members`, absent from `default-members` lines `69-95`); zero workspace `Cargo.toml` files depend on `id-pcap`. | **holds** | None |
| `PC-03` | `pkgs/id/crates/id-pcap/src/lib.rs:15-17` | `PhaseRecord` decode refuses duplicate JSON keys via `id_core::json_unique` and refuses unknown fields by typed decode. | `pkgs/id/crates/id-pcap/src/lib.rs:837` invokes `id_core::json_unique::parse_json_without_duplicate_keys(text)` before typed deserialization. | **holds** | None |
| `PC-04` | `pkgs/id/crates/id-pcap/src/lib.rs:23-25` | Graph-native phase objects use `kind = "id.pcap.phase.v1"` with canonical record body, `prev_phase_receipt_cid`, and referenced blob links. | `PHASE_OBJECT_KIND = "id.pcap.phase.v1"` at `src/lib.rs:62`; `GraphPhaseObject::from_record` sets `kind: PHASE_OBJECT_KIND.to_owned()` at `src/lib.rs:536-538`. | **holds** | None |
| `PC-05` | `pkgs/id/crates/id-pcap/src/lib.rs:27-30` | Reader validation enforces limits before allocation (`MAX_PHASES_CEILING = 1024`, `MAX_BLOB_BYTES = 1 << 31`, `MAX_MANIFEST_BYTES = 1 << 20`, `MAX_RECORD_BYTES = 16 << 20`, `MAX_RECEIPTS_BYTES = 16 << 20`). | Constants declared at `src/lib.rs:65-77`; `max_phases` checked at `src/lib.rs:858`; blob cap checked in `validate_chain` (`948`) and `read_archive` (`1084`). | **holds** | None |
| `PC-06` | `pkgs/id/crates/id-pcap/src/receipts.rs:9-15` | Gatherer Witness uses B19 `Issuer::verify_present` with scope `GATHERER_WITNESS_SCOPE` (`"id-pcap/gatherer-witness/v1"`). | `GATHERER_WITNESS_SCOPE` at `src/receipts.rs:75`; `issue_gatherer_witness` calls `issuer.verify_present(&cid_bytes, challenge, GATHERER_WITNESS_SCOPE, ctx)` at `src/receipts.rs:221`; `verify_gatherer_witness` checks `body.scope != GATHERER_WITNESS_SCOPE` at `236`. | **holds** | None |
| `PC-07` | `pkgs/id/crates/id-pcap/src/receipts.rs:16-29` | Compute Verifier attestation carries dual PAE signatures: `COMPUTE_VERIFIER_PAYLOAD_TYPE` (`"id-pcap/compute-verifier/v1"`) over CID bytes and `STATEMENT_PAYLOAD_TYPE` (`"id-pcap/compute-verifier-statement/v1"`) over canonical statement bytes. | Constants at `src/receipts.rs:78,82`; `issue_compute_verifier_attestation` signs both at `src/receipts.rs:397-399`; `verify_compute_verifier_attestation` checks CID signature first at `474` and statement signature at `482`. | **holds** | None |
| `PC-08` | `pkgs/id/crates/id-pcap/src/receipts.rs:31-36` | Receipt segments concatenate self-delimiting B19 frames and DSSE envelopes prefixed by `DSSE_ENVELOPE_MAGIC` (`b"id-pcap/dsse-envelope/v1\n"`). | `DSSE_ENVELOPE_MAGIC` at `src/receipts.rs:85`; `split_receipt_segment` (`578-584`) and `encode_receipt_segment` (`611-618`) frame DSSE envelopes with this exact magic. | **holds** | None |
| `PC-09` | `pkgs/id/crates/id-pcap/src/receipts.rs:46-50` | Admission (`check_phase_receipts` / `check_archive_receipts`) separates valid gatherer witnesses, valid content-true verifier attestations, and `FraudEvidence` for content-divergent valid signatures. | `PhaseReceiptCheck` (`src/receipts.rs:648-691`), `check_phase_receipts` (`704`), and `check_archive_receipts` (`751`) implement this exact partition. | **holds** | None |
| `PC-10` | `pkgs/id/book/library/facade.md:100` | Nothing from `id-pcap` is re-exported at `id::` paths on the root facade crate. | `pkgs/id/Cargo.toml` does not depend on `id-pcap`; library consumers import `id-pcap` directly. | **holds** | None |

## Re-runnable Verification Method

- `grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-pcap/src/lib.rs`
- `cargo test -p id-pcap --all-features`
- `cargo test -p id-pcap --no-default-features`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`

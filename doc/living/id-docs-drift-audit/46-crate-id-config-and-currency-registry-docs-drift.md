# ID Docs-vs-Code Drift Audit: Slice 46 (`id-config` and `id-currency-registry` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b15` (Series 1)
- **Base SHA:** `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`
- **Audited crates:**
  - `pkgs/id/crates/id-config/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
  - `pkgs/id/crates/id-currency-registry/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
- **Summary:** 9 claims checked -- 9 holds, 0 drifted, 0 unverifiable.

## Claim Table

| #   | Source doc                                        | Claimed behavior / surface                                                                                                                                                                             | Code / artifact evidence at base SHA                                                        | Verdict |
| --- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- | ------- |
| 1   | `id-config/Cargo.toml`                            | Pure workspace leaf crate depending on nothing else in the workspace (`serde`, `sha2`, `serde_json`, `thiserror`)                                                                                      | Exact match in `pkgs/id/crates/id-config/Cargo.toml` `[dependencies]`                       | HOLDS   |
| 2   | `id-config/Cargo.toml` & `src/lib.rs`             | JSON Schema form lives at `pkgs/id/config/id-config-v1.schema.json`, kept in lockstep by `pkgs/id/tests/config_invariants.rs`                                                                          | Both files exist at the exact documented paths in `HEAD`                                    | HOLDS   |
| 3   | `id-config/src/lib.rs`                            | Exports 11 config-plane and lifecycle modules (`explain`, `links`, `namespaces`, `negotiation`, `peers`, `planes`, `remotes`, `resolve`, `rollout`, `storage`, `tiers`)                                | Exact match: all 11 `pub mod` declarations and source files exist with matching public APIs | HOLDS   |
| 4   | `id-config/src/negotiation.rs` & `rollout.rs`     | Capability negotiation (`TRANSCRIPT_DOMAIN`, `NegotiationPolicy`, `NegotiationTranscript`, `NegotiationError`) and staged activation/rollback (`resolved_digest`, `RevisionRecord`, `RollbackOutcome`) | All documented symbols exist in `src/negotiation.rs` and `src/rollout.rs`                   | HOLDS   |
| 5   | `id-currency-registry/Cargo.toml`                 | Optional `postgres = ["dep:postgres"]` feature (default empty) with `blake3` and `sha2`                                                                                                                | Exact match in `pkgs/id/crates/id-currency-registry/Cargo.toml`                             | HOLDS   |
| 6   | `id-currency-registry/src/lib.rs`                 | Carries Postgres registry migrations `MIGRATION_0001_UP` / `MIGRATION_0001_DOWN`                                                                                                                       | Verified present in `pkgs/id/crates/id-currency-registry/src/lib.rs`                        | HOLDS   |
| 7   | `id-currency-registry/src/lib.rs`                 | Exports 6 modules (`allocator`, `factory`, `grants`, `postgres`, `registry`, `store`)                                                                                                                  | Exact match: all 6 `pub mod` declarations exist in `src/lib.rs`                             | HOLDS   |
| 8   | `id-currency-registry/src/factory.rs`             | Deterministic account factory F2 (`ACCOUNT_DOMAIN_SEP`, `PLATFORM_OWNER_ID`, `AccountFlags`, `AccountSpec`, `derive_account_id`, `CreateOutcome`)                                                      | All documented symbols exist in `src/factory.rs`                                            | HOLDS   |
| 9   | `id-currency-registry/src/grants.rs` & `store.rs` | Refundable-grants service (`GRANT_TRANSFER_CODE`, `CLAWBACK_TRANSFER_CODE`, `GrantState`, `Grant`) and `Store` / `InMemoryStore` / `PostgresStore`                                                     | All documented symbols exist in `src/grants.rs`, `src/store.rs`, and `src/postgres.rs`      | HOLDS   |

## Drifts to Follow Up

None. All 9 checked claims across `id-config` and `id-currency-registry` hold against `HEAD` at `965a0f38d27eecbb12f4b4dfb53c9037d9d936e4`.

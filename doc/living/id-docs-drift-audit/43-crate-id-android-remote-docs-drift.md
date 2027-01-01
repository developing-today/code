# ID Docs-vs-Code Drift Audit: Slice 43 (`id-android-remote` crate module docs)

- **Story:** `developing-today/code#20792` (Refs `#18437`, Epic `#20785`)
- **Batch:** `20792-b14` (Series 1; re-audited in `b262`)
- **Base SHA:** `9a5b43f97336ddd118bd163e8189efdade200104` (initial snapshot `5ad5452046ca8044118de13b6a097f211e52209a`)
- **Audited crate:** `pkgs/id/crates/id-android-remote/` (`Cargo.toml`, `src/lib.rs`, `src/*.rs`)
- **Summary:** 8 claims checked -- 7 holds, 1 drifted, 0 unverifiable.

> **Status update (`9a5b43f973`, 2027-01-01T22:31:00Z):** Re-audited statically against `9a5b43f97336ddd118bd163e8189efdade200104` (`compiled_by_producer: false`). Claim `#1` drift persists: `pkgs/id/crates/id-android-remote/src/lib.rs` (`1,579` lines) exports `13` `pub mod` submodules (`:20-56`, plus private `mod android_jni` at `:1153` and `mod tests` at `:1156`) while its crate-level `//!` header (`lines 6-17`) still lists only `6` (`android_input`, `resume`, `text_input`, `styled`, `form`, `chat`), omitting `records`, `documents`, `provider`, `blobs`, `directory`, `share`, and `file_read`. `pkgs/id/crates/id-android-remote/Cargo.toml` (`67` lines) confirms `crate-type = ["cdylib", "rlib"]` (`:10`) and `host-jni-check = ["dep:jni", "dep:zeroize"]` (`:39`). Live tallies remain **7 holds | 1 drifted | 0 unverifiable**.

## Claim Table

| #   | Source doc                                | Claimed behavior / surface                                                                                                                                                                                               | Code / artifact evidence at base SHA                                                                                                                                                 | Verdict |
| --- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------- |
| 1   | `src/lib.rs` `//!` header                 | `Exported submodules:` lists 6 submodules (`android_input`, `resume`, `text_input`, `styled`, `form`, `chat`)                                                                                                            | `src/lib.rs` actually exports **13** `pub mod` submodules, omitting 7 (`records`, `documents`, `provider`, `blobs`, `directory`, `share`, `file_read`) from the crate-level doc list | DRIFT   |
| 2   | `Cargo.toml`                              | `crate-type = ["cdylib", "rlib"]` with optional `host-jni-check = ["dep:jni", "dep:zeroize"]` for compiling `android_jni.rs` on Linux CI                                                                                 | Verified in `pkgs/id/crates/id-android-remote/Cargo.toml` and `src/android_jni.rs`                                                                                                   | HOLDS   |
| 3   | `src/lib.rs` `//!` header                 | Client-only `/id-world/1` bridge; never starts a world host or listener (host demo lives only in `examples/live_host.rs`)                                                                                                | Verified across `src/lib.rs` and `examples/live_host.rs`                                                                                                                             | HOLDS   |
| 4   | `src/blobs.rs` `//!`                      | Joined session may store up to 4096 bytes via `blob_put` (`MAX_BLOB_BYTES`, `blob_hash`, `blob_put_frame`, `BlobReceipt`, `blob_receipt`)                                                                                | All documented symbols exist in `src/blobs.rs` and are exercised by `tests/blobs_2026z.rs` and `tests/live_blobs.rs`                                                                 | HOLDS   |
| 5   | `src/provider.rs` `//!`                   | Offers `client.notify` capability provider with coded refusals (`REFUSAL_NOT_GRANTED`, `REFUSAL_REVOKED`, `REFUSAL_UNAVAILABLE`, `REFUSAL_RATE_LIMITED`, `REFUSAL_EXPIRED`, `REFUSAL_MALFORMED`, `REFUSAL_INVALID_HEAD`) | All constants and `CLIENT_NOTIFY` exist in `src/provider.rs`                                                                                                                         | HOLDS   |
| 6   | `src/file_read.rs` `//!`                  | Answers `client.file.read` with bounded reads and stable refusal codes (`CLIENT_FILE_READ`, `MAX_FILE_READ_BYTES`, `MAX_PATH_NAMES`, `REFUSAL_*`)                                                                        | All documented symbols exist in `src/file_read.rs` and are exercised by `tests/file_read_2131z.rs` and `tests/live_file_read.rs`                                                     | HOLDS   |
| 7   | `src/resume.rs` `//!`                     | Bounded relay reconnect (`RESUME_BACKOFF`, `SessionDropped`, `is_session_drop`, `ResumeExhausted`)                                                                                                                       | All documented symbols exist in `src/resume.rs`                                                                                                                                      | HOLDS   |
| 8   | `src/share.rs` & `src/directory.rs` `//!` | Capability attenuation sharing (`ShareKind`, `share_frame`, `SharedCapability`) and public host directory (`MAX_LISTED_WORLDS`, `HostDirectory`, `host_directory`)                                                       | All documented symbols exist in `src/share.rs` and `src/directory.rs`                                                                                                                | HOLDS   |

## Drifts to Follow Up

1. **`pkgs/id/crates/id-android-remote/src/lib.rs` stale `Exported submodules:` doc list (6 listed vs 13 exported):** Add `records`, `documents`, `provider`, `blobs`, `directory`, `share`, and `file_read` to the crate-level `//! Exported submodules:` bullet list so rustdoc matches the 13 `pub mod` declarations in `src/lib.rs`.

## Re-runnable Verification Method

```bash
grep -cE '^pub mod [a-zA-Z0-9_]+;' pkgs/id/crates/id-android-remote/src/lib.rs
sed -n '1,35p' pkgs/id/crates/id-android-remote/src/lib.rs
cargo test -p id-android-remote
python3 scripts/docs-check/check_books.py --book id --strict-no-baseline
```

## Related Living Specifications

- [`id-android-remote/src/lib.rs`](../../../pkgs/id/crates/id-android-remote/src/lib.rs) and [`id-android-remote/Cargo.toml`](../../../pkgs/id/crates/id-android-remote/Cargo.toml)
- [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md)
- [`fleet-schedule-registry.md`](../../fleet-schedule-registry.md)
- [`patch-series-exchange.md`](../patch-series-exchange.md)

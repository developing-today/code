# Behavioural Drift Audit: `id-core`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `9516b6a85e28984cdfbb9231431f9ccb57b84031`
- **Crate scope**: `pkgs/id/crates/id-core/Cargo.toml` and `src/{lib,json_unique,durable_write,id_uri,recovery_codes}.rs` (strictly excluding Lane `1937-M`'s 3 reserved files: `admission_gate.rs`, `signed_envelope.rs`, `canonical_cbor.rs`)
- **Summary**: **7 holds**, **1 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-caps` depends on `id-core` "(for `json_unique`), never the reverse". | `pkgs/id/crates/id-core/src/lib.rs:20-21` | `pkgs/id/crates/id-caps/src/{abuse_terms,mcp_gateway,query_cap}.rs` | `drifted` | **Doc says** `id-caps` depends on `id-core` for `json_unique`; **code** shows `id-caps` imports 30+ `id_core::` items across `abuse`, `graph`, `id_shape`, and `signed_envelope` (the one-way direction holds, but the parenthetical `for json_unique` scope is outdated). |
| 2 | `parse_json_without_duplicate_keys` refuses duplicate object keys at every depth via a custom `serde` visitor instead of last-wins `serde_json::Value` collapse. | `pkgs/id/crates/id-core/src/json_unique.rs:11-27, 57-60` | `pkgs/id/crates/id-core/src/json_unique.rs:61-65` | `holds` | `parse_json_without_duplicate_keys` implements a custom `serde::de::{Visitor, MapAccess, SeqAccess}` that rejects repeated keys at every nesting depth. |
| 3 | `write_durable` writes bytes to `tmp`, syncs it, renames `tmp` over `path` (reporting `WriteStage::BeforeRename` on pre-rename errors), then syncs the parent directory. | `pkgs/id/crates/id-core/src/durable_write.rs:1-3, 10-16, 45` | `pkgs/id/crates/id-core/src/durable_write.rs:46-65` | `holds` | `write_durable_with_parent_sync` creates/writes/syncs `tmp` and calls `std::fs::rename(tmp, path)` with `before_rename` (`59-64`), then invokes `sync_parent` (`65`). |
| 4 | `id://` URI parser caps length at `MAX_ID_URI_LEN` (8 KiB), fixes `SCHEME = "id://"`, and classifies parse errors by `Component`. | `pkgs/id/crates/id-core/src/id_uri.rs:22-25, 49-50` | `pkgs/id/crates/id-core/src/id_uri.rs:51-65` | `holds` | `MAX_ID_URI_LEN = 8 * 1024` (`51`), `SCHEME = "id://"` (`53`), and `Component` variants (`Host`, `Namespace`, `Path`, `Query`) match (`57-65`). |
| 5 | Recovery codes use 10 slots, 20 Crockford base32 symbols (omitting `I`, `L`, `O`, `U`), 13-byte (100-bit) seeds, and `HKDF-SHA256` with info prefix `b"id-recovery-key-v1"`. | `pkgs/id/crates/id-core/src/recovery_codes.rs:15-23, 42-59` | `pkgs/id/crates/id-core/src/recovery_codes.rs:43-60` | `holds` | `RECOVERY_SLOT_COUNT = 10`, `RECOVERY_CODE_LEN = 20`, `RECOVERY_SEED_LEN = 13`, `RECOVERY_KEY_INFO = b"id-recovery-key-v1"`, `ALPHABET` (32 chars without `I/L/O/U`), and `CODE_BITS = 100` match (`43-60`). |
| 6 | Default features enable `world-state` and `sandbox-exec`, with `world-state` pulling `rmp-serde`/`flate2`/`serde_bytes` and `web` enabling `qr`. | `pkgs/id/crates/id-core/Cargo.toml:9-17` | `pkgs/id/crates/id-core/Cargo.toml:10-17` | `holds` | Feature table matches exactly (`10-17`). |
| 7 | Cryptographic primitives (`ed25519-dalek`, `curve25519-dalek`, `opaque-ke 4.0.1`, `ring`, `hkdf`, `sha2`, `zeroize`) are supplied by dependencies rather than handwritten primitives. | `pkgs/id/crates/id-core/src/recovery_codes.rs:27-28`, `Cargo.toml:33-62` | `pkgs/id/crates/id-core/Cargo.toml:34-62` | `holds` | All documented cryptographic crates are declared directly in `Cargo.toml` (`34-62`). |
| 8 | Foundation leaf modules live at `id-core` crate root without naming higher-layer crates. | `pkgs/id/crates/id-core/src/lib.rs:3-7` | `pkgs/id/crates/id-core/Cargo.toml:24-75`, `src/lib.rs:23-75` | `holds` | Zero workspace crate dependencies appear in `id-core/Cargo.toml` (`24-75`). |
| 9 | `test-provider` exit proof and exhaustive `JSON_PARSE_INVENTORY.md` coverage hold across all production `serde_json` parse sites. | `pkgs/id/crates/id-core/Cargo.toml:19-22`, `json_unique.rs:34-39` | Full workspace & runtime tests (outside static doc audit) | `unverifiable` | Requires runtime `cargo test` and full-workspace inventory verification in CI/integrator environment. |

## Actionable Drift Summary

1. **`id-core/src/lib.rs:20-21`**: Update the parenthetical "(for `json_unique`)" to reflect that `id-caps` now imports multiple `id-core` modules (`json_unique`, `abuse`, `graph`, `id_shape`, `signed_envelope`) while keeping the one-way dependency invariant intact.

# Behavioural Drift Audit: `id-store` and `id-sync`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `4c1979d68f908db00e1e55ae05c36d4fea9fe5a8`
- **Crate scope**:
  - `pkgs/id/crates/id-store/Cargo.toml` and `src/{lib,dedup_scope,grant_authority}.rs`
  - `pkgs/id/crates/id-sync/src/{lib,checked_json,relay_gate}.rs`
- **Summary**: **7 holds**, **2 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `id-store` "depends on `id-core` only" (and `id-events` "follows in step 2b"). | `pkgs/id/crates/id-store/src/lib.rs:18`, `Cargo.toml:14-16` | `pkgs/id/crates/id-store/Cargo.toml:36-37`, `src/grant_authority.rs:35` | `drifted` | **Doc says** `id-store` depends on `id-core` only; **code** also depends on `id-grants` (`Cargo.toml:37`, used directly in `grant_authority.rs:35`), and step 2b (`id-events`) has already landed. |
| 2 | `id-sync` friend-envelope and artifact transfer seam connects to "the worlds and directory that still live in the facade", "both implemented facade-side". | `pkgs/id/crates/id-sync/src/lib.rs:14-16` | `pkgs/id/crates/id-worlds/`, `pkgs/id/crates/id-directory/` | `drifted` | **Doc says** worlds and directory still live in the facade; **code** has already split both `id-worlds` and `id-directory` into standalone workspace crates. |
| 3 | `dedup_key` uses domain-separated `blake3::derive_key` for `Local`/`Public` and `blake3::Hasher::new_keyed` under the host-held secret for `Tenant`, refusing empty jurisdiction or missing secret without downgrade. | `pkgs/id/crates/id-store/src/dedup_scope.rs:11-22, 151-157` | `pkgs/id/crates/id-store/src/dedup_scope.rs:36-38, 158-186` | `holds` | `Local` and `Public` use distinct contexts (`36-37, 164-165`); `Tenant` rejects empty jurisdiction (`170-172`) and missing secret (`173-175`) before keyed BLAKE3 hashing (`176-183`). |
| 4 | `ScopeSecret` wraps 32 secret bytes and never prints them via `Debug`. | `pkgs/id/crates/id-store/src/dedup_scope.rs:65-68` | `pkgs/id/crates/id-store/src/dedup_scope.rs:69-80` | `holds` | `ScopeSecret([u8; 32])` omits `#[derive(Debug)]` and implements custom `fmt::Debug` (`79-80`). |
| 5 | `may_read_with_grants` denies unknown notes before inspecting grants, preserves access granted by `may_read`, and accepts only grants rooted in the note owner (`GrantSet::authorize_rooted_in`). | `pkgs/id/crates/id-store/src/grant_authority.rs:5-18, 71-73` | `pkgs/id/crates/id-store/src/grant_authority.rs:75-103` | `holds` | Returns `false` immediately if `notes.access(note)` is `None` (`84-86`), short-circuits `true` on `may_read` (`87-89`), and checks `authorize_rooted_in(&request, &identity_key(owner))` (`99-102`). |
| 6 | `id-store` re-exports `port`, `content_id`, `canonical_cbor`, `id_shape`, `signed_envelope`, and `stream_record` from `id_core`. | `pkgs/id/crates/id-store/src/lib.rs:22-32` | `pkgs/id/crates/id-store/src/lib.rs:24-36` | `holds` | All six `pub use id_core::...` re-exports exist at crate root (`24-36`). |
| 7 | `id-sync::checked_json::from_slice_unique` refuses duplicated object keys at any depth by delegating to `id_core::json_unique::from_slice_without_duplicate_keys`. | `pkgs/id/crates/id-sync/src/checked_json.rs:4-19` | `pkgs/id/crates/id-sync/src/checked_json.rs:20-22` | `holds` | `from_slice_unique` directly wraps `from_slice_without_duplicate_keys(bytes)` (`21`). |
| 8 | `RelayGate::decide` is a total function returning `GateDecision::Forward` or `GateDecision::Refuse`, verifying the envelope before chain, authorization, dedupe, and hop-cap checks. | `pkgs/id/crates/id-sync/src/relay_gate.rs:4-13, 218-221` | `pkgs/id/crates/id-sync/src/relay_gate.rs:162-170, 222-225` | `holds` | `GateDecision` has only `Forward`/`Refuse` (`163-170`), and `decide()` runs `msg.verify_envelope()` first (`223-225`). |
| 9 | `world_dht` is feature-gated behind `dht`. | `pkgs/id/crates/id-sync/src/lib.rs:61` | `pkgs/id/crates/id-sync/src/lib.rs:61-62` | `holds` | `#[cfg(feature = "dht")] pub mod world_dht;` (`61-62`). |
| 10 | Shipped build contains no SQLite library (`tests/store_traits.rs`) and pinned `iroh-gossip 0.101.0` lacks per-message forward hooks. | `pkgs/id/crates/id-store/Cargo.toml:47-51`, `id-sync/src/relay_gate.rs:17-31` | External dependency tree / runtime test suite | `unverifiable` | Requires dependency-tree inspection / `cargo test` execution outside this static crate audit. |

## Actionable Drift Summary

1. **`id-store/src/lib.rs:18` & `id-store/Cargo.toml:14-16`**: Update the dependency note to list `id-grants` alongside `id-core` (and change the future-tense note about `id-events` to past/present tense).
2. **`id-sync/src/lib.rs:14-16`**: Update the crate doc to reflect that `id-worlds` and `id-directory` have already moved out of the facade into their own crates.

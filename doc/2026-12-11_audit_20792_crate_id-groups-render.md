# Behavioural Drift Audit: `id-groups` and `id-render`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `997aca18c49d0f431ba9bc88b1196b500a976a02`
- **Crate scope**:
  - `pkgs/id/crates/id-groups/src/{lib,blob_gate}.rs`
  - `pkgs/id/crates/id-render/src/{lib,validate,compose,lower,lower_gui,gui_table}.rs`
- **Summary**: **5 holds**, **2 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | Module rustdoc intra-doc links `[FoldedWorlds]`, `[build_reference_index]`, `[fold_group_events]`, and `[RefreshingWorlds]` resolve inside `id-groups`. | `pkgs/id/crates/id-groups/src/blob_gate.rs:26-31` | `pkgs/id/crates/id-groups/src/blob_gate.rs:57-58` (symbols live in `id-worlds`) | `drifted` | **Doc uses** four intra-doc links (`[FoldedWorlds]`, `[build_reference_index]`, `[fold_group_events]`, `[RefreshingWorlds]`) that do not exist in `id-groups`; those symbols live in `id-worlds` (as `blob_gate.rs:57-58` itself acknowledges for `FoldedWorlds`). |
| 2 | Custom-GUI lowering (`#5853`) "consumes its own table through this same shape **when it lands**". | `pkgs/id/crates/id-render/src/lower.rs:8-11` | `pkgs/id/crates/id-render/src/lib.rs:57-66`, `lower_gui.rs`, `gui_table.rs` | `drifted` | **Doc says** custom-GUI lowering has not landed yet ("when it lands"); **code** already implements `lower_gui.rs` and `gui_table.rs` and documents them as implemented in `id-render/src/lib.rs:57-66`. |
| 3 | `BlobPolicy::default()` starts with `observe: false`, and `observe_allowed` requires `self.observe && !self.narrowed.contains(world)`. | `pkgs/id/crates/id-groups/src/blob_gate.rs:7-24` | `pkgs/id/crates/id-groups/src/blob_gate.rs:66-70, 88-90` | `holds` | `BlobPolicy::default()` sets `observe: false` (`66-70`), and `observe_allowed()` checks `self.observe && !self.narrowed.contains(world)` (`88-90`). |
| 4 | `decide_with_blocks` denies `BlockLookup::Blocked`, fails open with a warning on `Indeterminate`, then checks `worlds_referencing` + `is_current_member`; `decide_with_local` admits `local_readers`; `admit` fails closed with `AbortReason::Permission` on `None` peer. | `pkgs/id/crates/id-groups/src/blob_gate.rs:7-24` | `pkgs/id/crates/id-groups/src/blob_gate.rs:133-156, 166-175, 179-187` | `holds` | All three paths match the documented decision order and fail-closed `None`-peer handling (`133-187`). |
| 5 | `id-render` `validate()` accepts `version="1"`, rejects any other explicit version string with a located `BuildError`, and collects all errors before returning `Err(errors)`. | `pkgs/id/crates/id-render/src/validate.rs:27-39` | `pkgs/id/crates/id-render/src/validate.rs:41-45` | `holds` | Version check accepts `"1"` only and accumulates all validation errors before returning `Err(errors)` (`41-45`). |
| 6 | `compose` handles `conditional_includes` and records excluded blocks in `CompositionReport::conditional_exclusions`. | `pkgs/id/crates/id-render/src/compose.rs:7-15` | `pkgs/id/crates/id-render/src/compose.rs:287, 310, 854-859` | `holds` | `conditional_includes` (`310`) populates `CompositionReport::conditional_exclusions` (`287, 854-859`). |
| 7 | `lower_web` records missing element mappings in `LowerReport::element_defaults` and emits them in `emit_json`. | `pkgs/id/crates/id-render/src/lower.rs:27-33` | `pkgs/id/crates/id-render/src/lower.rs:153, 329, 572-574` | `holds` | Missing mappings are appended to `LowerReport::element_defaults` (`153, 329`) and serialized in `emit_json` (`572-574`). |
| 8 | `id serve` wiring and facade re-exports connect `id-groups` blob gate to `id-worlds` state. | `pkgs/id/crates/id-groups/src/lib.rs:27-28`, `blob_gate.rs:30-31` | Server/facade crates (outside `id-groups`) | `unverifiable` | Cross-crate `id serve` integration lives outside `id-groups` and must be verified in the server/facade crate audit. |

## Actionable Drift Summary

1. **`id-groups/src/blob_gate.rs:26-31`**: Replace the four broken rustdoc intra-doc links (`[FoldedWorlds]`, `[build_reference_index]`, `[fold_group_events]`, `[RefreshingWorlds]`) with backticked names (or explicit `id_worlds::...` references) so `cargo doc` does not emit unresolved intra-doc link warnings.
2. **`id-render/src/lower.rs:8-11`**: Update the future-tense comment ("when it lands") to reference the landed `lower_gui` / `gui_table` implementation (consistent with `id-render/src/lib.rs:57-66`).

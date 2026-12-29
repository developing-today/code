# Research Supplement: `rustc -Z unpretty` and HIR Inspection (I493-I495)

- **Batch**: `21513-b373` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Rust Compiler Development Guide, _HIR Debugging_, https://rustc-dev-guide.rust-lang.org/hir/debugging.html
  - Rust Compiler Development Guide, _The HIR (High-level IR)_, https://rustc-dev-guide.rust-lang.org/hir.html

## 1. Inspecting Desugaring and Expansion with `-Z unpretty`

`-Z unpretty=<mode>` is a nightly `rustc` flag that pretty-prints compiler intermediate representations back to stdout (invoked via `cargo rustc -- -Z unpretty=<mode>` for Cargo crates):

| Mode                              | Output Representation                                            | Primary Debugging Use                                                                                                                |
| --------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `-Z unpretty=hir`                 | Human-readable Rust-like rendering of the High-level IR (HIR).   | Inspect AST-lowering desugarings at a glance (e.g., `for` loops lowered into `loop` + `IntoIterator::into_iter` / `Iterator::next`). |
| `-Z unpretty=hir-tree`            | Full debug tree dump of internal HIR data structures.            | Inspect exact `hir::Expr`, `hir::Item`, owner/body boundaries, and internal node metadata.                                           |
| `-Z unpretty=expanded,identified` | Macro-expanded AST annotated with compiler `NodeId`s / `DefId`s. | Correlate internal compiler IDs directly back to expanded source spans.                                                              |

## 2. HIR Identifier Architecture and Incremental Compilation

To keep incremental compilation fingerprints stable and record fine-grained query dependencies, HIR avoids storing direct child pointers inside structs like `Mod`. Instead, modules hold `ItemId`s that must be looked up through `TyCtxt` (`tcx`), allowing the query system to track every read dependency.

| Identifier   | Scope & Structure                                                                        | Typical `TyCtxt` Role                                                                                                    |
| ------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `DefId`      | Cross-crate (`CrateNum` + `DefIndex`) for top-level definitions/items.                   | Stable across compilations; not allocated for every expression.                                                          |
| `LocalDefId` | Wrapper guaranteeing a `DefId` belongs to the current crate (omits `CrateNum`).          | Type-safe lookup key for local definitions (`tcx.local_def_id_to_hir_id(def_id)`).                                       |
| `HirId`      | Current-crate fine-grained node ID (`owner` + `local_id` within owner).                  | Identifies expressions, statements, patterns (`tcx.hir_node(id)`, `tcx.hir_expect_expr(id)`, `tcx.parent_hir_node(id)`). |
| `BodyId`     | Wrapper around `HirId` identifying a HIR `Body` (owned by an `fn`, `const`, or closure). | Bridges owners and bodies via `tcx.hir_maybe_body_owned_by` and `tcx.hir_body_owner_def_id`.                             |

## 3. Engineering Takeaways

1. **Use `-Z unpretty=hir` to diagnose mysterious borrow-checker or lifetime errors in `for`, `async`, or `?` code**: seeing the lowered `loop`/`match` structure immediately exposes temporary drop scopes.
2. **Use `-Z unpretty=expanded,identified` before diving into `rustc` ICE logs** so `DefId`/`NodeId` numbers map cleanly to macro-expanded items.
3. **Model IR references via scoped IDs (`owner + local_id`) in incremental compilers/analyzers**: isolating local IDs inside each definition owner prevents an edit in one function body from invalidating IDs across the rest of the crate.

- Rust Compiler Development Guide, _HIR Debugging_, https://rustc-dev-guide.rust-lang.org/hir/debugging.html
- Rust Compiler Development Guide, _The HIR (High-level IR)_, https://rustc-dev-guide.rust-lang.org/hir.html
  | Mode | Output Representation | Primary Debugging Use |
  | --- | --- | --- |
  | `-Z unpretty=hir` | Human-readable Rust-like rendering of the High-level IR (HIR). | Inspect AST-lowering desugarings at a glance (e.g., `for` loops lowered into `loop` + `IntoIterator::into_iter` / `Iterator::next`). |
  | `-Z unpretty=hir-tree` | Full debug tree dump of internal HIR data structures. | Inspect exact `hir::Expr`, `hir::Item`, owner/body boundaries, and internal node metadata. |
  | `-Z unpretty=expanded,identified` | Macro-expanded AST annotated with compiler `NodeId`s / `DefId`s. | Correlate internal compiler IDs directly back to expanded source spans. |
  | Identifier | Scope & Structure | Typical `TyCtxt` Role |
  | --- | --- | --- |
  | `DefId` | Cross-crate (`CrateNum` + `DefIndex`) for top-level definitions/items. | Stable across compilations; not allocated for every expression. |
  | `LocalDefId` | Wrapper guaranteeing a `DefId` belongs to the current crate (omits `CrateNum`). | Type-safe lookup key for local definitions (`tcx.local_def_id_to_hir_id(def_id)`). |
  | `HirId` | Current-crate fine-grained node ID (`owner` + `local_id` within owner). | Identifies expressions, statements, patterns (`tcx.hir_node(id)`, `tcx.hir_expect_expr(id)`, `tcx.parent_hir_node(id)`). |
  | `BodyId` | Wrapper around `HirId` identifying a HIR `Body` (owned by an `fn`, `const`, or closure). | Bridges owners and bodies via `tcx.hir_maybe_body_owned_by` and `tcx.hir_body_owner_def_id`. |

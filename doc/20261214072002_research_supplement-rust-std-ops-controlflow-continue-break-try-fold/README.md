# Research Supplement: Rust `std::ops::ControlFlow<B, C = ()>` -- Early Exit, `?` Short-Circuiting & Visitors

- **Batch**: `21513-b147` (`code-producer-seat`)
- **Track / Cells**: Track D (`D193`-`D195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Rust's `std::ops::ControlFlow<B, C = ()>` vocabulary enum -- its `Continue(C)` / `Break(B)` variants, `?` short-circuiting behavior in `Iterator::try_for_each` / `try_fold` and recursive traversals, and standard conversion helpers -- from the official [Rust `std::ops::ControlFlow` documentation](https://doc.rust-lang.org/std/ops/enum.ControlFlow.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Definition & `?` Short-Circuiting Semantics

- **Type Signature** (stabilized in Rust 1.55.0):
  `pub enum ControlFlow<B, C = ()> { Continue(C), Break(B) }`
  Note that the **break type `B` comes first** and the **continue type `C` comes second** with a default of `()`, matching loop-like visitors that carry a payload only when breaking early.
- **Short-Circuiting with `?`**: Like `Option` and `Result`, `ControlFlow` supports the `?` operator: `Break(b)` returns immediately from the enclosing function, while `Continue(c)` unwraps `c` and proceeds normally.
- **Semantic Clarity over `bool` or `Result`**: Using `ControlFlow` eliminates ambiguous `bool` return conventions ("does `false` mean stop or keep going?") and avoids abusing `Result::Err` to represent normal non-error termination (such as finding a target node or algorithm convergence).

### 2.2 Standard Helpers & Traversal Patterns

- **Inspection & Extraction**:
  - `is_break(&self)` / `is_continue(&self)` (Rust 1.59.0; `const` in 1.95.0).
  - `break_value(self) -> Option<B>` / `continue_value(self) -> Option<C>` (Rust 1.83.0).
  - `map_break` / `map_continue` for transforming either branch.
  - `break_ok(self) -> Result<B, C>` / `continue_ok(self) -> Result<C, B>` (Rust 1.96.0).
- **Non-Unit `Continue(C)`**: Useful in `Iterator::try_fold` where `C` carries the evolving loop accumulator while `B` carries the early-exit result (e.g., finding an index and breaking with `ControlFlow::Break(i)` vs. continuing with `ControlFlow::Continue(i + 1)`).

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                          | Guardrail                                                                                                             |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Confusing generic parameter order (`B` vs. `C`)                | Assuming `ControlFlow` puts the normal/continue type first like `Result<T, E>`                      | Remember `ControlFlow<B, C = ()>` puts `Break` first so single-parameter `ControlFlow<B>` defaults `Continue` to `()` |
| Misleading error telemetry when using `Result` for search hits | Returning `Err(found_item)` from `try_for_each` / `try_fold` solely to trigger `?` short-circuiting | Return `ControlFlow::Break(found_item)` instead of `Err(...)` whenever early exit is a normal control-flow outcome    |
| Ambiguous visitor callbacks (`FnMut(&Node) -> bool`)           | Callers guessing whether `true` means "continue" or "stop"                                          | Expose `FnMut(&Node) -> ControlFlow<B>` in public traversal/visitor APIs                                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [ControlFlow in `std::ops` -- Rust Standard Library Documentation](https://doc.rust-lang.org/std/ops/enum.ControlFlow.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Confusing generic parameter order (`B` vs. `C`) | Assuming `ControlFlow` puts the normal/continue type first like `Result<T, E>` | Remember `ControlFlow<B, C = ()>` puts `Break` first so single-parameter `ControlFlow<B>` defaults `Continue` to `()` |
  | Misleading error telemetry when using `Result` for search hits | Returning `Err(found_item)` from `try_for_each` / `try_fold` solely to trigger `?` short-circuiting | Return `ControlFlow::Break(found_item)` instead of `Err(...)` whenever early exit is a normal control-flow outcome |
  | Ambiguous visitor callbacks (`FnMut(&Node) -> bool`) | Callers guessing whether `true` means "continue" or "stop" | Expose `FnMut(&Node) -> ControlFlow<B>` in public traversal/visitor APIs |

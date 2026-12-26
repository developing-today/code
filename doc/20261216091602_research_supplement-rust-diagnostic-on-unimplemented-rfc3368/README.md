# Rust `#[diagnostic::on_unimplemented]` and the `#[diagnostic]` Namespace (RFC 3368)

- **Batch**: `21513-b244` (`code-producer-seat`)
- **Track / Cells**: Track D (`D322`-`D324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Non-Intrusive Hint Contract

Proposed in RFC 3368 and stabilized in Rust 1.78, the `#[diagnostic]` tool attribute namespace allows library authors to customize compiler error messages without coupling diagnostic wording to a crate's public API or requiring unstable `#[rustc_on_unimplemented]` internals.

Attributes inside `#[diagnostic]` follow a strict **non-intrusive hint contract**:

1. **Diagnostics only**: They may influence emitted compiler messages, never program semantics, type checking, or trait resolution.
2. **Compiler freedom**: The compiler is explicitly allowed to ignore any attribute or option, and malformed `#[diagnostic::...]` attributes produce warnings rather than hard compilation errors so older toolchains remain forward-compatible with newer diagnostic hints.

## 2. `#[diagnostic::on_unimplemented]` Options

Placed on a trait definition, `#[diagnostic::on_unimplemented(...)]` customizes `E0277` errors when a required trait bound is not satisfied:

```rust
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be formatted as a wire record for `{T}`",
    label = "wire record encoding is not implemented for `{Self}`",
    note = "derive `WireRecord` or implement `Encode<{T}>` manually"
)]
pub trait Encode<T> {
    fn encode(&self) -> Vec<u8>;
}
```

| Option            | Role in Compiler Output                                                                 |
| ----------------- | --------------------------------------------------------------------------------------- |
| `message = "..."` | Replaces the primary `error[E0277]: ...` diagnostic headline.                           |
| `label = "..."`   | Replaces the inline span label pointing at the offending expression or type.            |
| `note = "..."`    | Appends an explanatory `note:` line (can be repeated or paired with `message`/`label`). |

All three options are optional and support format placeholders referencing `{Self}` and the trait's generic parameters.

## 3. Scope Boundaries and Companion Attributes

- **Only `E0277` unsatisfied trait bounds**: `#[diagnostic::on_unimplemented]` triggers when a trait is not implemented (`E0277`), **not** when an associated type equality constraint fails (`E0271: type mismatch resolving ...`).
- **Companion `#[diagnostic::do_not_recommend]`**: For blanket or helper `impl` blocks that clutter suggestions when a high-level trait bound fails, Rust's `#[diagnostic]` namespace also introduces `#[diagnostic::do_not_recommend]` to guide the solver's diagnostic reporting toward the user-facing trait rather than internal implementation details.

## 4. Sources

- The Rust Reference -- Diagnostic Attributes: https://doc.rust-lang.org/reference/attributes/diagnostics.html
- Rust RFC 3368 (`diagnostic-attribute-namespace`): https://rust-lang.github.io/rfcs/3368-diagnostic-attribute-namespace.html
- Rust Issue #125231 (`E0277` vs `E0271` scope behavior): https://github.com/rust-lang/rust/issues/125231
  | Option | Role in Compiler Output |
  | --- | --- |
  | `message = "..."` | Replaces the primary `error[E0277]: ...` diagnostic headline. |
  | `label = "..."` | Replaces the inline span label pointing at the offending expression or type. |
  | `note = "..."` | Appends an explanatory `note:` line (can be repeated or paired with `message`/`label`). |

# Research Supplement: Rust Reference -- Diagnostic Attributes

- **Batch**: `21513-b539` (`code-producer-seat`)
- **Track / Cells**: Track D (`D715-D717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference -- Diagnostic attributes (<https://doc.rust-lang.org/reference/attributes/diagnostics.html>)

## 1. Scope and Purpose

Rust diagnostic attributes control compiler lint levels, deprecation warnings, unused-value checks, and custom trait-error hints during compilation without altering runtime semantics. Documenting their exact lexical forms, scoping rules, and edge cases supports consistent lint governance across workspace crates (`clippy`, `rustc`, and `rustdoc`) and prevents silent drift between `#[allow]` and `#[expect]`.

## 2. Lint Check Attributes and Precedence

The five lint check attributes -- `allow`, `expect`, `warn`, `deny`, and `forbid` -- accept `MetaListPaths` syntax listing one or more lint names or lint groups (with an optional trailing `reason = "..."` string):

| Attribute      | Effect on Lint Violation                                                                                | Overridable in Inner Scopes? |
| -------------- | ------------------------------------------------------------------------------------------------------- | ---------------------------- |
| `#[allow(C)]`  | Suppresses reporting for lint `C`.                                                                      | Yes                          |
| `#[expect(C)]` | Suppresses reporting when `C` fires; emits `unfulfilled_lint_expectations` if `C` never fires in scope. | Yes                          |
| `#[warn(C)]`   | Emits a compiler warning on violation of `C`.                                                           | Yes                          |
| `#[deny(C)]`   | Emits a compilation error on violation of `C`.                                                          | Yes (unless capped)          |
| `#[forbid(C)]` | Emits a compilation error and rejects inner `allow`, `expect`, or `warn` overrides for `C`.             | No                           |

### Key Scoping and Group Semantics

- **Lint groups**: Named groups (for example, `warnings`, `unused`, `rust_2018_idioms`, `clippy::all`) are semantically equivalent to listing every constituent lint at that attribute's level.
- **Lint reasons**: An optional `reason = "..."` argument documents why an exception exists and is surfaced by the compiler when an `#[expect]` attribute goes unfulfilled.
- **Tool lint attributes**: Scoped tool lints (such as `clippy::pedantic` or `rustdoc::broken_intra_doc_links`) are evaluated only when the corresponding tool is active; unknown lint names under an inactive tool namespace do not trigger compiler warnings during plain `rustc` builds.

## 3. Deprecation (`#[deprecated]`)

The `#[deprecated]` attribute marks items, fields, or variants as deprecated so `rustc` emits `deprecated` lint warnings at call sites and `rustdoc` renders deprecation banners:

- Bare form: `#[deprecated]` (generic deprecation notice).
- Name-value string form: `#[deprecated = "message"]`.
- Meta-list form: `#[deprecated(since = "1.2.0", note = "use replacement_fn instead")]`.

Both `since` and `note` are optional, though specifying both yields structured API migration guidance in generated documentation.

## 4. Unused-Value Enforcement (`#[must_use]`)

`#[must_use]` (optionally `#[must_use = "reason"]`) triggers the `unused_must_use` lint when a value of an annotated type, or the return value of an annotated function or trait method, is discarded in an expression statement:

- **Functions and trait methods**: Applying `#[must_use]` to a trait method propagates the check to implementations when called through the trait or concrete method expression.
- **Block expression transparency**: The lint looks recursively through block expressions (including `unsafe` and labeled blocks) to inspect the trailing expression.
- **Uninhabited exceptions**: For `Result<(), E>` where `E` is uninhabited, or `ControlFlow<B, ()>` where `B` is uninhabited, the lint does not fire because no error/break branch can occur. External `#[non_exhaustive]` types are never treated as uninhabited because upstream crates may add variants.

## 5. The `#[diagnostic]` Tool Namespace

The `#[diagnostic]` namespace provides non-binding compiler hints that improve error messages without breaking compilation if an unknown hint appears:

- `#[diagnostic::on_unimplemented(...)]`: Customizes `message`, `label`, and `note` text when a trait bound fails to hold, supporting format placeholders for generic parameters and `Self`.
- `#[diagnostic::do_not_recommend]`: Advises the trait solver not to suggest a blanket or helper `impl` in error diagnostics when a bound is unsatisfied.

## 6. Workspace Engineering Takeaways

1. Prefer `#[expect(lint, reason = "...")]` over `#[allow(lint)]` for temporary suppressions so stale exceptions fail review automatically once fixed.
2. Pair crate-root `#![forbid(unsafe_code)]` with `#![deny(missing_docs)]` where policy requires non-overridable guarantees.
3. Annotate fallible builders, guards, and domain tokens with `#[must_use = "..."]` so silently dropped results are caught at compile time.

## 7. Primary References

- The Rust Reference, _Diagnostic attributes_: <https://doc.rust-lang.org/reference/attributes/diagnostics.html>

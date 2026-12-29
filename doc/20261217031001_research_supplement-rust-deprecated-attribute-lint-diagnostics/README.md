# Research Supplement: Rust `#[deprecated]` Diagnostic Attribute

- **Batch**: `21513-b280` (`Track D`, cells `D370`-`D372`)
- **Primary Source**: The Rust Reference -- Diagnostic Attributes (`https://doc.rust-lang.org/reference/attributes/diagnostics.html`)
- **Scope**: Additive, docs-only language reference covering `#[deprecated]` attribute forms, `since` and `note` metadata semantics, inheritance across modules/impls, and `rustc` / `rustdoc` diagnostic behavior.

## 1. Attribute Forms and Syntax

The `#[deprecated]` attribute marks an item as deprecated so `rustc` emits lint warnings at call or reference sites and `rustdoc` renders deprecation banners (including `since` and `note` when present). It accepts three syntactic forms:

| Form                        | Example                                                    | Behavior                                                                              |
| :-------------------------- | :--------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| Bare path                   | `#[deprecated]`                                            | Emits a generic deprecation warning without version or replacement text.              |
| Name-value string           | `#[deprecated = "use bar instead"]`                        | Includes the given string directly in the deprecation message (shorthand for `note`). |
| Meta-list (`since`, `note`) | `#[deprecated(since = "5.2.0", note = "use bar instead")]` | Supplies optional `since` version string and `note` migration guidance.               |

## 2. Field Semantics and Tooling Interaction

- **`since` field**: Specifies the version string when the item was deprecated. `rustc` itself does not parse or validate the SemVer structure of `since`, while external linters such as Clippy can check its format and consistency against crate metadata.
- **`note` field**: Free-form explanatory string surfaced verbatim in compiler diagnostics and generated `rustdoc` HTML to guide callers toward replacement APIs.

## 3. Applicability and Inheritance Rules

- **Container inheritance**: Applying `#[deprecated]` to an item that contains child items -- such as a `mod` block or an `impl` block -- causes all child items inside that container to inherit the deprecation attribute automatically.
- **Trait implementation restriction**: `#[deprecated]` cannot be applied to individual items inside a trait `impl` block (deprecation must live on the trait definition itself or on inherent items).

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It documents upstream Rust Reference `#[deprecated]` semantics for API lifecycle management without modifying repository code or claiming compiled verification.

| Form                        | Example                                                    | Behavior                                                                              |
| :-------------------------- | :--------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| Bare path                   | `#[deprecated]`                                            | Emits a generic deprecation warning without version or replacement text.              |
| Name-value string           | `#[deprecated = "use bar instead"]`                        | Includes the given string directly in the deprecation message (shorthand for `note`). |
| Meta-list (`since`, `note`) | `#[deprecated(since = "5.2.0", note = "use bar instead")]` | Supplies optional `since` version string and `note` migration guidance.               |

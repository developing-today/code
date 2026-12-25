# Research Supplement: Cargo SemVer Compatibility Rules

- **Batch**: `21513-b274`
- **Track / Cells**: Track I (`I361`-`I363`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Classification Framework

The Cargo Book's SemVer Compatibility reference (extending RFC 1105) defines how Rust library and Cargo manifest changes map to Semantic Versioning boundaries:

- **Major Change (Breaking)**: Breaks downstream crates that rely on documented public APIs or Cargo manifest contracts; requires a major version bump (or minor bump on `0.x.y`).
- **Minor Change (Compatible)**: Preserves compilation and documented behavior for downstream crates under normal usage; allowed in minor/patch releases.
- **Possibly-Breaking Change**: Changes whose impact depends on project policy or edge-case downstream patterns (such as name resolution ambiguity or MSRV bumps), where different ecosystems classify the change as major or minor.

## 2. High-Impact Rust API Evolution Rules

| Surface                 | Breaking (Major) Example                                                                                          | Mitigation / Compatible Pattern                                                                           |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Enums                   | Adding a variant to a public enum without `#[non_exhaustive]` breaks exhaustive `match` arms.                     | Mark extensible public enums `#[non_exhaustive]` before first stable release.                             |
| Structs                 | Adding a public field to a struct with all-public fields breaks struct literal construction and pattern matching. | Use `#[non_exhaustive]` or keep at least one private field with constructors/builders.                    |
| Traits                  | Adding a required item or an associated constant that breaks dyn-compatibility (`dyn Trait`) or external `impl`s. | Provide default implementations, or use the **sealed trait** pattern to prevent external implementations. |
| Visibility & Re-exports | Removing or narrowing visibility of a `pub` item, type alias, or re-export.                                       | Deprecate with `#[deprecated]` first and defer removal to the next major release.                         |

## 3. Cargo Manifest and Feature Compatibility

- **Opt-In Features**: Gate new optional functionality behind Cargo features so existing dependency graphs do not unexpectedly pull in new dependencies or compile-time requirements.
- **Avoid Implicit Feature Leakage (`dep:` Syntax)**: In `[features]`, use `dep:<name>` syntax for optional dependencies so Cargo does not automatically expose an implicit feature named after the dependency, which would otherwise become part of the crate's public SemVer surface.
- **Additive Feature Design**: Cargo feature unification merges features across the entire dependency graph. Features must remain purely additive; mutually exclusive or subtractive features violate Cargo's resolver assumptions.
- **Public Dependency Re-Exports**: Upgrading a dependency whose types appear in a crate's public API across a SemVer-incompatible boundary is itself a breaking change for the exporting crate.

## 4. Integration Guidance for `developing-today/code`

- Audit public structs and enums in workspace library crates for `#[non_exhaustive]` before stabilizing APIs.
- Use `dep:` syntax in workspace `[features]` tables to keep internal optional dependencies out of the public feature namespace.
- Apply sealed traits wherever a trait is meant to be consumed by callers rather than implemented externally.

## 5. Primary Sources

- [The Cargo Book: SemVer Compatibility](https://doc.rust-lang.org/cargo/reference/semver.html)
- [The Cargo Book: Dependency Resolution](https://doc.rust-lang.org/cargo/reference/resolver.html)

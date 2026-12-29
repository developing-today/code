# Track D Supplement (D82-D84): Rust #[non_exhaustive] Attribute & SemVer-Safe Public API Evolution

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Standard Library & Memory Safety) -- `D82`, `D83`, `D84`
- **Created**: 2026-12-12T13:35:00Z

## 1. Scope & Motivation

In Rust, adding a new variant to a public `enum` or a new public field to a
public `struct` is a SemVer-breaking change because downstream crates can
exhaustively `match` on all enum variants or construct/destructure structs with
literal syntax. The `#[non_exhaustive]` attribute (MetaWord syntax, no
arguments) tells the compiler that a `struct`, `enum`, or `enum` variant may
gain additional fields or variants in future minor releases, enforcing forward-
compatible patterns across crate boundaries.

## 2. Compiler Rules Across Targets & Crate Boundaries (`D82`)

| Annotated Item                       | Effect Inside Defining Crate                                                         | Effect in Downstream (External) Crates                                                                                                                                               |
| ------------------------------------ | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`#[non_exhaustive] pub enum`**     | **No effect**; exhaustive `match` still works and catches missed variants internally | Matching on listed variants never satisfies exhaustiveness; downstream `match` MUST include a wildcard (`_`) arm; non-exhaustive enums are always considered inhabited               |
| **`#[non_exhaustive] pub struct`**   | **No effect**; struct literals and exhaustive destructuring work normally            | Cannot be constructed with struct literal syntax (constructor visibility is capped at `pub(crate)`); pattern matching MUST use `StructPattern` with `..`                             |
| **`#[non_exhaustive]` enum variant** | **No effect**                                                                        | Tuple variant constructor visibility is capped at `pub(crate)`; matching MUST include `..`; cannot cast an enum with a non-exhaustive variant via `as u8` outside the defining crate |

Primary references:

- The Rust Reference -- Type System Attributes (`#[non_exhaustive]`): https://doc.rust-lang.org/reference/attributes/type_system.html

## 3. Common API Design Pitfalls (`D83`)

- **Combining `#[non_exhaustive]` With a Public `Other` Variant**: Adding both
  `#[non_exhaustive]` and a catch-all `Other` variant creates two overlapping
  fallback paths and confuses downstream callers about which branch handles
  future additions.
- **Overusing `#[non_exhaustive]` on Closed Domain Enums**: Marking an enum
  `#[non_exhaustive]` when adding a new variant _should_ force callers to update
  their business logic (e.g., a payment state machine) silently routes new
  variants into `_ => ...` fallbacks, hiding bugs instead of surfacing compile
  errors.
- **Forgetting Constructors / Builders for `#[non_exhaustive]` Structs**:
  Because external crates cannot write `Config { a, b }` for a
  `#[non_exhaustive]` struct, omitting `Default`, `new()`, or a builder makes
  the struct unconstructible for consumers.

## 4. Public API Evolution Guidelines for ID (`D84`)

1. **Apply `#[non_exhaustive]` to Open-Ended Error Enums & Protocol/Wire
   Structs**: Use it on error kinds (like `std::io::ErrorKind`), event payloads,
   and configuration/response structs expected to grow across minor releases.
2. **Always Provide Constructors, `Default`, or Builders on `#[non_exhaustive]`
   Structs**: Pair `#[non_exhaustive]` with ergonomic construction APIs and
   document the intended fallback behavior for `_` match arms.
3. **Keep Closed State-Machine Enums Exhaustive**: Leave enums without
   `#[non_exhaustive]` whenever downstream callers must handle every variant
   explicitly, using a major version bump if a new state is added.
   | Annotated Item | Effect Inside Defining Crate | Effect in Downstream (External) Crates |
   | --- | --- | --- |
   | **`#[non_exhaustive] pub enum`** | **No effect**; exhaustive `match` still works and catches missed variants internally | Matching on listed variants never satisfies exhaustiveness; downstream `match` MUST include a wildcard (`_`) arm; non-exhaustive enums are always considered inhabited |
   | **`#[non_exhaustive] pub struct`** | **No effect**; struct literals and exhaustive destructuring work normally | Cannot be constructed with struct literal syntax (constructor visibility is capped at `pub(crate)`); pattern matching MUST use `StructPattern` with `..` |
   | **`#[non_exhaustive]` enum variant** | **No effect** | Tuple variant constructor visibility is capped at `pub(crate)`; matching MUST include `..`; cannot cast an enum with a non-exhaustive variant via `as u8` outside the defining crate |
   `#[non_exhaustive]` when adding a new variant _should_ force callers to update

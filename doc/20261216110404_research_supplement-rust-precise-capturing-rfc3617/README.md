# Research Supplement: Rust Precise Capturing `use<...>` Syntax (RFC 3617)

- **Batch**: `21513-b248` (`code-producer-seat`)
- **Track / Cells**: Track D (`D328`-`D330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

Stabilized in Rust 1.82 via RFC 3617, precise capturing adds `use<...>` bounds to return-position `impl Trait` (RPIT) opaque types (for example, `fn f<'a, T>(x: &'a (), y: T) -> impl Sized + use<'a, T>`). It lets authors explicitly enumerate which in-scope lifetime, type, and const generic parameters the hidden return type captures, eliminating ad-hoc `Captures<'a>` helper-trait workarounds and enabling the Rust 2024 Lifetime Capture Rules (RFC 3498).

## Capture Semantics & Scope Rules

1. **Explicit vs. Implicit Capturing**:
   - Without `use<...>`, all in-scope type and const generic parameters are captured implicitly in every Rust edition; in Rust 2024+, in-scope lifetime parameters (including lifetimes from outer `impl` blocks and higher-ranked `for<'a>` binders) are also captured by default.
   - Adding `+ use<...>` overrides the default and captures _only_ the listed generic parameters (or nothing at all with `use<>`).
2. **Outer `impl` & Trait Parameters**:
   - Methods inside inherent or trait `impl<'a, 'b>` blocks can narrow captures to a subset (e.g., `-> impl Sized + use<'a>`) so callers do not remain unnecessarily borrowed on `'b`.
3. **Const Generic Nuance**:
   - A `const C: usize` parameter must be listed in `use<C>` if `C` appears in the hidden _type_ (such as `[(); C]`), whereas using `C` purely as a runtime value (such as `C + 1` returning `usize`) does not require capturing `C` (`impl Sized + use<>`).
4. **APIT Naming Constraint**:
   - Because anonymous generic parameters introduced by argument-position `impl Trait` (APIT) have no identifier to list inside `use<...>`, functions needing precise capturing over an APIT parameter must convert it to a named generic parameter.

## Rust 2024 Edition Migration (`impl_trait_overcaptures`)

The `impl_trait_overcaptures` lint (part of `rust-2024-compatibility`, invoked automatically by `cargo fix --edition`) detects RPIT signatures whose captured lifetime set expands under Rust 2024 and inserts `+ use<...>` bounds to preserve Rust 2021 borrow-checker behavior without overcapturing.

## Primary Sources

- [Rust RFC 3617 -- Precise Capturing (`use<...>`)](https://rust-lang.github.io/rfcs/3617-precise-capturing.html)
- [The Rust Edition Guide -- RPIT Lifetime Capture Rules (Rust 2024)](https://doc.rust-lang.org/edition-guide/rust-2024/rpit-lifetime-capture.html)

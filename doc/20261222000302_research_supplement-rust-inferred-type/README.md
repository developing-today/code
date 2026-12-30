# Research Supplement: The Rust Reference -- Inferred Type (`_`)

- **Primary source**: The Rust Reference, "Inferred type" (`types/inferred.html`).
- **Canonical URL**: `https://doc.rust-lang.org/reference/types/inferred.html`
- **Track / Batch**: Track D (`D682-D684`) / `21513-b514`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Semantics of the Type Placeholder `_`

In Rust's type grammar, the underscore token `_` denotes an **inferred type** -- a placeholder instructing the compiler's local type checker (based on Hindley-Milner unification within a function or constant body) to deduce the concrete type from surrounding expressions, trait bounds, and return expectations.

Unlike wildcard patterns (`let _ = expr;`, which discard values) or lifetime elision (`'_`), the inferred type `_` appears in **type position** wherever partial type annotation is helpful:

```rust
let nums: Vec<_> = (0..10).collect();          // Fixes container, infers element type
let parsed = "42".parse::<_>().unwrap_or(0u32); // Turbofish placeholder
let arr: [_; 3] = [1, 2, 3];                   // Fixes length, infers element type
```

## 2. Permitted vs. Forbidden Positions

Rust deliberately limits type inference to **function/closure/const/static bodies** so that item signatures remain self-documenting, locally checkable, and stable across crates:

- **Permitted**:
  - `let` binding type annotations (`let x: Option<_> = ...;`)
  - Expression turbofish type arguments (`iter.collect::<Result<Vec<_>, _>>()`)
  - `as` cast targets (`x as *const _`)
  - Closure parameter and return annotations (`|x: _| -> _ { ... }`)
  - Array repeat length/type placeholders inside bodies (`[0; _]` is not a type placeholder; `[_; N]` is)
- **Forbidden (compile error `E0121`)**:
  - Function (`fn`) parameter and return types
  - Struct, enum, and union field declarations
  - `const` and `static` item signatures
  - `type` aliases and `trait` / `impl` headers

## 3. Interaction with Numeric Fallbacks and Unconstrained Placeholders

- **Unconstrained `_`**: If no constraint pins down an inferred type variable (e.g., `let v: Vec<_> = Vec::new();` with no subsequent push or read), `rustc` emits error `E0282` ("type annotations needed").
- **Integer and float fallbacks**: Unconstrained integer literals default to `i32` and float literals to `f64` once all other unification constraints are solved; partial annotations like `Vec<_>` inherit these fallbacks if the element type is constrained only by an unsuffixed literal.

## 4. Ergonomic Best Practices

- **Use `Result<Vec<_>, _>` or `HashMap<_, _>` in `.collect::<...>()`**: Pins the outer collection type without repeating verbose inner generic parameters, keeping refactors localized when inner types change.
- **Avoid over-using `_` at subtle coercion boundaries**: Explicit concrete types in `as` casts or FFI pointers prevent accidental width or signedness mismatches during platform porting.

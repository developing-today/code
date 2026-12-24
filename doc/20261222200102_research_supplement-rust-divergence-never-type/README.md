# Rust Reference: Expression Divergence and Never-Type (`!`) Fallback

- **Batch**: `21513-b550` (`offset-producer-seat`, Track D: `D730-D732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement captures the normative rules for diverging expressions, the distinction between `!` and arbitrary uninhabited types, and `!` type-inference fallback in Rust, grounded in:

- The Rust Reference, _Divergence_: `https://doc.rust-lang.org/reference/divergence.html`.

## Definition and Sources of Divergence (`[divergence.intro]`)

- A **diverging expression** is an expression that never completes normal execution (for example, `return`, `break`, `continue`, infinite `loop {}`, empty `match`, or panic-generating macros such as `panic!` and `unreachable!`).
- Divergence propagates through surrounding expressions and blocks according to expression-specific rules (`block.diverging`, `if.diverging`, `loop.infinite.diverging`, `match.diverging`, `return.diverging`, etc.).

## Never Type (`!`) vs. Uninhabited Types (`[divergence.never]`)

- Every expression of type `!` is a diverging expression, and diverging expressions are not restricted solely to top-level type `!` (for example, `Some(loop {})` diverges while having type `Option<!>`).
- **Crucial distinction**: Being an uninhabited type is **not** sufficient to make an expression diverge. If `enum Empty {}` is defined and `fn make_empty() -> Empty { loop {} }`, calling `make_empty();` inside a function returning `!` fails to type-check because `Empty` does not trigger divergence coercion (the body evaluates to `()`, not `!`), whereas `make_never();` with return type `!` succeeds.

## Type-Inference Fallback and Structural Unification

- **Never-type fallback**: If an inferred type variable is unified **only** with diverging expressions, Rust infers that type to be `!`.
- **Trait bound interaction**: When a match arm or branch requires a trait bound (such as `Default::default()`) and the other arm diverges (`_ => return`), falling back to `!` can fail with `!: Default is not satisfied`.
- **Structural unification**: Type unification with diverging expressions can happen structurally inside a composite type; for instance, unifying `Default::default()` with `_ => Some(return)` infers `Option<!>`, which satisfies `Default` because `Option<T>` implements `Default` for any `T` (including `!`).

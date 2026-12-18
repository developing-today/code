# Rust `#[diagnostic::do_not_recommend]`: Trait Implementation Diagnostic Filtering

- **Batch**: `21513-b255` (`Track D`, cells `D337`-`D339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose and Placement in the `diagnostic` Namespace

In Rust libraries with layered generic traits or blanket implementations (such as ORMs, serialization frameworks, or type-level state machines), a missing trait bound on a user's concrete type often causes `rustc` to traverse internal blanket `impl` blocks and emit confusing errors pointing to private helper traits rather than the public trait the caller actually failed to satisfy.

The **`#[diagnostic::do_not_recommend]`** attribute -- defined alongside `#[diagnostic::on_unimplemented]` in the Rust Reference's _Diagnostic attributes_ chapter -- instructs the compiler **not** to suggest or report a specific trait implementation as a candidate when explaining a failed trait bound, steering the diagnostic back toward the high-level trait the user invoked.

## 2. Semantics and Behavioral Guarantees

| Aspect                        | Guarantee                                                                                                                                                  |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Type Checking & Coherence** | Strictly zero impact on trait resolution, method dispatch, coherence, or generated code. It affects compiler error reporting only.                         |
| **Target Item**               | Applied directly to a `trait` implementation (`impl ... for ...`) that acts as an internal bridge, blanket fallback, or unidiomatic conversion path.       |
| **Diagnostic Effect**         | Tells `rustc` not to surface that trait implementation in unsatisfied-bound notes/suggestions, instead reporting the outer missing trait bound directly.   |
| **Forward Compatibility**     | Part of the `#[diagnostic::...]` namespace, where unknown or unsupported diagnostic hints are designed to degrade gracefully without breaking compilation. |

### Conceptual Usage Pattern

```rust
pub trait IntoQuery {}

pub trait InternalSqlExpr {}

#[diagnostic::do_not_recommend]
impl<T: InternalSqlExpr> IntoQuery for T {}
```

Without `#[diagnostic::do_not_recommend]`, passing a type that does not implement `IntoQuery` can cause the compiler to tell the caller to implement the internal `InternalSqlExpr` trait. With the attribute applied to the blanket bridge `impl`, `rustc` reports directly that the user's type does not implement `IntoQuery`.

## 3. Interaction with `#[diagnostic::on_unimplemented]`

- **`on_unimplemented`** customizes the _message, label, and note_ shown when a specific trait is not satisfied.
- **`do_not_recommend`** prunes noisy _blanket or intermediate `impl` blocks_ from the trait-solver error search tree so the compiler actually reaches and displays the right top-level trait error (including any `on_unimplemented` message attached to it).

## 4. Library Authoring Guidelines

1. **Apply to Internal Blanket Bridges**: Annotate blanket `impl<T: InternalTrait> PublicTrait for T` blocks whose helper bounds users are never meant to implement manually.
2. **Test Error Output with UI Tests**: Pair `#[diagnostic::do_not_recommend]` with `trybuild` or rustc UI `.stderr` snapshot tests to verify that downstream error messages stay concise across compiler releases.
3. **Do Not Rely on It for Soundness**: Because it is purely a diagnostic hint, never use it as a substitute for sealed traits or visibility boundaries.

## 5. Primary References

- The Rust Reference -- Diagnostic attributes (`#[diagnostic::do_not_recommend]`): https://doc.rust-lang.org/reference/attributes/diagnostics.html
- Rust compiler attribute parser documentation (`DoNotRecommendParser`): https://doc.rust-lang.org/nightly/nightly-rustc/rustc_attr_parsing/attributes/diagnostic/do_not_recommend/struct.DoNotRecommendParser.html

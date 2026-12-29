# Rust `let` Chains in Edition 2024 (Rust 1.88.0)

- **Batch**: `21513-b253` (`Track D`, cells `D334`-`D336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Announcing Rust 1.88.0 (`let` chains, naked functions, boolean `cfg` literals): https://blog.rust-lang.org/2025/06/26/Rust-1.88.0/

## 1. Feature Overview: Flattening Nested `if let` / `while let`

Stabilized in **Rust 1.88.0** (June 2025), **`let` chains** allow chaining multiple `let <pattern> = <expr>` bindings together with `&&` inside `if` and `while` conditions, freely intermingled with ordinary boolean expressions.

- Patterns in each `let` sub-expression may be either **refutable** or **irrefutable**.
- Bindings introduced by earlier `let` clauses are immediately in scope for subsequent clauses in the same `&&` chain as well as the `if` / `while` body.
- Eliminates deeply nested `if let` pyramids and ad hoc macro crates (such as `if_chain`).

```rust
if let Channel::Stable(v) = release_info()
    && let Semver { major, minor, .. } = v
    && major == 1
    && minor == 88
{
    println!("`let_chains` was stabilized in this version");
}
```

## 2. Why `let` Chains Require Rust Edition 2024

Unlike async closures (which stabilized in Rust 1.85 across both Edition 2021 and Edition 2024), **`let` chains are gated strictly to `edition = "2024"`** (and later):

- **Temporary drop-order dependency**: Edition 2024 changed the temporary scope of `if let` scrutinees so temporaries created in the condition drop consistently before the `else` branch (and in predictable order across chained expressions).
- **Soundness / implementation integrity**: Earlier attempts to stabilize `let` chains on Edition 2021 hit subtle drop-order edge cases with temporaries and guards; scoping stabilization to Edition 2024 made the semantics clean and consistent.

## 3. Practical Guidance & Companion Patterns

| Pattern                             | Best Fit                                                                                              |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **`if let ... && let ... && cond`** | Guarding a block on multiple fallible extractions and predicates without early exit.                  |
| **`let ... else { return; }`**      | Early-return / guard-clause flattening when failure exits the enclosing function or loop.             |
| **`while let ... && cond`**         | Loop conditions that simultaneously destructure an iterator/channel item and check a state predicate. |

- **MSRV & Edition requirement**: Crates using `let` chains must declare both `edition = "2024"` and `rust-version = "1.88"` (or newer) in `Cargo.toml`.

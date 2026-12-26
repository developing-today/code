# Track I Supplement (I100-I102): Cargo [features] dep: Implicit Feature Suppression, Weak Dependency Features & SemVer Stability

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging & Toolchains) -- `I100`, `I101`, `I102`
- **Created**: 2026-12-12T21:27:00Z

## 1. Scope & Motivation

Cargo optional dependencies (`optional = true`) historically exposed an
implicit public feature with the same name as each optional dependency crate,
leaking internal implementation dependencies into a crate's public SemVer API.
Rust 1.60 introduced the `dep:` syntax and weak dependency feature forwarding
(`?/`) so crate authors can encapsulate optional dependencies cleanly without
breaking downstream feature unification.

## 2. Optional Dependencies & `dep:` Implicit Feature Suppression (`I100`)

| Syntax in `[features]`                      | Behavior                                                                                                  | Public Feature Surface                                               |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| _(omitted for `foo = { optional = true }`)_ | Cargo implicitly synthesizes `foo = ["dep:foo"]`                                                          | `foo` is exposed as a public feature (`cfg(feature = "foo")`)        |
| `avif = ["dep:ravif", "dep:rgb"]`           | Referencing an optional dependency with `dep:` anywhere in `[features]` **disables** its implicit feature | Only `avif` is public; `ravif` and `rgb` are hidden internal details |
| `foo = ["dep:foo", "other"]`                | Explicitly keeps `foo` as a public feature while attaching extra feature activations                      | `foo` remains public with explicit semantics                         |

- **MSRV Note**: Both `dep:` and `?/feature` syntax require Rust 1.60+.
  Grouping multiple internal optional dependencies under one domain feature
  (such as `avif = ["dep:ravif", "dep:rgb"]`) prevents downstream users from
  depending on crate names that may later be swapped out.

## 3. Dependency Feature Forwarding (`/` vs `?/`) (`I101`)

- **Strong Forwarding (`crate_name/feat`)**: Enables `feat` on `crate_name`
  and, if `crate_name` is an optional dependency, **also enables** `crate_name`
  itself (implicitly pulling in the optional crate).
- **Weak Dependency Features (`crate_name?/feat`)**: Enables `feat` on
  `crate_name` **only if** `crate_name` is already enabled by some other
  feature or crate in the dependency graph. This allows a crate to propagate
  cross-cutting features (such as `serde` or `std`) to optional dependencies
  without forcing those optional dependencies to compile when unused.

## 4. Default Features & SemVer Trade-Offs (`I102`)

- **Default-Feature Unification Trap**: Because Cargo unifies features
  additively across the dependency graph, if _any_ crate in the graph omits
  `default-features = false` on a shared dependency, that dependency's
  `default` feature set is enabled globally. Every `no_std` or minimal-feature
  consumer must explicitly set `default-features = false`.
- **SemVer Breaking Change**: Removing a feature from `[features] default`
  is a SemVer-incompatible change because downstream crates relying on default
  features will fail to compile. Only place stable, long-lived capabilities in
  `default`, and keep heavy or experimental backends behind opt-in `dep:`
  features.

## 5. Primary References

- The Cargo Book -- Features (`dep:`, optional dependencies, default features):
  https://doc.rust-lang.org/cargo/reference/features.html
  | Syntax in `[features]` | Behavior | Public Feature Surface |
  | --- | --- | --- |
  | _(omitted for `foo = { optional = true }`)_ | Cargo implicitly synthesizes `foo = ["dep:foo"]` | `foo` is exposed as a public feature (`cfg(feature = "foo")`) |
  | `avif = ["dep:ravif", "dep:rgb"]` | Referencing an optional dependency with `dep:` anywhere in `[features]` **disables** its implicit feature | Only `avif` is public; `ravif` and `rgb` are hidden internal details |
  | `foo = ["dep:foo", "other"]` | Explicitly keeps `foo` as a public feature while attaching extra feature activations | `foo` remains public with explicit semantics |
  additively across the dependency graph, if _any_ crate in the graph omits

# Rust Reference: Patterns, Refutability, and Binding Modes

- **Track / Cells**: Track D (`D406`, `D407`, `D408`)
- **Batch**: `21513-b307`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/reference/patterns.html
  - https://doc.rust-lang.org/edition-guide/rust-2024/match-ergonomics.html

## Refutability vs. Irrefutability

Rust classifies every pattern as either **refutable** or **irrefutable**:

- **Irrefutable pattern**: Always matches any value of the scrutinee's type (e.g., `let (x, y) = (1, 2);`). Required in `let` bindings (without `else`), function parameters, closure parameters, and `for` loop bindings.
- **Refutable pattern**: May fail to match some values of the scrutinee's type (e.g., literal patterns like `3`, enum variants like `Some(x)`, range patterns). Allowed in `match` arms, `if let`, `while let`, and `let ... else`.

## Identifier Patterns, `@` Bindings, and `ref` / `ref mut`

- **Move vs. Copy default**: An identifier pattern moves or copies the matched value depending on whether the type implements `Copy`.
- **Subpattern binding (`variable @ subpattern`)**: Binds the matched value to `variable` while simultaneously testing `subpattern` (e.g., `e @ 1..=5` binds the matched integer to `e`). An identifier pattern is irrefutable if it has no `@` subpattern or if its `@` subpattern is itself irrefutable.
- **Path precedence**: Path patterns (constants, unit structs, unit enum variants) take precedence over identifier patterns. Specifying `ref` or `ref mut` on an identifier that shadows a constant is a compile error.
- **Reference bindings (`ref` / `ref mut`)**: `ref` is not matched against the scrutinee; it modifies the binding mode so the variable binds to `&T` or `&mut T` in place rather than moving out of a destructured field. Mixing move bindings and `ref` bindings in one non-`Copy` struct pattern causes a **partial move**.

## Default Binding Modes (Match Ergonomics)

When a non-reference pattern (such as `Some(y)` or `[x]`) matches against a reference scrutinee (`&Option<i32>` or `&[()]`), Rust automatically dereferences the scrutinee and transitions the **default binding mode**:

- Matching a `&T` scrutinee shifts the default binding mode from `move` to `ref`.
- Matching a `&mut T` scrutinee shifts the default binding mode from `move` to `ref mut` (unless already in `ref`, which remains `ref`).
- Any inner identifier without an explicit binding modifier inherits that default binding mode.

## Rust 2024 Match Ergonomics Reservations

To preserve future language design space and remove confusing interactions between implicit and explicit modes, **Rust 2024** tightens pattern rules:

1. **No explicit `mut`, `ref`, or `ref mut` under a non-`move` default binding mode**: Writing `mut`, `ref`, or `ref mut` on a binding is an error unless the pattern prefix leading to that binding is fully explicit (default binding mode is still `move`).
2. **No reference patterns (`&` / `&mut`) under a non-`move` default binding mode**: Patterns such as `let [&x] = &[&()];` are rejected in Edition 2024 because the outer `[...]` already shifted the default binding mode from `move` to `ref`. Rewrite with an explicit leading `&` (e.g., `let &[&x] = &[&()];`) or omit redundant `ref` (e.g., `let [x] = &[()];`).

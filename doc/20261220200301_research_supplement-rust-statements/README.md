# Research Supplement: The Rust Reference -- Statements

- **Track / Cells**: Track D (`D607-D609`)
- **Batch**: `21513-b458` (`code-producer-seat`)
- **Primary Source**: The Rust Reference, "Statements" ([doc.rust-lang.org/reference/statements.html](https://doc.rust-lang.org/reference/statements.html))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Statement Taxonomy

A **statement** is a component of a block expression in Rust. Although Rust is primarily an expression language, the Reference defines two statement categories (plus empty `;` statements and semicolon-terminated macro invocations):

1. **Declaration statements**: Introduce one or more names into the enclosing block scope -- either **item declarations** or **`let` statements**.
2. **Expression statements**: Evaluate an expression for its side effects and discard the resulting value.

## 2. Declaration Statements

### 2.1 Item Declarations Inside Blocks

- Syntactically identical to module-level item declarations (`fn`, `struct`, `enum`, `const`, `trait`, `impl`, `use`, `mod`).
- Scope is restricted to the enclosing block; block-local items and their sub-items **do not** have canonical paths.
- Block-local items do **not** implicitly capture the enclosing function's generic parameters, parameters, or local variables (e.g., an inner `fn` cannot reference an outer `let` binding).

### 2.2 `let` and `let ... else` Statements

- Introduce variables via a pattern, optional type annotation, optional initializer expression, and optional `else` block.
- Variables are visible from the point of declaration until the end of the enclosing block scope unless shadowed by a subsequent declaration.
- **Refutability and divergence**:
  - Without an `else` block, the pattern MUST be **irrefutable**.
  - With an `else` block, the pattern may be **refutable**; when the pattern fails to match, the `else` block executes and MUST **diverge** (evaluate to the never type `!`, e.g., via `return`, `break`, `continue`, or `panic!`).

## 3. Expression Statements and Attributes

- **Semicolon rules**:
  - `ExpressionWithoutBlock` statements require a trailing `;`.
  - `ExpressionWithBlock` statements (such as `if`, `match`, `loop`, or block expressions) may omit the trailing `;` only when the expression evaluates to the unit type `()`. If the expression evaluates to a non-unit type (e.g., `i32`), a trailing `;` is required to discard its value.
- **Attributes on statements**: Statements accept outer attributes; the meaningful attributes on statements are `cfg` and lint-check attributes (`allow`, `warn`, `deny`, `forbid`).

## 4. Verification Checklist for Integrator Review

- Verify that `https://doc.rust-lang.org/reference/statements.html` resolves to the Rust Reference "Statements" chapter.
- Confirm rules on block-local item scoping/non-capture, `let ... else` divergence, expression-statement unit-type semicolon omission, and statement attributes.

# Rust Reference: Place Expressions, Value Expressions, and Temporary Scopes

- **Track / Cells**: Track D (`D415`-`D417`)
- **Batch**: `21513-b314` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://doc.rust-lang.org/reference/expressions.html>
- **Companion Source**: <https://doc.rust-lang.org/reference/destructors.html>

## 1. Place Expressions vs. Value Expressions

The Rust Reference classifies every expression into two categories based on whether it designates a memory location or computes a value:

- **Place expression**: Represents a memory location. Place expressions are paths referring to local variables or `static` items, dereference expressions (`*expr`), array and slice indexing expressions (`expr[expr]`), field expressions (`expr.f`), and parenthesized place expressions (`(place)`).
- **Value expression**: Any other expression that produces an actual value rather than naming an existing memory location (such as literals, function calls, struct/tuple/array constructors, arithmetic or logical operations, and block expressions).
- **Operand contexts**: Within each expression, sub-expressions occur in either a **place context** or a **value context**. Place contexts include the left-hand side of assignment and compound assignment (`=`, `+=`), the operand of unary borrow (`&`, `&mut`, `&raw const`, `&raw mut`), the implicit receiver of method calls and field/index projections, the scrutinee of `match` and `if let`, and the initializer of a `let` statement with a `ref` or `&` pattern.

## 2. Evaluation Semantics, Moves, and Mutability

Evaluating an expression depends on the pairing of expression kind and context:

1. **Place expression in a value context**: Moves the value out of the memory location if the type does not implement `Copy`, or copies the value if it implements `Copy`. Moving out of a dereference of a shared or mutable reference, or behind a `Drop` type, is disallowed unless the place is an owned `Box<T>`.
2. **Value expression in a place context**: Creates an anonymous **temporary** memory location initialized with the evaluated value, then treats that temporary as the place. This allows constructs like `&compute_value()` or `get_vec().len()` without explicit bindings.
3. **Mutability rules**: Writing to or taking a mutable borrow (`&mut`) of a place requires the underlying binding or dereferenced pointer to be mutable. Temporary values created from value expressions in place context are inherently mutable until borrowed, whereas `static` items without interior mutability (`UnsafeCell`) are immutable unless declared `static mut`.

## 3. Temporary Scopes and Lifetime Extension

Temporary values created when a value expression appears in a place context are dropped at the end of their **temporary scope**:

- **Default temporary scope**: Usually the innermost enclosing statement, or the body of a function/block when the expression is the tail expression of a block. In `if`, `while`, and `match` scrutinees, temporaries live through the evaluation of the condition or match arm as specified in the Destructors reference.
- **Temporary lifetime extension**: In a `let` statement, the temporary scope of certain value expressions (such as borrowing a temporary directly or inside tuple, struct, array, or slice constructors) is extended to the enclosing block scope so that bindings like `let r = &String::from("ok");` remain valid for subsequent statements.
- **Promotion vs. extension**: Constant-evaluable rvalues without interior mutability or custom `Drop` implementations may be promoted to `'static` read-only memory (`const` promotion), giving `&42` a `'static` lifetime rather than a block-scoped temporary lifetime.

## 4. Relevance to Spec-Gen and Language Verification

Formalizing place vs. value contexts is critical for Rust semantics tooling, borrow-checker specifications, and MIR lowering:

- Lowering rules must distinguish move vs. copy reads from place projections without prematurely materializing temporaries.
- Drop-order checks depend directly on exact temporary scopes and lifetime-extension boundaries, especially around `let` bindings, `match` guards, and short-circuiting boolean operators.
- Static verification suites should explicitly test value expressions in place contexts (`&mut f()`, `match f() { ... }`), partial moves from struct fields, and non-extended temporaries inside method call chains.

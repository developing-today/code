# Rust Reference: Constant Evaluation (`const_eval`)

- **Track / Cells**: Track D (`D409`, `D410`, `D411`)
- **Batch**: `21513-b309`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/reference/const_eval.html
  - https://rustc-dev-guide.rust-lang.org/const-eval.html

## Constant Expressions vs. Const Contexts

- **Const contexts** are positions where the compiler **must** evaluate an expression at compile time:
  - Initializers of `const` items and `static` items
  - Array type length expressions (`[T; N]`)
  - Enum variant discriminants
  - `const { ... }` blocks and const generic arguments
- **Outside const contexts**: Constant expressions _may_ be evaluated at compile time, but evaluation at compile time is not guaranteed.
- **Error semantics**: Out-of-bounds array indexing, integer overflow, or explicit panics are **compile-time errors** inside a const context, whereas outside a const context they produce warnings and panic at runtime.
- **Evaluation-time checking**: Certain restrictions in const contexts are checked only if the code path is actually executed during evaluation; syntactically unreachable disallowed operations do not fail unless reached.

## Permitted Operations and Restrictions

- **Allowed in constant expressions**: Literals, paths to functions and constants (non-recursive), block expressions (including `unsafe` and `const` blocks with `let` bindings and assignments), and built-in arithmetic/logical/comparison operators on integers, floats, `bool`, and `char`.
- **`Drop` restriction**: Operands evaluated in a constant expression must not cause `Drop::drop` calls to execute.
- **Casts**: Cast expressions are permitted _except_ pointer-to-address casts and function-pointer-to-address casts.
- **Borrows and interior mutability**:
  - Creating a top-level `&mut` to a temporary in a `const` item (`const C: &u8 = &mut 0;`) is disallowed.
  - Shared borrows of interior-mutable temporaries (e.g., `&AtomicU8::new(0)`) are allowed only when their scope is not extended past the expression; borrowing a `static` item (`&S`) is permitted.
  - Empty arrays are a notable special case promoted even behind mutable borrows (`const C: &[u8] = { let x: &mut [u8] = &mut []; x };`).

## `const fn` and Compiler Pipeline Notes

- A `const fn` (plus tuple struct and tuple enum variant constructors) can be called from both const contexts (interpreted by the compiler at compile time) and runtime contexts (behaving like a normal function). Its body may use only constant expressions.
- Inside `rustc`, constant evaluation runs on borrow-checked, optimized MIR, producing either a **valtree** (for type-system constants like array lengths and const generics) or a **MIR constant value** (for `static` and value-level `const` items).
- **Outside const contexts**: Constant expressions _may_ be evaluated at compile time, but evaluation at compile time is not guaranteed.
- **Casts**: Cast expressions are permitted _except_ pointer-to-address casts and function-pointer-to-address casts.

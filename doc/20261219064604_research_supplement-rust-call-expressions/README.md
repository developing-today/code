# Research Supplement: The Rust Reference -- Call Expressions (`[expr.call]`)

- Track: Track D (`D508-D510`)
- Batch: `21513-b383`
- Primary Source: The Rust Reference, _Call expressions_ (`[expr.call]`).
- Reference URL: https://doc.rust-lang.org/reference/expressions/call-expr.html

## 1. Syntax and Evaluation Model

A call expression invokes a function operand with zero or more comma-separated argument operands:

```text
CallExpression -> Expression ( CallParams? )
CallParams     -> Expression ( , Expression )* ,?
```

The leading expression is the **function operand**, and the parenthesized expressions are the **argument operands** (an optional trailing comma is permitted). If the invoked function eventually returns, the call expression completes (`[expr.call.convergence]`).

## 2. Callable Trait Dispatch and Automatic Coercions

For non-function types (such as closures or user types implementing callable traits), the call expression `f(...)` dispatches to the call method of one of the callable traits based on how the function operand is taken (`[expr.call.trait]`):

- `Fn` or `AsyncFn` -- shared reference (`&self`)
- `FnMut` or `AsyncFnMut` -- mutable reference (`&mut self`)
- `FnOnce` or `AsyncFnOnce` -- by value (`self`)

Before dispatch, the compiler automatically borrows the function operand if needed and automatically dereferences it as required (`[expr.call.autoref-deref]`).

## 3. Disambiguating Function Calls (Fully-Qualified Syntax)

All function and method calls in Rust desugar to a more explicit **fully-qualified syntax** (`[expr.call.desugar.fully-qualified]`, historically referred to in RFC 132 and community docs as "UFCS"). Explicit qualification is required whenever in-scope items create receiver or referent ambiguity (`[expr.call.desugar.limits]`):

1. **Trait Name Collisions**: Multiple in-scope traits define methods with the same name for the same type.
2. **Undesirable Auto-Deref**: Distinguishing between a method defined on a smart pointer itself (e.g., `Rc::clone(&p)`) versus a method on the smart pointer's referent.
3. **Nullary Associated Functions**: Associated functions that take no receiver argument (such as `Default::default()` or `size_of::<T>()`), where the target type cannot be inferred from a receiver expression.

- Primary Source: The Rust Reference, _Call expressions_ (`[expr.call]`).

# Research Supplement: Rust Reference -- Call Expressions

- **Batch**: `21513-b431` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D571-D573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference (_Call expressions_): https://doc.rust-lang.org/reference/expressions/call-expr.html

## 1. Syntax (`[expr.call.syntax]`)

A call expression invokes a function, closure, tuple-struct/tuple-variant constructor, or any value whose type implements the callable traits:

```text
CallExpression -> Expression ( CallParams? )
CallParams     -> Expression ( , Expression )* ,?
```

Trailing commas inside `CallParams` are permitted.

## 2. Callable Trait Dispatch and Autoref/Deref

When the callee expression is not a direct function item or function pointer, Rust desugars the call through the callable traits (`Fn`, `FnMut`, `FnOnce`, and their async counterparts such as `AsyncFnOnce`), applying automatic borrow/deref (`[expr.call.autoref-deref]`) to match the trait receiver:

- `Fn` / `AsyncFn`: shared reference (`&self`).
- `FnMut` / `AsyncFnMut`: mutable reference (`&mut self`).
- `FnOnce` / `AsyncFnOnce`: by value (`self`).

## 3. Disambiguating Function Calls (`[expr.call.desugar.fully-qualified]`)

When multiple traits in scope or an inherent implementation and a trait define methods with the same name, Rust supports **fully qualified syntax** (formerly known as Universal Function Call Syntax, UFCS) to resolve the target unambiguously:

- Simple type paths: `Type::method(receiver, args...)` or `Trait::method(receiver, args...)`.
- Complex types (arrays, tuples, slices, trait casts) or explicit trait-for-type qualification: `<Type as Trait>::method(receiver, args...)`, e.g., `<[u8; 4]>::try_from(...)`.

## 4. Verification Checklist (Integrator)

- Confirm the Rust Reference URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.

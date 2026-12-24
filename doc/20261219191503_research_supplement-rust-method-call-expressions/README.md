# Research Supplement: Rust Reference Method-Call Expressions (D541-D543)

- **Batch**: `21513-b408` (`code-producer-seat`)
- **Track**: Track D (`D541-D543`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `01b25a55a101c2e13d7e8c705c32c2d6b81518a8`
- **Primary Source**:
  - The Rust Reference, Method-call expressions (`[expr.method]`): https://doc.rust-lang.org/reference/expressions/method-call-expr.html

## 1. Specification Summary

In The Rust Reference (`[expr.method]`), a **method-call expression** consists of a **receiver expression**, followed by a single dot (`.`), a path segment naming the method (optionally with turbofish generic arguments), and a parenthesized argument list (`receiver.method::<T>(args...)`).

## 2. Receiver Candidate Chain and Method Resolution

1. **Autoderef Candidate List**: To resolve `receiver.method(...)`, Rust builds an ordered list of candidate receiver types by **repeatedly dereferencing** the receiver expression's type (using `Deref` and built-in dereference rules) until no further dereference applies, with unsized coercion applied at the end when applicable.
2. **Value, Shared-Ref, and Mut-Ref Probing**: For each candidate type `T` in that autoderef chain, Rust searches in order for a matching method taking `T` by value, `&T`, or `&mut T` (auto-referencing the receiver automatically without requiring explicit `&` or `&mut` at the call site).
3. **Inherent Methods Before Trait Methods**: At each step, inherent methods defined directly on the candidate type take precedence over visible trait methods in scope; if multiple traits in scope supply a matching method at the same resolution step, the call is ambiguous and must be disambiguated with fully qualified syntax (`Trait::method(&receiver, ...)`).
4. **Distinction from Callable Struct Fields**: Dot-call syntax `obj.f()` always invokes method lookup rather than calling a closure/function stored in field `f`; invoking a callable field requires grouping the field access as `(obj.f)()`.

## 3. Relevance to `developing-today/code`

- **API Ergonomics and Static Analysis**: Understanding Rust's autoderef/autoref probe order prevents subtle shadowing bugs when smart-pointer wrappers (like `Arc<T>`, `Box<T>`, or custom `Deref` newtypes) implement inherent methods with the same name as inner types or traits.

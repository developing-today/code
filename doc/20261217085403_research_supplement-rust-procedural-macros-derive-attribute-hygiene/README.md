# Rust Reference: Procedural Macros, Macro Kinds, and Span Hygiene

- **Batch**: `21513-b291` (`Track D`, cells `D385`-`D387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/reference/procedural-macros.html (The Rust Reference -- Procedural Macros)
  - https://doc.rust-lang.org/src/proc_macro/lib.rs.html (`proc_macro` standard crate)

## 1. Crate Model and `proc_macro::TokenStream`

Procedural macros are Rust functions compiled into a dedicated `proc-macro` crate (`crate-type = ["proc-macro"]`) and executed by `rustc` during macro expansion. Every procedural macro accepts and returns `proc_macro::TokenStream`, an abstract sequence of token trees (identifiers, literals, punctuation, and delimiter-balanced groups) rather than raw source text.

Because `proc_macro` types are coupled to the compiler's internal driver, procedural macro crates must live in their own crate (often paired with a facade library crate that re-exports the macros alongside runtime traits) and cannot be invoked inside the same crate that defines them. All exported macro functions must be `pub` at the crate root.

## 2. The Three Procedural Macro Kinds

| Kind              | Defining Attribute                                     | Function Signature                                        | Expansion Behavior                                                                                                                         |
| :---------------- | :----------------------------------------------------- | :-------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **Function-like** | `#[proc_macro]`                                        | `fn(TokenStream) -> TokenStream`                          | Invoked as `foo!(...)`; replaces the invocation with the returned token stream in item, statement, expression, type, or pattern positions  |
| **Derive**        | `#[proc_macro_derive(Name, attributes(helper1, ...))]` | `fn(TokenStream) -> TokenStream`                          | Invoked via `#[derive(Name)]` on `struct`, `enum`, or `union`; **appends** generated items without modifying or removing the original item |
| **Attribute**     | `#[proc_macro_attribute]`                              | `fn(attr: TokenStream, item: TokenStream) -> TokenStream` | Invoked as `#[my_attr(args)]` on an item; **replaces** the annotated item with the returned token stream                                   |

### Derive Helper Attributes

`#[proc_macro_derive(MyTrait, attributes(my_helper))]` declares inert **derive macro helper attributes** (`#[my_helper(...)]`) scoped to the item and its fields/variants while the derive macro is active. Helper attributes carry no independent expansion semantics; the derive macro inspects them in its input `TokenStream` to configure code generation.

## 3. Procedural Macro Hygiene and Spans

Unlike `macro_rules!` (which uses mixed-site hygiene by default), procedural macros are **unhygienic** when identifiers are constructed with `Span::call_site()`:

- **`Span::call_site()`**: Resolves identifiers as if written directly at the macro invocation site. Generated code can reference local variables from the caller and callers can refer to generated bindings, but generated references to standard library items (e.g., `Result`, `Option`, `From`) can be shadowed by user-defined types unless written with absolute paths such as `::core::result::Result` or `::std::option::Option`.
- **`Span::mixed_site()`**: Matches `macro_rules!` hygiene -- local variables, labels, and `$crate`-style private bindings resolve at the macro definition site, while items and traits resolve at the call site. This prevents accidental capture of caller-local variables inside generated temporary bindings.
- **Error Diagnostics**: Preserving input token spans (`Spanned` / original `Span`) on emitted tokens ensures `rustc` type-check and borrow-check errors underline the exact offending field or argument in the user's source code rather than the macro invocation header.

## 4. Design and Determinism Guidelines

- **Deterministic Expansion**: Procedural macros run inside the compiler process and should behave as pure functions of their input `TokenStream` (avoiding network calls, timestamps, or non-deterministic filesystem reads that break incremental compilation and reproducible builds).
- **Absolute Core Paths**: Always qualify emitted trait and type paths (`::core::clone::Clone`, `::core::fmt::Debug`) so expansions work in both `no_std` crates and crates that shadow prelude names.
- **Structured Compile Errors**: Prefer emitting `::core::compile_error!("...")` tokens anchored to the offending input span rather than panicking, so IDEs and callers receive precise diagnostics.
  | Kind | Defining Attribute | Function Signature | Expansion Behavior |
  | :--- | :--- | :--- | :--- |
  | **Function-like** | `#[proc_macro]` | `fn(TokenStream) -> TokenStream` | Invoked as `foo!(...)`; replaces the invocation with the returned token stream in item, statement, expression, type, or pattern positions |
  | **Derive** | `#[proc_macro_derive(Name, attributes(helper1, ...))]` | `fn(TokenStream) -> TokenStream` | Invoked via `#[derive(Name)]` on `struct`, `enum`, or `union`; **appends** generated items without modifying or removing the original item |
  | **Attribute** | `#[proc_macro_attribute]` | `fn(attr: TokenStream, item: TokenStream) -> TokenStream` | Invoked as `#[my_attr(args)]` on an item; **replaces** the annotated item with the returned token stream |

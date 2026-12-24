# Rust Reference: Lifetime Elision in Functions, Trait Objects, and `const`/`static`

- **Batch**: `21513-b296` (`Track D`, cells `D391`-`D393`)
- **Primary Sources**:
  - [Lifetime elision -- The Rust Reference](https://doc.rust-lang.org/reference/lifetime-elision.html)
  - [Lifetime Elision -- The Rustonomicon](https://doc.rust-lang.org/nomicon/lifetime-elision.html)

## 1. The Three Function Elision Rules (D391)

Rust applies deterministic lifetime elision rules to function items, function pointers, and closure trait signatures (and supports the explicit placeholder `'_`, which is preferred for elided lifetimes in paths):

1. **Distinct input parameters**: Each elided lifetime in input parameter position becomes a distinct lifetime parameter.
2. **Single input propagation**: If there is exactly one input lifetime (whether elided or explicitly written), that lifetime is assigned to all elided output lifetimes.
3. **Method receiver propagation**: In method signatures where the receiver has type `&Self` or `&mut Self`, the receiver's lifetime is assigned to all elided output lifetime parameters.

If an output lifetime cannot be inferred after applying these rules (for example, two `&str` inputs with no `&self` receiver), the compiler rejects the signature and requires explicit annotations.

## 2. Default Trait Object Lifetime Bounds (D392)

Trait object lifetimes (`dyn Trait + 'a`) follow separate default rules (defined in RFC 599 and amended by RFC 1156):

- **Explicit `'_`**: Follows the standard function/context elision rules.
- **Containing generic type**: When `dyn Trait` appears as a type argument of a generic type, a unique lifetime bound from the containing type becomes the default; if the containing type imposes multiple bounds, an explicit bound is required.
- **Trait definition bounds & fallback**: Otherwise, a single lifetime bound on the trait definition is used (or `'static` if `'static` is among the bounds). If the trait has no lifetime bounds, the bound is inferred inside expressions and defaults to `'static` outside expressions (such as in `Box<dyn Trait>` field or signature positions).

## 3. `const` and `static` Elision & Engineering Takeaways (D393)

- References in `const` and `static` items default to `'static`, except when a `const`/`static` contains function or closure references whose own reference parameters are first resolved via the standard function elision rules (erroring if ambiguous).
- **Engineering takeaways for `developing-today/code`**:
  - Prefer explicit `'_` in struct/enum path return types (e.g., `Iter<'_>`) so callers immediately see that a returned handle borrows from `&self`.
  - When accepting `Box<dyn Trait>` or `&dyn Trait` in generic APIs, remember the implicit `'static` default on `Box<dyn Trait>` and add `+ '_` or `+ 'a` explicitly whenever borrowing non-`'static` state.

Refs #21513
Refs #18437
Refs #20785

# Track D Supplement (D76-D78): Rust std::borrow::Cow<'a, B> -- Zero-Copy Borrowing & Lazy Allocation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust, Systems Programming, Concurrency & Memory Models) -- `D76`, `D77`, `D78`
- **Created**: 2026-12-12T11:15:00Z

## 1. Scope & Motivation

Parsers, URL/path normalizers, JSON unescapers, and template renderers often
return unmodified slices of their input on 95% of calls while needing to
allocate a new `String` or `Vec<T>` only on the rare path that requires
escaping or normalization. Returning `String` unconditionally wastes heap
allocations on the fast path; returning `&str` cannot represent modified
outputs. `std::borrow::Cow<'a, B>` bridges both cases with a two-variant enum
(`Borrowed(&'a B)` / `Owned(<B as ToOwned>::Owned)`).

## 2. Core Operations & Smart-Pointer Semantics (`D76`)

| API / Concept              | Behavior                                                                 | Allocation Effect                                                               |
| -------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| **`Cow::Borrowed(&'a B)`** | Holds an immutable reference tied to lifetime `'a`                       | Zero heap allocation                                                            |
| **`Cow::Owned(O)`**        | Holds an owned value (e.g., `String`, `Vec<T>`, `PathBuf`)               | Already owned; no extra clone on `to_mut()` or `into_owned()`                   |
| **`Deref<Target = B>`**    | Transparently exposes immutable methods on `B` (`&str`, `&[T]`, `&Path`) | Zero allocation; callers inspect `Cow` identically to `&B`                      |
| **`cow.to_mut()`**         | Returns `&mut <B as ToOwned>::Owned`                                     | Clones lazily ONLY if currently `Borrowed`; mutates in place if already `Owned` |
| **`cow.into_owned()`**     | Consumes `Cow` and returns `<B as ToOwned>::Owned`                       | Clones if `Borrowed`; zero-cost move if `Owned`                                 |

Primary references:

- Rust Standard Library -- `std::borrow::Cow`: https://doc.rust-lang.org/std/borrow/enum.Cow.html

## 3. Common Design Pitfalls (`D77`)

- **Using `Cow<'a, str>` When the Output Always Allocates**: If a function
  unconditionally modifies or formats its input (or always needs `'static`
  ownership immediately), `Cow` adds enum-tag overhead and lifetime noise with
  zero allocation savings; return `String` directly.
- **Confusing `Cow` With Shared Reference-Counted CoW**: Cloning a
  `Cow::Owned(vec)` deep-clones the underlying `Vec`; when multiple owners
  need shared read access with lazy copy-on-write mutation, use `Rc::make_mut`
  or `Arc::make_mut` instead.
- **Accidental Lifetime Contamination in Long-Lived Structs**: Storing
  `Cow<'a, str>` inside long-lived structs propagates `'a` across APIs; for
  static defaults plus dynamic overrides, `Cow<'static, str>` avoids viral
  lifetime parameters cleanly.

## 4. Zero-Copy Borrowing Guidelines for ID (`D78`)

1. **Return `Cow<'a, str>` / `Cow<'a, [u8]>` From Normalizers & Unescapers**:
   Borrow the input slice when no transformation is needed and allocate only
   when escaping or rewriting actually occurs.
2. **Use `Cow<'static, str>` for Config/Error Messages Mixing Literals and
   Formatted Strings**: Avoid heap allocations for static string literals while
   still accepting owned dynamic messages without adding a lifetime parameter.
3. **Prefer `Arc::make_mut` Over `Cow` for Shared Multi-Owner CoW State**:
   Reserve `std::borrow::Cow` for single-owner borrowed-or-owned values.

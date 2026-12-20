# Research Supplement: Rust C-String Literals (`c"..."` and `cr"..."`, RFC 3348)

- **Batch**: `21513-b275`
- **Track / Cells**: Track D (`D364`-`D366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Overview and Stabilization

Stabilized in **Rust 1.77.0** (RFC 3348, tracking issue `rust-lang/rust#105723`, stabilization PR `#117472`, available in **Rust 2021** and later editions), C-string literals provide first-class syntax for NUL-terminated static C strings without runtime allocation, `unsafe` pointer casts, or manual trailing `\0` bytes.

- **Syntax**: `c"hello"` (cooked C-string literal) and `cr"hello"` / `cr#"..."#` (raw C-string literal).
- **Type**: `&'static core::ffi::CStr`.
- **Availability**: Works in `no_std` environments because `core::ffi::CStr` lives in `core`.

## 2. Lexical and Compile-Time Validation Rules

| Property                | Behavior                                                                                                                                                                    |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Trailing NUL terminator | Automatically appended by the compiler; never written manually.                                                                                                             |
| Interior NUL bytes      | Compile-time error (`\0`, `\x00`, `\u{0}`, or literal NUL inside `c"..."`/`cr"..."` is rejected).                                                                           |
| Non-UTF-8 byte escapes  | Hex byte escapes (`\x80` through `\xff`) are permitted in cooked `c"..."` literals, enabling arbitrary non-NUL byte sequences alongside Unicode text.                       |
| Raw form (`cr"..."`)    | Disables escape processing while still appending the trailing NUL and rejecting interior NUL bytes.                                                                         |
| Edition Gate            | Requires Rust 2021+ because `c"..."` was reserved as a guarded prefix in Edition 2021; Edition 2015/2018 macro tokenization could treat `c` and `"..."` as separate tokens. |

## 3. FFI Ergonomics and `c_char` Portability

Before Rust 1.77, constructing a `&'static CStr` from a literal required either:

1. `CStr::from_bytes_with_nul(b"foo\0").unwrap()` (error-prone manual NUL management and runtime/const unwrap boilerplate), or
2. `CStr::from_bytes_with_nul_unchecked(b"foo\0")` (`unsafe` code whose soundness depended on manual inspection for interior NULs).

With `c"foo"`, `.as_ptr()` directly yields `*const core::ffi::c_char`, abstracting over platform differences where C `char` is signed (`i8` on x86_64 Linux) versus unsigned (`u8` on aarch64 Linux).

## 4. Macro and Ecosystem Considerations

- Procedural macros inspecting token streams receive `c"..."` literals as `proc_macro::Literal` tokens (with dedicated `Literal::c_string` support added alongside stabilization).
- Codebases migrating from `cstr!` helper macros or `b"...\0"` byte-string patterns in `developing-today/code` can replace them with `c"..."` directly wherever MSRV >= 1.77 and Edition >= 2021.

## 5. Primary Sources

- [The Rust Edition Guide: C-string literals (Rust 2021)](https://doc.rust-lang.org/edition-guide/rust-2021/c-string-literals.html)
- [The Rust Reference: Tokens (C string literals)](https://doc.rust-lang.org/reference/tokens.html)
- [rust-lang/rust#105723: Tracking Issue for c"..." string literals (RFC 3348)](https://github.com/rust-lang/rust/issues/105723)

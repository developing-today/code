# Research Supplement: Rust Literal Expressions (D547-D549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track D (`D547-D549`)
- **Primary Source**: [Literal expressions - The Rust Reference](https://doc.rust-lang.org/reference/expressions/literal-expr.html)

## Overview

In Rust, a literal expression is a form of constant expression (`expr.literal.const-expr`) evaluated primarily at compile time. Any lexical literal token -- character, string, byte, byte string, C string, integer, or floating-point -- as well as the boolean keywords `true` and `false` constitutes a literal expression (`expr.literal.literal-token`).

## Key Rules and Type Semantics

1. **Character Literals (`CHAR_LITERAL`)**:
   - Have primitive type `char` (`expr.literal.char.type`) and must not carry a type suffix (`expr.literal.char.no-suffix`).
   - Evaluate to the Unicode scalar value derived from the literal content and escape sequences (such as `\x52` or `\u{00E6}`).
2. **String Literals (`STRING_LITERAL` and `RAW_STRING_LITERAL`)**:
   - Have type `&'static str` (`expr.literal.string.type`) with no suffix permitted (`expr.literal.string.no-suffix`).
   - Literal content spans the characters between the opening and closing `U+0022` (`"`) delimiters after escape processing (or verbatim for raw strings).
3. **Byte and Byte String Literals**:
   - A `BYTE_LITERAL` has primitive type `u8` with no suffix and represents a single character whose Unicode scalar value fits within `u8`.
   - A `BYTE_STRING_LITERAL` or `RAW_BYTE_STRING_LITERAL` has type `&'static [u8; N]` (`expr.literal.byte-string.type`), where `N` is the number of represented bytes, with no suffix allowed.
4. **C String Literals (`C_STRING_LITERAL` and `RAW_C_STRING_LITERAL`)**:
   - Have type `&'static core::ffi::CStr` (`expr.literal.c-string.type`), providing compile-time NUL-terminated byte sequences without runtime allocation.
5. **Integer Literal Inference and Radix Selection**:
   - Unsuffixed integer literals acquire their concrete integer type from surrounding type inference (`expr.literal.int.infer`) when uniquely determined by context.
   - Radix is determined by the first two characters (`expr.literal.int.radix`): `0b` (base 2), `0o` (base 8), `0x` (base 16), or base 10 otherwise.

## Relevance to `developing-today/code`

- **Canonical Wire Codecs (`pkgs/id`)**: Byte string literals (`&'static [u8; N]`) and explicit `0x`/`0b` radix integer literals make canonical varint boundary vectors, magic headers, and tag bitmasks self-documenting and zero-cost at compile time.
- **Static FFI and Protocol Constants**: `core::ffi::CStr` literals (`c"..."`) eliminate unchecked interior-NUL assumptions when interfacing with C/POSIX libraries or system probes, while compile-time literal evaluation guarantees constant folding without heap allocation.
- **Strict Type Discipline**: Avoiding ambiguous unsuffixed integer literals in public APIs and test fixtures prevents silent fallback inference drift across 32-bit and 64-bit targets.

## References

- The Rust Reference, "Literal expressions": https://doc.rust-lang.org/reference/expressions/literal-expr.html

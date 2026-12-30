# Research Supplement: Rust Boolean Type (`bool`)

- **Batch / Cell**: `21513-b505` / Track D (`D670-D672`)
- **Primary Reference**: The Rust Reference -- Boolean type (`https://doc.rust-lang.org/reference/types/boolean.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Representation and Layout Guarantees

The Rust `bool` primitive represents a logical truth value with exactly two valid inhabitants: `false` and `true`.

- **Size and alignment**: `size_of::<bool>() == 1` and `align_of::<bool>() == 1` on all Rust targets.
- **Bit representation**: `false` has the exact byte bit pattern `0x00` (`0u8`), and `true` has the exact byte bit pattern `0x01` (`1u8`).
- **C FFI compatibility**: `bool` is ABI-compatible with C99 `_Bool` / C23 `bool` and C++ `bool` on standard targets (which also occupy 1 byte with `0`/`1` values), though foreign callers MUST uphold the `0x00`/`0x01` invariant before passing values into Rust.

## 2. Strict Validity Invariant and Undefined Behavior

- Every byte pattern in `0x02..=0xFF` is **invalid** for `bool`.
- Producing a `bool` with any bit pattern other than `0x00` or `0x01` (via `std::mem::transmute`, `ptr::read` from uninitialized or arbitrary bytes, or reading an unvalidated C `int`/byte across FFI) is immediate **Undefined Behavior (UB)**, even if the value is never branched on.
- LLVM relies on `range(i8 0, 2)` metadata for `bool` loads and arguments; invalid bit patterns break branch lowering, bitwise negation (`xor 1`), and enum discriminant optimizations.

## 3. Niche Optimization

Because `bool` uses only 2 of the 256 possible 8-bit patterns, it provides **254 niche values**:

- `size_of::<Option<bool>>() == 1` (`None` is encoded as `0x02`).
- Small enums carrying a `bool` payload (or `Result<bool, UnitError>`) pack their discriminant into the remaining byte values with zero size overhead.

## 4. Conversions and Operators

- **To integer**: `b as u8` (or any integer type) is well-defined and yields `0` for `false` and `1` for `true`.
- **From integer**: Rust intentionally forbids `x as bool`; callers must write explicit predicates (`x != 0`) so truthiness conversions are explicit and safe.
- **Logical vs bitwise operators**: `&&` and `||` short-circuit; `&`, `|`, and `^` evaluate both operands without short-circuiting; `!` performs logical negation (`!true == false`).

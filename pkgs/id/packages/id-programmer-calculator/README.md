# id-programmer-calculator

Zero-dependency pure Roc 32-bit programmer calculator and radix engine.

`package.roc` exports three modules: `Word32`, `Radix`, and `WordExpr`.

## Modules

### `Word32` (`Word32.roc`)

32-bit word bitwise, shift, rotate, bit-counting, and signed/unsigned conversion operations.

- **Nominal types**:
  - `Operation := [And, Or, Xor, Add, Subtract].{}`
  - `Shift := [Left, LogicalRight].{}`
  - `Failure := [ShiftOutOfRange(U64), UnsignedOutOfRange, SignedOutOfRange].{}`
- **Functions**:
  - `apply : Operation, U32, U32 -> U32`
  - `multiply : U32, U32 -> U32` — Widens factors and retains the low 32 product bits.
  - `swap_bytes : U32 -> U32` — Reverses all four byte lanes independently of host endianness.
  - `invert : U32 -> U32`
  - `shift : Shift, U32, U64 -> Try(U32, Failure)`
  - `rotate : Shift, U32, U64 -> U32` — Wraps shift count modulo 32.
  - `arithmetic_right : U32, U64 -> Try(U32, Failure)` — Right shift preserving the high sign bit.
  - `count_ones : U32 -> U32`
  - `count_zeros : U32 -> U32`
  - `leading_zeros : U32 -> U32`
  - `trailing_zeros : U32 -> U32`
  - `test_bit : U32, U64 -> Try(Bool, Failure)` — `index` in `0..31`.
  - `set_bit : U32, U64, Bool -> Try(U32, Failure)` — `index` in `0..31`.
  - `from_unsigned : U64 -> Try(U32, Failure)`
  - `signed_value : U32 -> I64` — Interprets bits as signed two's complement.
  - `from_signed : I64 -> Try(U32, Failure)`

### `Radix` (`Radix.roc`)

ASCII-only 32-bit integer parser and canonical lowercase formatter across binary, octal, decimal, and hexadecimal bases.

- **Nominal types**:
  - `Base := [Binary, Octal, Decimal, Hexadecimal].{}`
  - `Failure := [Empty, WrongPrefix, BadSeparator(U64), InvalidDigit(U64), TooLong, Overflow].{}`
- **Functions**:
  - `parse : Base, Str -> Try(U32, Failure)` — Accepts optional matching prefixes and underscores between digits; error offsets are 1-based UTF-8 byte positions.
  - `format : Base, U32 -> Str` — Canonical lowercase, unpadded, ungrouped, unprefixed output.

### `WordExpr` (`WordExpr.roc`)

Bounded single-operation calculator expression evaluator (max 256 UTF-8 bytes, ASCII-space-delimited tokens; words parsed in the selected `Radix.Base`, shift/rotate counts parsed in decimal).

- **Nominal types**:
  - `Result := { word : U32, rendered : Str, signed : I64 }.{}`
  - `Failure := [TooLong, InvalidShape, UnsupportedOperator, BadWord({ operand : U64, reason : Radix.Failure }), BadShiftCount(Radix.Failure), ShiftRejected(Word32.Failure)].{}`
- **Functions**:
  - `evaluate : Radix.Base, Str -> Try(Result, Failure)`
- **Supported tokens**:
  - Unary (2 tokens): `"~"`, `"popcnt"`, `"bswap"`
  - Binary (3 tokens): `"+"`, `"-"`, `"*"`, `"&"`, `"|"`, `"^"`, `"<<"`, `">>"`, `"rol"`, `"ror"`, `"sar"`

## Verification

Consumer tests live under `tests/` (`Consumer.roc`, `RadixConsumer.roc`, `WordExprConsumer.roc`, `package.roc`).

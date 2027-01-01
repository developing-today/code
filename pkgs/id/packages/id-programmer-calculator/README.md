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
  - `toggle_bit : U32, U64 -> Try(U32, Failure)` — Flips bit `index` in `0..31`.
  - `is_power_of_two : U32 -> Bool`
  - `get_byte : U32, U64 -> Try(U8, Failure)` — Extracts little-endian byte lane `0..3`.
  - `low_half : U32 -> U32` — Returns the low 16 bits (`word & 0xFFFF`).
  - `high_half : U32 -> U32` — Returns the high 16 bits shifted right by 16.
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
  - `radix_value : Base -> U64` — Numeric base (`2`, `8`, `10`, or `16`).
  - `prefix : Base -> Str` — Canonical base prefix (`"0b"`, `"0o"`, `""`, or `"0x"`).
  - `format_prefixed : Base, U32 -> Str` — Formats with the canonical base prefix.
  - `format_padded : Base, U32, U64 -> Str` — Left-pads with `'0'` to at least the requested digit width.

### `WordExpr` (`WordExpr.roc`)

Bounded single-operation calculator expression evaluator (max 256 UTF-8 bytes, ASCII-space-delimited tokens; words parsed in the selected `Radix.Base`, shift/rotate counts parsed in decimal).

- **Nominal types**:
  - `Result := { word : U32, rendered : Str, signed : I64 }.{}`
  - `Failure := [TooLong, InvalidShape, UnsupportedOperator, BadWord({ operand : U64, reason : Radix.Failure }), BadShiftCount(Radix.Failure), ShiftRejected(Word32.Failure)].{}`
- **Functions**:
  - `evaluate : Radix.Base, Str -> Try(Result, Failure)`
  - `is_unary_operator : Str -> Bool`
  - `is_binary_operator : Str -> Bool`
- **Supported tokens**:
  - Unary (2 tokens): `"~"`, `"popcnt"`, `"bswap"`
  - Binary (3 tokens): `"+"`, `"-"`, `"*"`, `"&"`, `"|"`, `"^"`, `"<<"`, `">>"`, `"rol"`, `"ror"`, `"sar"`

## Verification

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-programmer-calculator/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-programmer-calculator/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-programmer-calculator/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-programmer-calculator/tests/package.roc
```

- [package.roc](package.roc) exports `[Word32, Radix, WordExpr]` with `118` inline `expect` assertions (`43` in [Radix.roc](Radix.roc), `39` in [Word32.roc](Word32.roc), and `36` in [WordExpr.roc](WordExpr.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `bits` alias and runs [tests/Consumer.roc](tests/Consumer.roc) (`13` `expect`s), [tests/RadixConsumer.roc](tests/RadixConsumer.roc) (`1` `expect`), and [tests/WordExprConsumer.roc](tests/WordExprConsumer.roc) (`18` `expect`s) — `32` consumer `expect` assertions (`150` total across package and consumer tests).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Word32, Radix, WordExpr] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` packages are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.

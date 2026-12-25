# RFC 1982: Serial Number Arithmetic (Modulo Wraparound, Addition, and Partial Order)

- **Track / Cells**: Track E (`E421`-`E423`)
- **Batch**: `21513-b318` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/rfc/rfc1982.html>
- **Companion Reference**: <https://www.rfc-editor.org/info/rfc9187/>

## 1. Finite Sequence Space

RFC 1982 (R. Elz and R. Bush, August 1996) formalizes wrap-around arithmetic over a finite unsigned integer space `[0, 2^SERIAL_BITS - 1]` -- used across DNS `SOA` serial numbers (`SERIAL_BITS = 32`), RRSIG timestamps, SCTP Transmission Sequence Numbers (RFC 4960), and iSCSI `CmdSN` (RFC 7143):

- **Unsigned domain**: Every serial number `s` satisfies `0 <= s < 2^SERIAL_BITS`.
- **No subtraction**: RFC 1982 deliberately defines only **addition** (of a bounded positive integer) and **comparison** (`==`, `<`, `>`), not arbitrary subtraction.

## 2. Bounded Addition

A serial number `s` may only be incremented by a positive integer `n` in the range `[0, 2^(SERIAL_BITS - 1) - 1]`:

- **Formula**: `s' = (s + n) mod 2^SERIAL_BITS`.
- **Half-space bound**: Adding `n >= 2^(SERIAL_BITS - 1)` is undefined because the resulting serial would appear older than (or antipodal to) `s`. For 32-bit DNS `SOA` serials, the maximum valid single-step increment is `2^31 - 1` (`2,147,483,647`).

## 3. Comparison and Antipodal Undefined Pairs

Given two serial numbers `i1` and `i2` in `[0, 2^SERIAL_BITS - 1]`:

1. **Equality**: `i1 == i2` if and only if they have the same integer value.
2. **Less-than (`i1 < i2`)**: Holds if and only if `i1 != i2` and either:
   - `(i1 < i2) and (i2 - i1 < 2^(SERIAL_BITS - 1))`, or
   - `(i1 > i2) and (i1 - i2 > 2^(SERIAL_BITS - 1))`.
3. **Greater-than (`i1 > i2`)**: Holds if and only if `i1 != i2` and either:
   - `(i1 < i2) and (i2 - i1 > 2^(SERIAL_BITS - 1))`, or
   - `(i1 > i2) and (i1 - i2 < 2^(SERIAL_BITS - 1))`.
4. **Undefined antipodal pairs**: When `|i1 - i2| == 2^(SERIAL_BITS - 1)` (for example, `0` and `2^31` in 32-bit arithmetic), neither `i1 < i2` nor `i1 > i2` holds -- the comparison is **undefined**.
5. **Non-transitivity**: Because the space wraps in a circle, `<` is NOT globally transitive (for example, in 8-bit space `0 < 100`, `100 < 200`, and `200 < 0`).

## 4. Relevance to Spec-Gen and Protocol Verification

Protocol state machines and property-based tests relying on RFC 1982 should verify:

- Exact wrap-around boundary cases (`2^32 - 1` -> `0`, `0` vs. `2^31 - 1`, `0` vs. `2^31 + 1`).
- Explicit handling (never panicking or assuming total order) of the antipodal undefined case `|i1 - i2| == 2^(SERIAL_BITS - 1)`.
- Avoiding naive signed-difference subtraction (`(int32_t)(a - b) < 0`) without checking the `INT32_MIN` antipodal edge case.

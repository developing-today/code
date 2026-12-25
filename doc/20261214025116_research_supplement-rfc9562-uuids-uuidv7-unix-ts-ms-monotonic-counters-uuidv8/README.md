# Research Supplement: RFC 9562 -- UUIDv6, UUIDv7, UUIDv8 & Monotonic Counter Methods

- **Batch**: `21513-b138` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C181`-`C183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the time-ordered UUID formats (`UUIDv6`, `UUIDv7`), custom-layout `UUIDv8`, `Max UUID`, and single-node batch monotonicity methods from [RFC 9562: Universally Unique IDentifiers (UUIDs)](https://www.rfc-editor.org/info/rfc9562/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Epoch Selection & UUIDv7 Bit Layout

- **Epoch Separation**: `UUIDv1` and `UUIDv6` use a Gregorian Epoch timestamp, whereas `UUIDv7` uses a **Unix Epoch** timestamp. If an application requires a different timestamp source or custom epoch, RFC 9562 specifies that **`UUIDv8` MUST be used**.
- **UUIDv7 128-Bit Structure**:
  - `unix_ts_ms` (48 bits): big-endian unsigned Unix epoch millisecond timestamp.
  - `ver` (4 bits): fixed `0111` (version 7).
  - `rand_a` (12 bits): pseudo-random data or sub-millisecond/counter bits.
  - `var` (2 bits): fixed `10` (RFC 9562 variant).
  - `rand_b` (62 bits): additional pseudo-random data (or monotonic counter overflow bits).
- **Sentinel Values**: Alongside the all-zeros `Nil UUID`, RFC 9562 standardizes the all-ones **`Max UUID`** (`ffffffff-ffff-ffff-ffff-ffffffffffff`) as a sentinel upper bound.

### 2.2 Batch Monotonicity Within a Single Timestamp Tick

- **Method 1 -- Fixed Bit-Length Dedicated Counter**: Allocates a fixed-width counter **immediately after** the embedded timestamp (using `rand_a`, or its leftmost bits, optionally spilling into the most significant leftmost bits of `rand_b`) that increments for each UUID generated within the same millisecond tick, while filling trailing `rand_b` bits with fresh random data for unguessability.
- **Method 2 -- Monotonic Random**: Treats `rand_b` as a randomly seeded counter incremented in its least significant position by a random positive integer (> 0) for each UUID on the same timestamp tick (avoiding `+1` increments when unguessability is desired).
- **Stable-Store State**: Persisting last-known timestamp/counter state reduces duplicate probability across restarts; without stable store, implementations fall back to treating each startup as a fresh batch.

## 3. Architecture & Operational Guardrails

| Hazard                                                          | Root Cause                                                                                     | Guardrail                                                                                                        |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Out-of-order B-tree inserts during high-throughput batch writes | Generating multiple UUIDv7 values in the same millisecond with purely random `rand_a`/`rand_b` | Implement RFC 9562 Method 1 (dedicated counter in `rand_a`) or Method 2 (monotonic random increment in `rand_b`) |
| Predictable ID enumeration in public URLs                       | Using `+1` increments without trailing random bits in Method 2                                 | Keep trailing cryptographic randomness in `rand_b` (Method 1) or use random positive increments (Method 2)       |
| Spec-breaking custom epochs encoded as version 7                | Stuffing a custom epoch or logical clock into a `UUIDv7` `unix_ts_ms` field                    | Use `UUIDv8` (`ver = 1000`) whenever a custom epoch or non-Unix timestamp source is required                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9562: Universally Unique IDentifiers (UUIDs) -- RFC Editor](https://www.rfc-editor.org/info/rfc9562/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Predictable ID enumeration in public URLs | Using `+1` increments without trailing random bits in Method 2 | Keep trailing cryptographic randomness in `rand_b` (Method 1) or use random positive increments (Method 2) |
  | Spec-breaking custom epochs encoded as version 7 | Stuffing a custom epoch or logical clock into a `UUIDv7` `unix_ts_ms` field | Use `UUIDv8` (`ver = 1000`) whenever a custom epoch or non-Unix timestamp source is required |

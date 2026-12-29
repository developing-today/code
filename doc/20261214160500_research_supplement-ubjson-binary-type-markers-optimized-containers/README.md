# Research Supplement: Universal Binary JSON (UBJSON) -- Type Markers & Optimized Containers

- **Batch**: `21513-b165` (`code-producer-seat`)
- **Track / Cells**: Track C (`C217`-`C219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Universal Binary JSON (UBJSON) Specification](https://ubjson.org/), [Value Types](https://ubjson.org/type-reference/value-types/), and [Container Types](https://ubjson.org/type-reference/container-types/) (Apache 2.0; MIME type `application/ubjson`, file extension `.ubj`), detailing its single-construct framing grammar, primitive value markers, and optimized container encoding.

## 2. Core Framing Grammar & Value Type Markers (`C217`)

- **Single uniform construct**: Every UBJSON value follows `[type, 1-byte ASCII char]([integer numeric length])([data])`, preserving human-inspectable 1-byte ASCII markers while eliminating JSON text-parsing overhead.
- **Scalar & special markers**:
  - `Z`: Null (valueless marker).
  - `N`: No-op (valueless marker ignored inside arrays, useful for streaming heartbeats or padding).
  - `T` / `F`: Boolean true and false (valueless markers).
  - `C`: Single-byte UTF-8 character (`0` to `127`).
  - `S`: UTF-8 string preceded by an integer byte-length prefix.

## 3. Big-Endian Numeric & High-Precision Types (`C218`)

- **Fixed-width big-endian integers**: UBJSON encodes signed and unsigned integers in network byte order (`int8`, `uint8`, `int16`, `int32`, `int64`), allowing encoders to pick the smallest exact integer width per value.
- **Floating-point & arbitrary-precision numbers**: IEEE 754 `float32` and `float64` represent binary floats directly, while the `H` marker encodes high-precision numbers as length-prefixed numeric strings to avoid IEEE 754 rounding loss when exact decimal or arbitrary-precision representation is required.

## 4. Standard vs Optimized Containers (`C219`)

- **Delimited containers**: Arrays (`[` ... `]`) and objects (`{` ... `}`) work like JSON by default, allowing heterogeneous elements without upfront length knowledge.
- **Optimized Format (counted & strongly-typed)**: Both arrays and objects support an optional Optimized Format specifying an element count and/or a uniform element type marker up front. Omitting per-element type tags and closing delimiters yields payloads roughly 30% smaller than compacted JSON on average without external compression and enables pre-allocated, tighter parser loops.

## 5. Actionable Engineering Takeaways

1. **Use Optimized Format for homogeneous numeric arrays**: Specifying both type and count up front turns UBJSON arrays into compact, contiguous big-endian buffers with minimal parsing overhead.
2. **Preserve decimal exactness with `H`**: Use the high-precision `H` type rather than `float64` for financial or arbitrary-precision decimal fields during JSON-to-UBJSON transcoding.
3. **Handle `N` (no-op) markers in decoders**: Ensure streaming array decoders skip `N` markers rather than treating them as unexpected values or incrementing logical element counts incorrectly.

## 6. References

- [Universal Binary JSON (UBJSON) Specification](https://ubjson.org/)
- [UBJSON Value Types](https://ubjson.org/type-reference/value-types/)
- [UBJSON Container Types](https://ubjson.org/type-reference/container-types/)

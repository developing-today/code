# Research Supplement: Protocol Buffers ProtoJSON -- Canonical Mapping & Well-Known Type Rules

- **Batch**: `21513-b181` (`code-producer-seat`)
- **Track / Cells**: Track C (`C238`-`C240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Protocol Buffers Documentation: ProtoJSON Format](https://protobuf.dev/programming-guides/json/) and the [`google.protobuf` Well-Known Types Reference](https://buf.build/protocolbuffers/wellknowntypes/docs/main%3Agoogle.protobuf), covering field naming, 64-bit integer quoting, special `google.protobuf.*` encodings, and wire-compatibility edge cases.

## 2. Field Naming, 64-Bit Integers & Enum Rules (`C238`)

- **Dual field-name acceptance**: ProtoJSON serializers emit `lowerCamelCase` field names by default, while conformant parsers MUST accept both `lowerCamelCase` and the original proto `snake_case` field name.
- **64-bit integers quoted as strings**: `int64`, `uint64`, `sint64`, `fixed64`, and `sfixed64` are serialized as JSON strings by default (following RFC 8259 guidance to avoid precision loss beyond `2^53` in IEEE 754 double-precision JSON parsers such as JavaScript), whereas 32-bit integers are emitted unquoted. Conformant parsers accept quoted or unquoted forms for all integer types, though non-conformant clients may fail on unquoted 64-bit or quoted 32-bit integers.
- **Enums and booleans**: Unlike the binary wire format, `bool` is NOT compatible with integers in ProtoJSON. Enums serialize as their string symbol name by default (with an optional serializer flag to emit numeric values).

## 3. Well-Known Types (`google.protobuf.*`) Special Encodings (`C239`)

- **Package boundary**: Only types in `google.protobuf` receive special ProtoJSON handling; types in other packages (such as `google.type`) serialize as standard JSON objects.
- **`Timestamp` & `Duration`**:
  - `google.protobuf.Timestamp`: encoded as an RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SS[.frac]Z`, range `0001-01-01T00:00:00Z` to `9999-12-31T23:59:59.999999999Z`); parsers accept UTC or timezone offsets.
  - `google.protobuf.Duration`: encoded as a string with 0, 3, 6, or 9 fractional digits plus `"s"` (e.g., `"1s"`, `"1.000340012s"`).
- **`google.protobuf.Any`**: Regular messages include `"@type": "<type_url>"` alongside their normal JSON fields; special-cased well-known types wrap their canonical value under `"value"` (e.g., `{"@type": "type.googleapis.com/google.protobuf.Duration", "value": "3.1s"}`), whereas `google.protobuf.Empty` has no special mapping and serializes as `{"@type": "type.googleapis.com/google.protobuf.Empty"}`.

## 4. Non-Round-Trippable & Interoperability Edge Cases (`C240`)

- **`google.protobuf.Value` floating-point limits**: Because standard JSON numbers cannot represent `Infinity`, `-Infinity`, or `NaN`, a `google.protobuf.Value` carrying those doubles cannot round-trip through ProtoJSON.
- **Type-URL resolution for `Any`**: The `@type` URL must contain at least one `/` with the canonical fully qualified message name (no leading `.`) as the final path segment; services typically pre-register all expected message types in their binary.

## 5. Actionable Engineering Takeaways

1. **Always use official ProtoJSON serializers/parsers rather than generic JSON mappers**: Generic mappers routinely miss `int64` string quoting, `Duration`/`Timestamp` formatting, and `Any` `@type` wrapping.
2. **Avoid widening `int32` to `int64` across non-conformant JSON clients without testing**: Even though conformant ProtoJSON parsers accept both quoted and unquoted integers, third-party JSON consumers often reject the quote change.
3. **Reject `NaN`/`Infinity` before packing into `google.protobuf.Value`**: Prevents serialization failures when transcoding gRPC responses to JSON.

## 6. References

- [Protocol Buffers Documentation: ProtoJSON Format](https://protobuf.dev/programming-guides/json/)
- [Buf.Build: `google.protobuf` Well-Known Types Reference](https://buf.build/protocolbuffers/wellknowntypes/docs/main%3Agoogle.protobuf)

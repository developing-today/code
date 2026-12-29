# RFC 8927: JSON Type Definition (JTD) Eight-Form Grammar and Codegen Constraints

- **Batch**: `21513-b208` (Track C, items `C274`-`C276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [IETF RFC 8927 -- JSON Type Definition](https://www.rfc-editor.org/info/rfc8927/)

## 1. Mutually Exclusive Eight-Form Grammar (`C274`)

RFC 8927 (Experimental, November 2020) specifies JSON Type Definition (JTD) as a deliberately constrained schema language designed for deterministic cross-language code generation, compiled serializers/parsers, and simple validator implementations. Every valid JTD schema is a JSON object belonging to exactly one of eight mutually exclusive forms:

| Form            | Structural Role                                                                                                                   |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `empty`         | Matches any JSON value (may still carry `nullable` and `metadata`).                                                               |
| `ref`           | References a named schema in the root schema's `definitions` map.                                                                 |
| `type`          | Primitive scalar (`boolean`, `string`, `timestamp`, `float32`, `float64`, `int8`, `uint8`, `int16`, `uint16`, `int32`, `uint32`). |
| `enum`          | Closed set of string literals.                                                                                                    |
| `elements`      | Homogeneous JSON array whose items match a single subschema.                                                                      |
| `properties`    | Struct/record object with `properties`, `optionalProperties`, and optional `additionalProperties`.                                |
| `values`        | Homogeneous dictionary/map from string keys to values matching a single subschema.                                                |
| `discriminator` | Tagged union keyed by a string discriminator property with a `mapping` table of object schemas.                                   |

- All eight forms share two optional common members: `nullable` (boolean) and `metadata` (JSON object for non-semantic annotations).
- Because forms are mutually exclusive, a single schema object cannot mix keywords from two different forms (for example, combining `type` and `properties`).

## 2. Root-Level `definitions` and `ref` Resolution (`C275`)

- `definitions` is permitted **only** on the root schema (`root-schema` CDDL rule) and is prohibited on nested subschemas.
- For any schema of the `ref` form with `"ref": R`, the enclosing root schema MUST contain a `definitions` member that defines key `R`. Unresolved references or nested `definitions` blocks make the schema structurally invalid.
- Built-in integer types intentionally stop at 32-bit (`int8`/`uint8`/`int16`/`uint16`/`int32`/`uint32`) alongside `float32` and `float64`, aligning cleanly with IEEE-754 double-precision JSON number interoperability across JavaScript and statically typed languages.

## 3. Discriminator Mapping Invariants (`C276`)

RFC 8927 enforces strict structural rules on `discriminator` schemas so tagged unions map unambiguously to algebraic data types (`std::variant`, Rust `enum`, TypeScript discriminated unions):

- Each member schema `S` inside `mapping` MUST be of the `properties` form.
- No member schema `S` inside `mapping` may set `"nullable": true` -- nullability is permitted only on the enclosing `discriminator` schema itself.
- Neither `properties` nor `optionalProperties` inside any `mapping` branch may re-declare a member with the same name as the `discriminator` tag field, preventing contradictory types on the tag key.

## 4. Verification Checklist for Schema Pipelines

- Validate JTD schemas against the RFC 8927 CDDL meta-schema before running codegen so mixed-form objects or nested `definitions` fail fast.
- Reject `discriminator` mappings where any variant declares `"nullable": true` or shadows the discriminator tag field.
  | Form | Structural Role |
  | --- | --- |
  | `empty` | Matches any JSON value (may still carry `nullable` and `metadata`). |
  | `ref` | References a named schema in the root schema's `definitions` map. |
  | `type` | Primitive scalar (`boolean`, `string`, `timestamp`, `float32`, `float64`, `int8`, `uint8`, `int16`, `uint16`, `int32`, `uint32`). |
  | `enum` | Closed set of string literals. |
  | `elements` | Homogeneous JSON array whose items match a single subschema. |
  | `properties` | Struct/record object with `properties`, `optionalProperties`, and optional `additionalProperties`. |
  | `values` | Homogeneous dictionary/map from string keys to values matching a single subschema. |
  | `discriminator` | Tagged union keyed by a string discriminator property with a `mapping` table of object schemas. |

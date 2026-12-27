# RFC 9880: Semantic Definition Format (SDF) for Data and Interactions of Things

- **Identifier:** RFC 9880
- **Status:** Proposed Standard
- **Published:** January 2026
- **Working Group / Area:** ASDF WG / ART Area
- **Authors:** M. Koster (Ed.), C. Bormann (Ed.), A. Keranen
- **DOI:** `10.17487/RFC9880`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9880/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9880 specifies the Semantic Definition Format (SDF), a JSON-based format for creating and maintaining data and interaction models of Things (physical and logical IoT devices). SDF provides a common information model for describing properties, actions, events, and reusable data types so diverse ecosystems (such as OCF, OMA LwM2M, Zigbee, Bluetooth, and W3C WoT) can share and translate Thing definitions without coupling them to a single wire protocol or serialization.

## 2. Document Structure and Blocks

An SDF document is a single JSON object (UTF-8, RFC 8259) serialized under media type `application/sdf+json` (file extension `.sdf.json`). It consists of three top-level blocks:

1. **Information Block (`info`)**: Optional metadata describing the specification itself (`title`, `description`, `version`, `copyright`, `license`, `features`).
2. **Namespace Block (`namespace` and `defaultNamespace`)**: Optional map from short prefix strings to `https://` base URIs and an optional default prefix applied to local references.
3. **Definition Block**: Top-level declarations grouped under Class Name Keywords that define reusable objects, things, interactions, and data types.

## 3. Class Name Keywords (Information Model)

SDF defines six core Class Name Keywords:

| Keyword       | Role                                                                                       | Default Qualities / Containment                                    |
| ------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| `sdfThing`    | Compositional container grouping `sdfThing` and `sdfObject` instances and shared `sdfData` | Represents a physical or logical device                            |
| `sdfObject`   | Reusable set of `sdfProperty`, `sdfAction`, `sdfEvent`, and `sdfData` definitions          | Fundamental reusable capability unit                               |
| `sdfProperty` | State variable of a Thing/Object                                                           | Defaults: `readable: true`, `writable: true`, `observable: true`   |
| `sdfAction`   | Callable interaction that may change state or trigger behavior                             | Carries optional `sdfInputData` and `sdfOutputData`                |
| `sdfEvent`    | Asynchronous occurrence signaled by a Thing/Object                                         | Carries optional `sdfOutputData`                                   |
| `sdfData`     | Reusable data type definition                                                              | Referenced by properties, action inputs/outputs, and event outputs |

## 4. Naming, Global Identifiers, and Composition

- **Global Names (CURIE + JSON Pointer):** Every declaration is globally addressable via a namespace `https://` URI combined with a JSON Pointer fragment (RFC 6901) identifying its path in the SDF document. Prefixed references use Compact URI (CURIE) notation (`<prefix>:#/<json-pointer>`).
- **Given Name Restrictions:** Given Names containing a colon (`:`) are reserved for future extension and MUST NOT be used.
- **Qualified Quality Names:** Extension qualities use `<prefix>:<name>` matching the grammar `[a-z][a-z0-9]*:[a-z$][A-Za-z$0-9]*`.
- **Composition via `sdfRef`:** A declaration may reference another definition using `sdfRef`. Resolution applies RFC 7396 JSON Merge Patch semantics: the referenced target is merged with local overrides in the referencing object (with `null` deleting inherited qualities).
- **Mandatory Members via `sdfRequired`:** Lists JSON Pointers or referenceable names (or boolean `true` on a member) indicating declarations that an implementation MUST support.

## 5. Data Qualities and Type Constraints

SDF adopts a constrained subset of JSON Schema-inspired data qualities alongside IoT-specific metadata:

- **Primitive Types (`type`):** `number`, `string`, `boolean`, `integer`, `array`, `object`.
- **Semantic Types (`sdfType`):**
  - `byte-string`: Binary octet sequence represented in JSON as unpadded `base64url` (RFC 4648 Section 5).
  - `unix-time`: POSIX timestamp represented as a JSON number (seconds since 1970-01-01T00:00:00Z).
- **Units (`unit`):** Uses SenML unit names and secondary unit names (RFC 8428, RFC 8798) or a URI containing a colon (`:`), including `urn:ietf:params:unit:...`.
- **Nullability (`nullable`):** Boolean indicating whether `null` is a valid data value; defaults to `true`.
- **Content Format (`contentFormat`):** String identifying a CoAP Content-Format (RFC 9193) for opaque or structured payloads.
- **Choices (`sdfChoice` vs. `enum`):** `sdfChoice` maps named alternatives to full `sdfData` definitions, replacing JSON Schema `enum`/`anyOf` for rich tagged unions. `enum` is retained only as shorthand for arrays of string values and is mutually exclusive with `sdfChoice`.
- **String and Numeric Constraints:** `minLength` and `maxLength` count Unicode scalar values; `pattern` uses ECMA-262 regular expressions constrained to I-Regexp (RFC 9485); `format` supports `date-time`, `date`, `time`, `uri`, `uri-reference`, and `uuid`. Numeric bounds include `minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, and `multipleOf`.

## 6. Normative Formal Grammar and Validation

Appendix A of RFC 9880 provides the normative Concise Data Definition Language (CDDL, RFC 8610) grammar for validating SDF documents. Conformant SDF validators MUST verify:

1. Valid UTF-8 JSON syntax with no duplicate member names at any object level.
2. Absence of colons in Given Names and valid `<prefix>:<name>` syntax for qualified Quality Names.
3. Mutual exclusivity between `sdfChoice` and `enum`.
4. Acyclic `sdfRef` chains that resolve cleanly under RFC 7396 JSON Merge Patch.
5. Valid `sdfType`, `unit`, `format`, and `pattern` values per the IANA registries and RFC 9485.

## 7. Security and Privacy Considerations

- **No Active Execution:** SDF is a declarative JSON format; parsers MUST NOT evaluate embedded code or dereference external `https://` namespace URIs automatically without explicit policy controls (preventing SSRF and untrusted remote fetch attacks).
- **Resource Exhaustion:** Deeply nested `sdfRef` chains or cyclic references can cause CPU/memory exhaustion; resolvers MUST enforce recursion depth limits and detect cycles.
- **Metadata Leakage:** `info` metadata and Thing models can reveal device capabilities, firmware structure, or deployment topology if exposed without access control.

## 8. IANA Registrations

RFC 9880 establishes and updates the following IANA registrations:

- **Media Type:** `application/sdf+json` (file extension `.sdf.json`).
- **CoAP Content-Format:** ID `434` for `application/sdf+json`.
- **URN Sub-Namespace:** `urn:ietf:params:unit` for unit identifiers.
- **SenML Registry Update:** Clarifies that SenML unit names do not contain colons (`:`), reserving colon-bearing strings in SDF `unit` for URIs.
- **Semantic Definition Format (SDF) Registry Group (4 Registries):**
  1. `SDF Quality Names`
  2. `SDF Quality Name Prefixes`
  3. `sdfType Values`
  4. `SDF Feature Names`

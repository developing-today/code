# Research Supplement: RFC 9553 JSContact JSON Representation of Contact Data (C490-C492)

- **Batch**: `21513-b370` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Stepanek & M. Loffredo, _JSContact: A JSON Representation of Contact Data_, RFC 9553 (Proposed Standard, May 2024), https://www.rfc-editor.org/info/rfc9553/
- **Related Update**: _JSContact Version 2.0: A JSON Representation of Contact Data_, RFC 9982 (May 2026), https://www.rfc-editor.org/info/rfc9982/

## 1. Scope and Protocol Motivation

RFC 9553 defines a modern JSON-native data model for contact cards used in address books, directories, and synchronization protocols (such as CardDAV and JMAP for Contacts) as an alternative to vCard (RFC 6350). Unlike jCard, JSContact is not a mechanical 1-to-1 translation of vCard syntax; it structures related fields as typed JSON objects and enforces strict validity rules:

- **I-JSON Baseline**: All JSContact payloads MUST conform to I-JSON (RFC 7493), preventing duplicate member names, invalid Unicode surrogates, and non-interoperable numeric representations.
- **Case Sensitivity**: Unless explicitly overridden by a property definition, all JSON object member names (keys) and string values are case-sensitive.
- **Strict Object Validity**: A JSContact object is invalid if any of its properties is invalid; mandatory properties MUST be present, while optional properties may be omitted.

## 2. Type System (`@type`) and Patching Semantics

JSContact uses an explicit `@type` discriminator to support typed objects and polymorphic unions without schema ambiguity:

| Context                                 | `@type` Requirement                                  |
| --------------------------------------- | ---------------------------------------------------- |
| Property with single type signature `A` | `@type` MAY be set; if omitted, type `A` is implied. |
| Union signature `A                      | B (defaultType: A)`                                  | `@type` MAY be omitted for `A`, MUST be set for `B`. |
| Union without `defaultType`             | `@type` MUST be set for every variant.               |
| Top-level object (root or array member) | `@type` MUST be set (e.g., `"@type": "Card"`).       |

### PatchObject Semantics

JSContact represents partial updates and localized overrides using pointer-keyed patch objects:

- A `null` value for a pointer removes the target property from the patched object (a no-op if the key is not present in the parent).
- A non-`null` value sets (adds or replaces) the target property at that pointer path.

## 3. Card, Group, Relation, and Evolution to Version 2.0

- **Card Object**: Represents a person, organization, company, or group.
- **Group Membership (`members`)**: Typed as `String[Boolean]` (optional). Each key is the `uid` of a member `Card`, and every boolean value MUST be `true`. If `members` is set, the `Card`'s `kind` property MUST be `"group"`.
- **Relations (`relatedTo` / `Relation`)**: A `Relation` object carries `@type: "Relation"` (when set) and `relation: String[Boolean]` (default empty object) whose keys are relation types mapped to `true`; an empty set leaves the relationship undefined.
- **Internationalization**: Designed for multi-script and multi-locale address books, with structured name/address components and localized property overrides.
- **JSContact 2.0 (`RFC 9982`) Note**: In RFC 9553 (v1.0), `Card.uid` was mandatory, which caused friction for protocols like RDAP (RFC 9083) and vCard-to-JSContact conversions (RFC 9555) where source vCards lacked a `UID` and converters had to synthesize ephemeral identifiers. RFC 9982 redefines `uid` as `String (optional)` in JSContact 2.0 and specifies that a `Card` without a `uid` cannot be referenced in `members` or `relatedTo`.

## 4. Engineering Takeaways for Spec-Gen & Structured Data Systems

1. **Require explicit type tags at roots and non-default union branches** while allowing elision on monomorphic fields to balance wire compactness with unambiguous decoding.
2. **Use `Map<Key, true>` sets in JSON schemas** (as in `members` and `relation`) to achieve idempotent set merging under pointer-based patching without array-index conflicts.
3. **Distinguish identity-bearing records from anonymous value cards**: making `uid` optional when cross-card references are absent avoids synthetic non-deterministic IDs during format translation.

- **Primary Source**: R. Stepanek & M. Loffredo, _JSContact: A JSON Representation of Contact Data_, RFC 9553 (Proposed Standard, May 2024), https://www.rfc-editor.org/info/rfc9553/
- **Related Update**: _JSContact Version 2.0: A JSON Representation of Contact Data_, RFC 9982 (May 2026), https://www.rfc-editor.org/info/rfc9982/
  | Context | `@type` Requirement |
  | --- | --- |
  | Union signature `A|B (defaultType: A)` | `@type` MAY be omitted for `A`, MUST be set for `B`. |
  | Union without `defaultType` | `@type` MUST be set for every variant. |
  | Top-level object (root or array member) | `@type` MUST be set (e.g., `"@type": "Card"`). |

# RFC 9982: JSContact Version 2.0 -- A JSON Representation of Contact Data

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** CALEXT / ART
- **Published:** May 2026
- **Author:** R. Stepanek (Fastmail)
- **Updates:** RFC 9555
- **DOI:** 10.17487/RFC9982
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9982/

## 1. Overview and Scope

RFC 9982 defines version `"2.0"` of the JSContact contact data format (originally specified in RFC 9553) and updates the vCard-to-JSContact conversion rules in RFC 9555. The sole structural change from JSContact version `"1.0"` is relaxing the `uid` property on the `Card` object from mandatory to optional.

All other object types, properties, and semantics defined in RFC 9553 remain unchanged in version `"2.0"`. Every valid JSContact `"1.0"` `Card` is also valid under version `"2.0"` with no data migration required.

This specification does not redefine the vCard `UID` property (RFC 6350).

## 2. Normative Protocol Changes (Sections 3-4)

### 2.1 Card `uid` Property Redefinition

In JSContact version `"2.0"`, the `Card.uid` property (RFC 9553 Section 2.1.9) is redefined as:

- **Name:** `uid`
- **Type:** `String` (optional)
- **Previous Definition (v1.0):** `uid: String (mandatory)`

### 2.2 Producer and Consumer Requirements

1. **Creation:** Implementations MUST create JSContact data conforming to version `"2.0"` (or a later version) and set the `Card.version` property accordingly (e.g., `"2.0"`).
2. **Validation / Acceptance:** Implementations MUST NOT reject a JSContact `"2.0"` `Card` solely because the `uid` property is absent, unless:
   - Another protocol or profile explicitly requires `uid` (for example, CardDAV in RFC 6352 or JMAP for Contacts in RFC 9610), or
   - The `Card` declares `version` as `"1.0"`.
3. **Referential Constraints:** A `Card` without a `uid` cannot be referenced by other `Card` objects via `members` (RFC 9553 Section 2.1.6) or `relatedTo` (RFC 9553 Section 2.1.8).

## 3. vCard Conversion Update (Section 5, Updates RFC 9555)

RFC 9982 updates RFC 9555 Section 2.1.1 for converting vCard objects to JSContact:

- **No Synthetic `uid` in v2.0+:** When converting a vCard that lacks a `UID` property (RFC 6350 Section 6.7.6) into JSContact version `"2.0"` or later, implementations **MUST NOT** generate a synthetic `uid` value. Generating ephemeral identifiers during conversion risks breaking cross-card references (`members` and `relatedTo`) across repeated conversions.
- **v1.0 Conversion Discouraged:** Converting a `UID`-less vCard to JSContact `"1.0"` still requires generating a `uid` to satisfy the v1.0 schema; consequently, implementations SHOULD NOT convert vCards to JSContact `"1.0"`.

## 4. Data Model and Validation Matrix

| Field / Rule                   | JSContact v1.0 (RFC 9553) | JSContact v2.0 (RFC 9982)  | Notes                                                         |
| ------------------------------ | ------------------------- | -------------------------- | ------------------------------------------------------------- |
| `Card.version`                 | `"1.0"`                   | `"2.0"`                    | Implementations MUST emit `"2.0"` or later                    |
| `Card.uid`                     | Mandatory `String`        | Optional `String`          | May still be required by CardDAV (RFC 6352) / JMAP (RFC 9610) |
| `members` / `relatedTo` target | Requires `uid`            | Requires `uid`             | Cards without `uid` cannot be referenced                      |
| vCard without `UID` conversion | Must generate `uid`       | MUST NOT generate `uid`    | Updates RFC 9555 Section 2.1.1                                |
| Backward compatibility         | N/A                       | All valid v1.0 Cards valid | No migration needed                                           |

## 5. IANA Considerations (Section 6)

RFC 9982 performs three IANA registry updates:

1. **JSContact Version Registry:** Registers Major Version `2` with Highest Minor Version `0` referencing RFC 9982.
2. **JSContact Properties Registry:** Updates the `uid` property entry to reference RFC 9982 alongside RFC 9553.
3. **vCard Parameters Registry:** Registers the `JSCOMPS` parameter (originally defined in RFC 9555 Section 3.3.1, previously omitted from the IANA registry).

## 6. Security Considerations (Section 7)

RFC 9982 introduces no new security considerations beyond those already documented in RFC 9553 Section 4. Systems enforcing protocol-level identity requirements (such as CardDAV or JMAP stores) must continue to validate `uid` presence at their own protocol boundary rather than relying on the base JSContact v2.0 schema.

## 7. Implementation Checklist

- [ ] Emit `"version": "2.0"` on newly serialized JSContact `Card` objects.
- [ ] Accept `"version": "2.0"` `Card` payloads with or without `uid` in core parsers.
- [ ] Preserve strict `uid` enforcement only when `version == "1.0"` or when required by a higher-layer protocol (CardDAV / JMAP).
- [ ] Reject or flag `members` / `relatedTo` references targeting a `Card` that lacks a `uid`.
- [ ] Update vCard-to-JSContact converters to omit `uid` when the source vCard has no `UID` property and default output to JSContact `"2.0"`.
- [ ] Recognize `JSCOMPS` as a registered vCard parameter during vCard/JSContact round-tripping.

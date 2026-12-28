# RFC 10050: Protocol-Specific Profiles for JSContact

## Metadata

- **Document:** RFC 10050
- **Title:** Protocol-Specific Profiles for JSContact
- **Status:** Proposed Standard (IETF Standards Track, CALEXT Working Group, ART Area)
- **Published:** September 2026
- **DOI:** `10.17487/RFC10050`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10050/
- **Authors:** R. Stepanek (Fastmail), M. Loffredo (IIT-CNR)
- **Key Normative References:** RFC 5234 (ABNF), RFC 6901 (JSON Pointer), RFC 9553 (JSContact), IANA JSContact Registry Group

## 1. Scope and Purpose

Full JSContact (RFC 9553) implementations (e.g., CardDAV, JMAP for Contacts) support the complete contact card model, whereas narrower protocols (such as RDAP or domain-specific directories) often need only a bounded subset of JSContact elements. RFC 10050 defines **JSContact Profiles** -- named, independently versioned subsets of IANA-registered JSContact properties and restrictions -- and establishes the IANA **"JSContact Profiles"** registry so protocol designers and library implementers share a machine-auditable definition of profile compliance.

## 2. Profile Definition Model

A JSContact profile MUST reference only elements registered in the IANA `JSContact` registry group and MAY tighten restrictions, but MUST NOT loosen any RFC 9553 restriction.

- **No In-Band Profile Property:** A JSContact object MAY comply with multiple profiles simultaneously; RFC 10050 deliberately defines NO `"profile"` property on `Card`. Handling valid JSContact data that violates an expected profile is protocol-specific.
- **Always-Supported Properties:** Every profile implicitly supports `Card.version` and `@type` on all object types; profile entries MUST NOT list `@type` or `version`.

### 2.1 Profile Name (ABNF) and Versioning

- **Profile Name (Sec 3.1):** Unique lowercase ASCII identifier, 1 to 255 characters, starting with `a-z`:
  ```abnf
  profile-name = lalpha *( ["-"] lalpha / DIGIT ) ; 1..255 chars
  lalpha       = %x61-7A ; a-z
  ```
- **Profile Version (Sec 3.2):** Positive integer starting at `1`; MUST strictly increase whenever the profile's property entries change.

### 2.2 Profile Property Entry Fields (Sec 3.3)

A profile's property entry list MUST NOT be empty. Each entry contains:

| Field                      | Required | Semantics                                                                                                                                                                                             |
| -------------------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Property Name`            | Yes      | Registered name in IANA `JSContact Properties`. May repeat if non-conflicting.                                                                                                                        |
| `Property Context`         | Yes      | Comma-separated subset of JSContact object types supporting this property in this profile.                                                                                                            |
| `Restricted Attributes`    | No       | Verbatim `mandatory` elevates an optional RFC 9553 property to required in the listed contexts.                                                                                                       |
| `Restricted Property Type` | No       | Pins exact current type (blocking future extensions) or narrows union `A                                                                                                                              | B`to a strict subset (e.g.,`PartialDate | Timestamp`->`PartialDate`). MUST NOT alter `defaultType`or`@type` omission rules. |
| `Restricted Enum Values`   | No       | Comma-separated subset from IANA `JSContact Enum Values`. If the default enum value is excluded, all object instances MUST explicitly set an allowed value.                                           |
| `Restricted PatchObject`   | No       | Verbatim `yes` (only valid on `PatchObject`-typed properties such as `Card.localizations`) restricts every JSON Pointer key (RFC 6901) to a single reference token (whole-property replacement only). |

## 3. Algorithm to Compute Supported Properties (Sec 3.4)

Given a profile's property entries and the IANA `JSContact Properties` registry:

1. **Initialize** the supported set with all profile entries whose `Property Context` includes `Card`. If no entry includes `Card`, initialize with all IANA-registered properties for `Card`.
2. **Expand Object Types:** For every property in the current set whose (possibly restricted) value type is an object type (or a list, map, or union containing object types), inspect each referenced object type:
   - If the profile has one or more entries whose `Property Context` includes that object type, add ONLY those entries' properties.
   - Otherwise, add ALL IANA-registered properties for that object type.
3. **Iterate** Step 2 until no uninspected object types remain.
4. **Compliance Check:** A `Card` complies iff every property in the card (and every target path of any `PatchObject`) belongs to the computed supported set (plus `Card.version` and `@type`), is valid per RFC 9553, and satisfies all profile restrictions.

## 4. IANA Considerations and Security

- **Registry:** `JSContact Profiles` within the `JSContact` registry group (Change Controller: IETF; initially empty).
- **Registration Policies:** Adding a new profile name or new version requires **Specification Required** (RFC 8126); updating references on an existing entry requires **Expert Review**. `Name` and `Version` are immutable once registered; prior versions are preserved.
- **Designated Expert Checks:** Verify unique `Name`, syntactically valid entries, known IANA property names, valid type narrowing, and monotonically increasing `Version`.
- **Security:** Inherits RFC 9553 Section 4 security considerations without introducing new threats.

## 5. Conformance Checklist

- [ ] Validate `profile-name` ABNF (`lalpha *( ["-"] lalpha / DIGIT )`, max 255 chars) and positive integer `Version`.
- [ ] Implement the transitive closure algorithm (Sec 3.4) over `Card` and nested object types, honoring IANA fallback when a reachable object type has no explicit profile entries.
- [ ] Enforce `mandatory`, narrowed union/pinned `Restricted Property Type`, `Restricted Enum Values` (including required explicit value when default is excluded), and single-token JSON Pointer `Restricted PatchObject: yes`.
- [ ] Reject `PatchObject` entries targeting unsupported properties and never require a `"profile"` property inside `Card`.

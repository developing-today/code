# RFC 9537: Redacted Fields in the Registration Data Access Protocol (RDAP) Response

- **Status:** Proposed Standard (March 2024)
- **Working Group / Area:** REGEXT / Operations and Management (OPS)
- **Authors:** J. Gould, D. Smith, J. Kolker, R. Carney
- **DOI:** `10.17487/RFC9537`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9537/
- **Extends:** RFC 9082 (RDAP Query Format), RFC 9083 (JSON Responses for RDAP)
- **Related Standards:** RFC 6350 (vCard), RFC 7095 (jCard), RFC 8126 (IANA Expert Review), RFC 9535 (JSONPath)

## 1. Overview & Motivation

Registration Data Access Protocol (RDAP) servers frequently withhold personal or sensitive registration fields due to privacy regulations or server policy. Without explicit redaction metadata, RDAP clients cannot distinguish between data that does not exist and data that was omitted or altered by policy. Previously, some servers inserted ad-hoc placeholder strings (such as `"XXXX"` or `"REDACTED FOR PRIVACY"`), breaking strict field validation and machine parsing.

RFC 9537 defines the `redacted` RDAP extension to explicitly signal policy-redacted JSON fields in lookup and search responses. Placeholder strings like `"XXXX"` MUST NOT be used. JSONPath (RFC 9535) is the default expression language (`"jsonpath"`).

## 2. Redaction Methods (Section 3)

RFC 9537 standardizes four redaction methods:

| Method              | Behavior                                                                                                                                              | Constraints                                                                                                                                                  |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `removal` (default) | Removes the redacted object or field entirely from the JSON response.                                                                                 | MUST NOT be used to remove positional array elements (e.g., fixed-index fields inside jCard RFC 7095 arrays).                                                |
| `emptyValue`        | Replaces the value with `""` (for text fields) or `null` (for non-text fields).                                                                       | MUST be used **only** for positional array fields that cannot be removed structurally (such as the required vCard/jCard `fn` property at index 3, RFC 6350). |
| `partialValue`      | Strips a portion of a formatted value while retaining non-sensitive parts (e.g., removing street lines from a jCard `adr` `label`).                   | Field remains present in the response; `postPath` MUST be set.                                                                                               |
| `replacementValue`  | Replaces the original value with an anonymized substitute (e.g., anonymized contact email) or an alternative property (e.g., `contact-uri` web form). | When replacing with an alternative property, pair `prePath` with `replacementPath`.                                                                          |

## 3. Response Signaling & Object Schema (Section 4)

### 3.1 Conformance Declaration

A server supporting this extension MUST include `"redacted"` in the top-level `rdapConformance` array of the RDAP response.

### 3.2 The `redacted` Member

Each affected RDAP lookup object (or each object in a search result array) includes a `"redacted"` array of redaction objects. Each redaction object contains:

| Member            | Requirement  | Description                                                                                                                                                                                                             |
| ----------------- | ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `name`            | **REQUIRED** | Object identifying the redacted field: either `{"type": "<registered>"}` from the IANA `"redacted name"` registry or `{"description": "<unregistered>"}`.                                                               |
| `prePath`         | OPTIONAL     | Expression targeting the field in the **unredacted** JSON response. Mutually exclusive with `postPath`.                                                                                                                 |
| `postPath`        | OPTIONAL     | Expression targeting the field in the **redacted** JSON response. MUST be set when the field remains in the response (`emptyValue`, `partialValue`, or in-place `replacementValue`). Mutually exclusive with `prePath`. |
| `replacementPath` | OPTIONAL     | Expression targeting the replacement field in the redacted JSON when `method` is `"replacementValue"` and an alternative property is used.                                                                              |
| `pathLang`        | OPTIONAL     | Expression language identifier (default: `"jsonpath"` per RFC 9535).                                                                                                                                                    |
| `method`          | OPTIONAL     | One of `"removal"` (default), `"emptyValue"`, `"partialValue"`, or `"replacementValue"`.                                                                                                                                |
| `reason`          | OPTIONAL     | Object explaining why the field was redacted (`type` from IANA `"redacted reason"` or free-text `description`, plus optional `lang` defaulting to `"en"`).                                                              |

```json
{
  "rdapConformance": ["rdap_level_0", "redacted"],
  "redacted": [
    {
      "name": { "type": "Registrant Name" },
      "postPath": "$.entities[?(@.roles[0]=='registrant')].vcardArray[1][?(@[0]=='fn')][3]",
      "pathLang": "jsonpath",
      "method": "emptyValue",
      "reason": { "type": "Server policy" }
    },
    {
      "name": { "type": "Registrant Email" },
      "prePath": "$.entities[?(@.roles[0]=='registrant')].vcardArray[1][?(@[0]=='email')]",
      "replacementPath": "$.entities[?(@.roles[0]=='registrant')].vcardArray[1][?(@[0]=='contact-uri')]",
      "method": "replacementValue"
    }
  ]
}
```

## 4. JSONPath Considerations (Section 5)

- Expressions MUST use absolute paths rooted at `$`.
- Servers SHOULD validate `prePath` expressions against the unredacted JSON before stripping fields.
- For jCard (RFC 7095) properties:
  - Reference index `0` (`@[0]=='email'`) when removing an entire property (`removal`).
  - Reference value index `>= 3` (`@[0]=='fn'][3]`) when clearing a required property value (`emptyValue`).
- Clients MUST be prepared to key off `name` when `prePath` cannot be evaluated against the redacted response.

## 5. Security & Privacy Considerations

RFC 9537 inherits the security and privacy model of RDAP (RFC 9083). Signaling that a specific field was redacted inherently reveals that the underlying field existed prior to redaction; if disclosing the mere existence of a field creates a privacy risk, servers MAY omit the corresponding entry from the `redacted` array.

## 6. IANA Considerations (Section 6)

1. **`RDAP Extensions` Registry:** Registers extension identifier `redacted` (RFC 9537).
2. **`RDAP JSON Values` Registry (Expert Review, RFC 8126):** Adds three new `Type` values:
   - `"redacted name"`
   - `"redacted reason"`
   - `"redacted expression language"` (initial registration: `jsonpath` -> RFC 9535)

# RFC 9999: Remote ATtestation procedureS (RATS) Conceptual Message Wrapper (CMW)

## Metadata

- **RFC:** 9999
- **Title:** Remote ATtestation procedureS (RATS) Conceptual Message Wrapper (CMW)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** RATS WG / Security Area (SEC)
- **Published:** July 2026
- **DOI:** 10.17487/RFC9999
- **Authors:** H. Birkholz (Fraunhofer SIT), N. Smith, T. Fossati (Linaro), H. Tschofenig (Univ. of the Bundeswehr Munich)
- **Relations:** Extends RFC 9334 (RATS Architecture)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9999/

## 1. Scope and Purpose

RFC 9999 defines the Conceptual Message Wrapper (CMW), a lightweight, format-agnostic encapsulation container for RATS Conceptual Messages (RFC 9334): Evidence, Endorsements, Reference Values, Attestation Results, and Appraisal Policies. CMW allows heterogeneous attestation payloads to be carried inside existing security protocols and token formats (CBOR, JSON, COSE, JWS, CWT, JWT, and PKIX X.509 certificates) while signaling payload media type and conceptual message roles.

Encapsulation alone does not provide integrity, authenticity, or confidentiality. Security properties MUST be supplied by the wrapped conceptual message itself, a cryptographic wrapper (`signed-cbor-cmw` or `signed-json-cmw`), or the enclosing transport protocol.

## 2. Structural Data Model (Section 3)

A CMW instance forms a tree whose leaf nodes are **Record** or **Tag** CMWs and whose intermediate nodes are **Collection** CMWs:

```cddl
start = cmw
cmw = json-cmw / cbor-cmw
json-cmw = json-record / json-collection
cbor-cmw = cbor-record / cbor-collection / $cbor-tag
```

### 2.1 Record CMW (Section 3.1)

A Record CMW is a 2-element or 3-element array `[type, value, ?ind]`:

| Position | Field   | JSON Encoding                              | CBOR Encoding                                                    | Constraints                                                                           |
| -------- | ------- | ------------------------------------------ | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| 0        | `type`  | Media-type string (RFC 9110)               | Media-type text string or 16-bit unsigned CoAP Content-Format ID | Required; identifies the wrapped payload format                                       |
| 1        | `value` | Unpadded base64url string (RFC 4648 Sec 5) | CBOR byte string (`bstr`)                                        | Required; raw serialized conceptual message                                           |
| 2        | `ind`   | Positive integer (`1..4294967295`)         | Unsigned integer (`1..4294967295`)                               | Optional 4-byte bitmap; MUST be omitted when no indicator bits are set (0 is invalid) |

#### Indicator Bitmap (`RATS CMW Indicators` Registry)

The `ind` bitmap encodes one or more RATS conceptual message roles simultaneously (bit `n` contributes `2^n`):

| Bit   | Value    | Indicator Name        | Meaning                             |
| ----- | -------- | --------------------- | ----------------------------------- |
| 0     | 1        | `reference-values`    | Reference Values                    |
| 1     | 2        | `endorsements`        | Endorsements                        |
| 2     | 4        | `evidence`            | Attestation Evidence                |
| 3     | 8        | `attestation-results` | Attestation Results                 |
| 4     | 16       | `appraisal-policy`    | Appraisal Policy                    |
| 5..31 | 32..2^31 | Unassigned            | Reserved for IETF Review allocation |

Values `1..31` cover all valid combinations of the five initial roles.

### 2.2 Tag CMW (Section 3.2)

Available in CBOR only, a Tag CMW uses a CBOR tag number in the range `[1668546817, 1668612095]` derived deterministically from a CoAP Content-Format ID via the RFC 9277 `TN()` mapping. Two CDDL generic macros define tagged payloads:

- `tag-cm-cbor<tn, fmt> = #6.<tn>(bytes .cbor fmt)` for embedded CBOR structures.
- `tag-cm-data<tn> = #6.<tn>(bytes)` for opaque byte payloads.

### 2.3 Collection CMW (Section 3.3)

A Collection CMW is a non-empty map (CBOR) or object (JSON) grouping one or more labeled child CMWs:

- **Reserved Type Key:** Optional `"__cmwc_t"` entry carrying an absolute URI or absolute OID string identifying the collection profile/semantics.
- **Member Labels:** JSON keys are strings (excluding `"__cmwc_t"`); CBOR keys are integers or text strings.
- **Recursion & Limits:** Collections MAY nest other Collections, Records, or Tags. Implementations MAY enforce maximum nesting depth and element count limits to mitigate resource exhaustion.

## 3. Cryptographic Wrappers and Protocol Bindings (Section 4)

### 3.1 Signed CMWs

- **`signed-cbor-cmw` (`application/cmw+cose`):** A `COSE_Sign1` structure (RFC 9052) whose protected header MUST include `alg` (label `1`) and `cty` (label `3`) set to `"application/cmw+cbor"` or CoAP Content-Format `273`.
- **`signed-json-cmw` (`application/cmw+jws`):** A JWS structure (RFC 7515, Flattened JSON or Compact Serialization) whose protected header MUST include `alg` and `cty` set to `"application/cmw+json"`.

### 3.2 CWT and JWT Claims (Section 4.3, 9.1-9.2)

- **CWT Claim:** Claim Name `cmw`, Claim Key `299`, value is a CBOR map, array, or tag representing a `cbor-cmw`.
- **JWT Claim:** Claim Name `cmw`, value is a JSON object or array representing a `json-cmw`.

### 3.3 PKIX X.509 Certificate Extension (Section 4.4, 9.7)

- **Extension OID:** `id-pe-cmw` (`1.3.6.1.5.5.7.1.35`).
- **Criticality:** SHOULD NOT be marked critical unless the relying party requires attestation appraisal as a mandatory precondition for access control.
- **ASN.1 Module:** `CMWExtn` (`id-mod-cmw-extn` = `123`):

```asn1
CMW ::= CHOICE {
  json UTF8String,
  cbor OCTET STRING
}
```

## 4. Security and Privacy Considerations (Sections 7-8)

- **Composite and Layered Evidence Binding:** When a Collection CMW carries Evidence from multiple attesting environments (composite or layered devices), the Evidence items MUST be cryptographically bound together (via an enclosing signature, shared linking nonces/claims, or intra-item hashes) to prevent mix-and-match or splicing attacks.
- **X.509 Privacy:** Certificates are frequently transmitted in cleartext or logged in public Certificate Transparency logs. Issuers embedding `id-pe-cmw` extensions MUST govern personally identifiable or device-tracking attestation data under their Certification Practice Statement (CPS, RFC 3647).
- **Parser Hardening:** Decoders MUST reject zero-valued `ind` fields, invalid base64url padding in JSON Records, empty Collections, and excessive recursion depth.

## 5. IANA Registrations (Section 9)

- **Structured Syntax Suffix:** `+jws` registered in the Structured Syntax Suffix Registry.
- **New Registry:** `RATS CMW Indicators` (registration policy: IETF Review; bits 0..4 assigned, 5..31 unassigned).
- **Media Types, CoAP Content-Formats, and RFC 9277 TN CBOR Tags:**

| Media Type             | CoAP Content-Format | RFC 9277 TN Tag | Target CDDL Rule  | Optional Parameter                 |
| ---------------------- | ------------------- | --------------- | ----------------- | ---------------------------------- |
| `application/cmw+cbor` | 273                 | 1668547091      | `cbor-collection` | `cmwc_t` (collections only)        |
| `application/cmw+json` | 274                 | 1668547093      | `json-collection` | `cmwc_t` (collections only)        |
| `application/cmw+cose` | 275                 | 1668547092      | `signed-cbor-cmw` | `cmwc_t` (`cose-type` unsupported) |
| `application/cmw+jws`  | 276                 | 1668547094      | `signed-json-cmw` | `cmwc_t`                           |

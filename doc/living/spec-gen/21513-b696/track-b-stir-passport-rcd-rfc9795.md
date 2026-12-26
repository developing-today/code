# RFC 9795: Personal Assertion Token (PASSporT) Extension for Rich Call Data

- **Track / Cells:** Track B (`B922-B924`), Batch `21513-b696`
- **Primary Source:** [RFC 9795](https://www.rfc-editor.org/info/rfc9795/) (C. Wendt, J. Peterson; IETF STIR WG; July 2025; Proposed Standard)
- **Refs:** `#21513`, `#18437`, `#20785`

## 1. Purpose and Claims Overview (Sections 1, 3, 5, 7)

RFC 9795 extends STIR PASSporT (RFC 8225, JWT-based RFC 7519) to cryptographically sign and integrity-protect **Rich Call Data (RCD)** beyond the calling telephone number, enabling verified caller display names, alternate presentation numbers, icons, jCards (RFC 7095 / RFC 9796), and per-call reasons.

- **PASSporT Extension (`ppt`):** `"rcd"` in the protected header requires at least one `"rcd"` or `"crn"` claim in the payload. Alternatively, `"rcd"`, `"rcdi"`, and `"crn"` MAY be added as supplemental claims to another extension (such as `"shaken"`, RFC 8588) without adding a second SIP `Identity` header (Section 13).
- **`rcd` Claim Keys (Section 5.1):**
  - `nam` (mandatory, once): Display name following RFC 3261 `display-name` ABNF (empty string `""` if none).
  - `apn` (optional, once): Canonicalized alternate presentation telephone number (RFC 8224 Section 8.3); MUST be used when displaying an alternate presentation number even if `jcd`/`jcl` includes a `tel` property.
  - `icn` (optional): HTTPS URL (or `data:` URI) referencing a default caller icon image.
  - `jcd` (optional, mutually exclusive with `jcl`): Inline jCard JSON array (RFC 7095). URI references inside `jcd` MUST NOT recursively reference further URIs.
  - `jcl` (optional, mutually exclusive with `jcd`): HTTPS URL to an external jCard served as `application/json` (UTF-8). Referenced content MUST NOT recursively reference further URIs.
- **`crn` Claim (Section 7):** Optional single string for per-call intent/reason (separate from caller-level `rcd`), aligned with RFC 9796 `call-reason`.

## 2. Four-Mode Integrity Framework and `rcdi` (Sections 4, 6)

| Mode | Signer Authority                                  | URI Refs in `rcd` | Required Protection                                                                                                        |
| :--- | :------------------------------------------------ | :---------------- | :------------------------------------------------------------------------------------------------------------------------- |
| 1    | Authoritative                                     | None              | Base PASSporT signature only                                                                                               |
| 2    | Authoritative                                     | Present           | `rcdi` integrity claim MUST be included                                                                                    |
| 3    | Non-Authoritative (e.g., delegate cert, RFC 9060) | None              | Certificate JWT Claim Constraints (RFC 8226 / RFC 9118)                                                                    |
| 4    | Non-Authoritative                                 | Present           | Both `rcdi` claim AND certificate JWT Claim Constraints (`mustInclude` for `rcd` and `rcdi`, `permittedValues` for `rcdi`) |

- **`rcdi` Structure (Section 6):** JSON object mapping RFC 6901 JSON Pointer keys (e.g., `"/icn"`, `"/jcd/1/3/3"`, `"/jcl"`, `"/jcl/1/3/3"`) to `<alg>-<base64_digest>`.
  - Mandatory hash algorithms: `sha256`, `sha384`, `sha512` (lowercase, no hyphens in algorithm name, followed by `-` `%x2D` and standard Base64 RFC 4648 digest).
  - Deterministic input: RFC 8225 Section 9 whitespace-stripped JSON serialization for JSON values (including enclosing quotes for strings), or raw HTTP response body bytes for URI-referenced resources.
  - For `jcl`, `"/jcl"` MUST be present and sub-indices (e.g., `"/jcl/1/3/3"`) index into the fetched external jCard array; every URI inside `jcd` or `jcl` MUST have an `rcdi` digest entry.

## 3. Verification, Compact Form, and Third-Party RCD (Sections 8-12)

- **Verification (`rcd` / `rcdi`, Section 8):**
  - Validate PASSporT signature (RFC 8225), Section 5 claim construction, and certificate JWT Claim Constraints (RFC 8226 / RFC 9118). Failure invalidates all claims in the PASSporT.
  - Any `rcdi` digest mismatch or HTTP/HTTPS retrieval failure marks the referenced external content **not verified**, but SHOULD NOT fail base PASSporT verification for inline claims. Verifiers that do not render a URI are NOT RECOMMENDED to dereference it solely for integrity checking.
- **Compact Form Restrictions (Section 9):**
  - `jcd`, `jcl`, and `rcdi` MUST NOT be used with compact form.
  - `nam` reconstructs from SIP `From` `display-name` (or `""`); `crn` reconstructs from SIP `Call-Info` `call-reason` (RFC 9796). If `nam` differs from `From` `display-name`, full form MUST be used.
- **Third-Party RCD (Sections 10-11):**
  - Third-party signers MUST set `ppt="rcd"` and include `"iss"` reflecting the signing certificate Subject.
  - Third-party RCD MUST NOT be rendered unless the call also has a verified first-party PASSporT proving the calling number is not spoofed; verifiers MUST match `orig` and validate `iat` freshness to block cut-and-paste attacks.

## 4. IANA Allocations and Security (Sections 15-16)

- **JWT Claims Registry:** Added `rcd` (Rich Call Data Information), `rcdi` (Rich Call Data Integrity Information), and `crn` (Call Reason).
- **PASSporT Extensions Registry:** Added `rcd`.
- **PASSporT RCD Claim Types Registry (new, Specification Required + Expert Review):** Initial entries `nam`, `apn`, `icn`, `jcd`, `jcl`.
- **Security Considerations:** Use `rcdi` digests in JWT Claim Constraints rather than embedding plaintext RCD in public certificates to protect caller privacy; constrain delegate certificates (RFC 9118) to block unauthorized extra claims; guard against oversized fetches, recursive URIs, and calling-pattern leakage when dereferencing URLs.

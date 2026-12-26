# RFC 9796 -- SIP Call-Info Parameters for Rich Call Data

- **Batch / Track**: `21513-b697` / Track C (`C922-C924`)
- **Primary Source**: [RFC 9796](https://www.rfc-editor.org/info/rfc9796/) (C. Wendt, J. Peterson; SIPCORE WG; July 2025; Proposed Standard; DOI: `https://doi.org/10.17487/RFC9796`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Trust Model (C922)

RFC 9796 extends the SIP `Call-Info` header field to transport Rich Call Data (RCD) -- caller display-name verification, call reason strings, cryptographic integrity digests, and `jCard` (RFC 7095) caller metadata -- primarily across a trusted User-Network Interface (UNI) after an authenticating or verifying service has validated a STIR RCD PASSporT (RFC 9795) over the Network-Network Interface (NNI).

- **Singular RCD Insertion**: Only one RCD `Call-Info` set is expected per request. Intermediaries MUST NOT modify existing RCD `Call-Info` headers or insert duplicate RCD `Call-Info` headers alongside verified ones.
- **NNI-to-UNI Mapping**: When a terminating verification service validates an RFC 9795 `rcd` PASSporT over the NNI, it translates verified `nam`, `jcl`/`jcd`, `crn`, and `rcdi` claims into `Call-Info` header parameters on the UNI leg toward the User Agent Client (UAC) / User Agent Server (UAS).
- **Null Data URI Pattern**: When only the SIP `From` or `P-Asserted-Identity` display-name is verified (with no external or inline jCard body), the header uses `<data:>;purpose=jcard;verified="true"`.

## 2. New Call-Info Purpose Token and Parameters (C923)

RFC 9796 registers one new `purpose` token (`jcard`) and three new `Call-Info` header parameters in the IANA SIP Header Field Parameters registry:

| Parameter / Token | Predefined Values   | Syntax & Normative Rules                                                                                                                                                                                                                          |
| ----------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `purpose=jcard`   | N/A (purpose value) | Identifies a `Call-Info` URI referencing a jCard object (`https:`, `data:application/json`, or `cid:` per RFC 2392). MUST resolve to a single two-element `["vcard", [...]]` array; URI-referenced jCards MUST NOT contain nested URI references. |
| `call-reason`     | No                  | Quoted string conveying caller-provided intent. SHOULD be at most 64 characters and MUST avoid clickable URIs or misleading formatting.                                                                                                           |
| `verified`        | Yes (`"true"`)      | Predefined value `"true"` only, asserting that RCD claims were verified per RFC 9795 Section 8. Absence implies unverified data.                                                                                                                  |
| `integrity`       | No                  | Quoted string `<alg>-<base64_digest>` aligned with RFC 9795 `rcdi` and W3C Subresource Integrity (SRI). Mandatory algorithms: `sha256`, `sha384`, `sha512`. Should not be included unless `verified="true"` is also present.                      |

### jCard Profile and Multimedia Constraints

- **Required and Bounded Properties**: `version` (cardinality `1`, value `"4.0"`), `fn` (`1*`), `n` (`*1`), `uid` (`*1`).
- **Optional Multi-Valued Properties (`*`)**: `nickname`, `photo`, `adr`, `tel` (explicitly excluded from STIR origination/authentication identity), `email`, `lang`, `tz`, `geo`, `title`, `role`, `logo`, `org`, `categories`, `note`, `sound`, and `url`.
- **Safe Client Rendering**: For `url` properties, receiving SIP clients MUST only display the string and MUST NEVER auto-follow or auto-preview the link.
- **Media Formats and Sizing**: `photo`/`logo` default to PNG or JPEG (BMP optional and not recommended); SVG Tiny 1.2 SHOULD be supported. Square power-of-two naming (`filename-HxW`, specifically `128x128`, `256x256`, `512x512`, `1024x1024`) is recommended for `photo` assets. Audio (`sound`) uses `mp3`, `m4a`/`mp4`, or `wav`.

## 3. Conformance Checklist and Security Requirements (C924)

1. **Parser Validation**: Accept `purpose=jcard` with `https:`, `data:application/json`, and `cid:` URIs; reject or ignore `verified` values other than `"true"`.
2. **Integrity Verification**: When `integrity` is present alongside `verified="true"`, compute the matching `sha256`/`sha384`/`sha512` digest over the dereferenced resource bytes and discard unverified media on mismatch.
3. **Spoofing Prevention**: Strip untrusted `verified="true"` and `integrity` parameters at trust-domain ingress boundaries unless backed by a verified RFC 9795 STIR PASSporT.
4. **IANA Alignment**: Ensure header parameter registries recognize `call-reason`, `verified`, `integrity`, and `purpose=jcard` without stripping unknown future parameters.

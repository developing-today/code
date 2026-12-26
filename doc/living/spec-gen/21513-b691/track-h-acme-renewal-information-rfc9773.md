# RFC 9773: ACME Renewal Information (ARI) Extension

- **Batch**: `21513-b691` (Track H, cells `H913-H915`)
- **Primary Source**: [RFC 9773](https://www.rfc-editor.org/info/rfc9773/) -- _ACME Renewal Information (ARI) Extension_, A. Gable, ACME WG, Standards Track (Proposed Standard), June 2025.
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Motivation and Certificate Preconditions

Static renewal schedules (fixed cron interval, fixed days-before-expiry, or fixed lifetime percentage) hinder CA lifetime changes and trigger synchronized renewal spikes or uncoordinated mass revocations. RFC 9773 extends ACME (RFC 8555) so CAs can suggest dynamic renewal windows and clients can signal when a new order replaces an existing certificate.

Preconditions (Section 2):

- "Renewal" encompasses Renewal, Re-Key, and Modification (RFC 3647).
- Issued certificates are assumed to conform to RFC 5280 and carry an Authority Key Identifier (AKI) extension with a `keyIdentifier` field.

## 2. Directory Extension and CertID Construction (Sections 3 & 4.1)

- **Directory Field**: An ACME server supporting ARI MUST advertise `"renewalInfo"` in its Directory JSON object.
- **Unauthenticated GET**: Clients query ARI via unauthenticated HTTP `GET` (explicitly departing from RFC 8555 POST-as-GET to permit CDN/HTTP caching and load shedding):
  `url = renewalInfo || '/' || base64url(AKI keyIdentifier) || '.' || base64url(DER Serial without tag/length)`
- **Encoding Rules**:
  - `AKI keyIdentifier` uses the raw ASN.1 Octet String bytes (without ASN.1 tag/length).
  - `Serial` uses the DER-encoded Serial Number value bytes (preserving any leading `0x00` byte needed to keep a positive INTEGER when the high bit is set, without the tag and length bytes).
  - Both parts MUST use base64url encoding (RFC 4648) with all trailing `=` padding characters stripped.
  - Reference vector (Section 4.1 / Appendix A): AKI `69:88:5B:6B:87:46:40:41:E1:B3:7B:84:7B:A0:AE:2C:DE:01:C8:D4` + DER Serial `00:87:65:43:21` -> `aYhba4dGQEHhs3uEe6CuLN4ByNQ.AIdlQyE`.

## 3. RenewalInfo Object and Renewal Selection Algorithm (Section 4.2)

- `suggestedWindow` (object, **required**): `{"start": "<RFC3339>", "end": "<RFC3339>"}`. A response where `end <= start` is invalid: servers MUST NOT serve it, and clients MUST treat it as a failed fetch (long-term error / fallback schedule).
- `explanationURL` (string, **optional**): operator-facing URL explaining the window (e.g., load balancing or mass-revocation notice); clients SHOULD surface it to operators when present.
- **Recommended Client Selection Algorithm**:
  1. Fetch `RenewalInfo` to obtain `suggestedWindow`.
  2. Pick a uniform random timestamp `t` in `[start, end]`.
  3. If `t` is in the past, attempt renewal immediately.
  4. Else if the client can schedule exact wakeup at `t`, schedule renewal at `t`.
  5. Else if `t` precedes the client's next normal wakeup, attempt renewal immediately.
  6. Else sleep until `Retry-After` and return to Step 1.
- Cron-based clients increasing poll frequency MUST persist per-order failure count and last-failure time so higher ARI polling frequency does not bypass order-error backoff.

## 4. Polling Cadence, Retry-After, and Error Handling (Section 4.3)

- Clients SHOULD fetch `RenewalInfo` immediately after certificate issuance.
- **Stop Conditions**: Clients MUST NOT poll `RenewalInfo` after a certificate has expired or after the client considers it replaced (e.g., new certificate received and configured).
- **Retry-After Semantics**: Unlike typical HTTP minimum-wait usage, ARI `Retry-After` (RFC 9110) specifies the **desired** (both minimum and maximum) wait before the next poll. Clients MUST re-fetch as soon as possible after `Retry-After` (error backoff takes precedence) and MUST clamp unreasonable values (e.g., floor 1 minute, ceiling 1 day).
- **Temporary Errors** (connection/request timeout, HTTP 5xx): clients SHOULD apply exponential backoff with a capped retry count; once exhausted, escalate to a long-term error.
- **Long-Term Errors** (missing/invalid `Retry-After`, invalid `RenewalInfo` object, DNS failure, connection refused, non-5xx HTTP error): clients MUST wait 6 hours (or a locally configured default) before the next `RenewalInfo` request.

## 5. Order Object `replaces` Extension (Section 5)

- **Field**: `replaces` (string, optional) in `newOrder` payload, carrying the exact CertID format from Section 4.1.
- Clients SHOULD include `replaces` on renewals when a clear predecessor exists, and SHOULD NOT include it if the server's Directory omits `renewalInfo`.
- **Server Validation**: Servers SHOULD verify same ACME Account, at least one shared identifier, and that the predecessor is not already marked replaced by another non-`"invalid"` Order. If already replaced, the server MUST reject with **HTTP 409 Conflict** and ACME error type `"alreadyReplaced"`.
- **Reflection**: If accepted, the server MUST reflect `replaces` in the Order response and subsequent Order fetches.

## 6. Security & IANA Considerations (Sections 6 & 7)

- **Unauthenticated GET DoS Controls**: Caches should normalize cache keys (ignoring superfluous headers/query params) and servers should apply IP rate limits.
- **Clock Skew**: Severe client clock skew can invert past/future window checks; servers should account for skew when setting tight windows.
- **IANA Registrations (Section 7)**:
  - ACME Resource Types: `renewalInfo` -> RenewalInfo object.
  - New Registry: **ACME RenewalInfo Object Fields** (Specification Required), initialized with `suggestedWindow` (`object`) and `explanationURL` (`string`).
  - ACME Order Object Fields: `replaces` (`string`, `Configurable: true`).
  - ACME Error Types: `alreadyReplaced`.

## 7. Conformance Checklist for `developing-today/code`

1. **CertID Encoder Tests**: Verify leading-zero DER serial preservation and unpadded base64url concatenation against the RFC 9773 Appendix A vector (`aYhba4dGQEHhs3uEe6CuLN4ByNQ.AIdlQyE`).
2. **Window & Retry-After State Machine**: Reject `end <= start`, clamp `Retry-After` bounds (`[1m, 24h]`), enforce 6-hour long-term error backoff, and halt polling once expired or replaced.
3. **Order Replacement Handling**: Send `replaces` only when `renewalInfo` is advertised in Directory, and handle HTTP `409` `alreadyReplaced` without tight retry loops.

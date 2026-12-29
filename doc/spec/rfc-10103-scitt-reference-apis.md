# RFC 10103 -- Supply Chain Integrity, Transparency, and Trust (SCITT) Reference APIs

- Source: [RFC 10103](https://www.rfc-editor.org/info/rfc10103/) (Proposed Standard, December 2026)
- Authors: H. Birkholz, J. Geater, A. Delignat-Lavaud (IETF SCITT)
- Tracking: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Relationship to SCITT Architecture (RFC 9943)

RFC 10103 specifies the SCITT Reference APIs (SCRAPI): a concrete HTTP REST API using CBOR and COSE (RFC 9052) for interoperable interaction with a SCITT Transparency Service as defined in RFC 9943.

Mandatory-to-implement capabilities:

- Discovery of Transparency Service public verification keys (`/.well-known/scitt-keys` and `/{kid_value}`).
- Synchronous and asynchronous registration of COSE Signed Statements (`POST /entries`).
- Resolution and refresh of Receipts (`GET` on the `Location` URL).

Explicitly out of scope: internal Verifiable Data Structure (VDS) mechanics, Registration Policy evaluation logic, COSE/SCITT object formats (defined in RFC 9943), client authentication mechanisms, and non-HTTP transports.

## 2. Error Model and HTTP Semantics

- Every 4xx or 5xx error response from the Transparency Service MUST carry a Concise Problem Details object (`application/concise-problem-details+cbor`, RFC 9290) containing `title` (key `-1`) and `detail` (key `-2`) encoded as `oltext` (plain CBOR text string defaulting to `en`, or BCP 47 `tag38`).
- Clients MUST fall back to HTTP status-code class semantics (1xx-5xx) when encountering unfamiliar status codes and rely on Concise Problem Details when present.
- Error and in-progress responses MAY include `Retry-After` (RFC 9110).

## 3. Mandatory HTTP Resources

### 3.1 Transparency Service Keys (`GET /.well-known/scitt-keys`)

- Registered as permanent Well-Known URI suffix `scitt-keys` (RFC 8615).
- Request MUST include `Accept: application/cbor`.
- Response (`200 OK`, `Content-Type: application/cbor`) returns a COSE Key Set (RFC 9052 Section 7).
- Retired signing keys SHOULD remain available via the individual key resource for as long as issued Receipts need verification (per NIST SP 800-57 Part 1 Rev 5).
- Server MAY send `Expires` or `Cache-Control: max-age` (`max-age` takes precedence); Relying Parties MUST retain verification keys for the lifetime of held Receipts regardless of HTTP cache hints, and may request fresh Receipts if a key is retired early.

### 3.2 Individual Transparency Service Key (`GET /.well-known/scitt-keys/{kid_value}`)

- Request MUST include `Accept: application/cbor`.
- Response returns a single COSE Key (`200 OK`, `application/cbor`) or `404 Not Found` (`No such key`) in Concise Problem Details CBOR.
- Encoding rule: MUST accept unpadded `base64url` (RFC 4648 Section 5 / RFC 7515) for every `kid`; if a `kid` is URI path-segment safe without percent-encoding, MUST also accept the raw `kid` resolving to the same key. A service MUST NOT assign `kid` values where raw and `base64url` forms collide onto different keys.
- Assigning `kid` via COSE Key Thumbprint (RFC 9679) is RECOMMENDED.

### 3.3 Register Signed Statement (`POST /entries`)

- Submits a COSE `Sign1` Signed Statement (`Content-Type: application/cose`, `Accept: application/cose` and `application/cbor`). Detached payloads are permitted if the service can obtain the payload to verify the signature under its Registration Policy, which MUST run before further processing.
- `201 Created`: synchronous completion returning `Location: <receipt-url>` and `Content-Type: application/cose` body containing the Receipt.
- `202 Accepted`: asynchronous registration running; MUST return `Location: <receipt-url>` (and MAY return `Retry-After`). Both synchronous and asynchronous modes MUST return the same `Location` URL for the same registered Signed Statement.
- `400 Bad Request`: Concise Problem Details for `Bad Signature Algorithm`, `Confirmation Missing`, `Payload Missing`, or `Rejected` (Registration Policy rejection).

### 3.4 Resolve Receipt (`GET <Location>`)

- Request includes `Accept: application/cose`.
- `200 OK`: returns `Location` and the `application/cose` Receipt (also used later to fetch a fresh Receipt).
- `204 No Content`: registration still in progress; SHOULD include `Cache-Control: no-store` and MAY include `Retry-After`.
- `404 Not Found`: unknown entry ID (`Not Found`) or failed asynchronous registration (`Registration Failed`) with Concise Problem Details.

## 4. Security and Operational Requirements

- **Transport & DoS:** Implementers MUST protect against on-path/eavesdropping attacks (e.g., TLS). If client authentication is not used, rate limiting or other DoS mitigations MUST be enforced, returning `429 Too Many Requests` with Concise Problem Details and optional `Retry-After`.
- **Receipt verification:** Clients needing to detect delayed or lost registrations under DoS MUST actively verify Receipt availability.
- **Replay & timestamps:** Time-dependent payloads MUST carry signed protected-header timestamps (`iat` in `CWT_Claims` per RFC 9597 for Issuer timestamps; RFC 9921 / RFC 3161 timestamp tokens or Epoch Markers SHOULD be used for third-party timestamps).
- **Unauthenticated HTTP metadata:** Implementations MAY use unauthenticated HTTP headers/endpoints for early dispatch, but MUST NOT treat them as authoritative registration inputs; profile identification MUST come from the verified Signed Statement protected header or payload so Auditors can deterministically replay decisions.
- **Client retry behavior:** Clients MUST honor `Retry-After`; when absent, clients MUST use exponential backoff with jitter, cap total retries, and avoid synchronized retries.

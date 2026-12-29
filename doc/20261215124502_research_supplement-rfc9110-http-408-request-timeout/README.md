# Track E Research Supplement: RFC 9110 Section 15.5.9 (`408 Request Timeout`)

- **Cells**: `E271`, `E272`, `E273`
- **Batch**: `21513-b206` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Normative Semantics and Connection Closure (E271)

RFC 9110 Section 15.5.9 defines `408 (Request Timeout)` as a `4xx` client error indicating that the server did not receive a complete request message within the time it was prepared to wait:

- **`Connection: close` Signaling**: A server SHOULD send the `"close"` connection option in the `408` response because it has decided to close the connection rather than continue waiting.
- **Idle Keep-Alive Reclamation**: Some servers emit `408` when reaping an idle persistent connection; a client that concurrently writes a new request onto that socket may read a `408` even when the client itself did not stall mid-request.
- **Reason Phrase Variants**: Standard reason phrase is `Request Timeout`, while some older stacks and nginx logs use `Request Time-out`; clients MUST key off status code `408`.

## 2. Retry Semantics and Idempotency (E272)

- **Client Retry Eligibility**: Because a `408` indicates the server never received the complete request and did not act on it, RFC 9110 Section 15.5.9 explicitly states that the client **MAY repeat the request** without modifications on a **new** connection (with backoff if it recurs).
- **Method Caution**: Automatic retries are safest for idempotent methods (`GET`, `PUT`, `DELETE`) or `POST` requests protected by an application idempotency key, especially when intermediaries sit between client and origin.
- **Upload Stalls**: Recurring `408` responses on large uploads point to slow client transmission exceeding the server or proxy body-read timeout rather than transient idle-socket races.

## 3. Disambiguation from Adjacent Timeout Codes (E273)

| Status / Failure               | Failing Phase                                | Responsible Side                       |
| ------------------------------ | -------------------------------------------- | -------------------------------------- |
| TCP Connect Timeout            | Before HTTP (SYN handshake)                  | Network path / unreachable host        |
| `408 Request Timeout`          | While client is sending request headers/body | Client transmission or idle keep-alive |
| `504 Gateway Timeout`          | While proxy waits for upstream response      | Upstream / backend server              |
| `499` (nginx non-standard log) | Client closed socket before server responded | Client cancellation                    |

## Sources

- IETF RFC 9110, _HTTP Semantics_, Section 15.5.9 (`408 Request Timeout`) and Section 9.2.2 (Idempotent Methods): https://datatracker.ietf.org/doc/rfc9110/
- Stat Proxies HTTP Reference, _`408 Request Timeout`_: https://www.statproxies.com/glossary/http-status-codes/408
  | Status / Failure | Failing Phase | Responsible Side |
  | --- | --- | --- |
  | TCP Connect Timeout | Before HTTP (SYN handshake) | Network path / unreachable host |
  | `408 Request Timeout` | While client is sending request headers/body | Client transmission or idle keep-alive |
  | `504 Gateway Timeout` | While proxy waits for upstream response | Upstream / backend server |
  | `499` (nginx non-standard log) | Client closed socket before server responded | Client cancellation |
- IETF RFC 9110, _HTTP Semantics_, Section 15.5.9 (`408 Request Timeout`) and Section 9.2.2 (Idempotent Methods): https://datatracker.ietf.org/doc/rfc9110/
- Stat Proxies HTTP Reference, _`408 Request Timeout`_: https://www.statproxies.com/glossary/http-status-codes/408

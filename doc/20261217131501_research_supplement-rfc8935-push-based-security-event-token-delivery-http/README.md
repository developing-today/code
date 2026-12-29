# RFC 8935: Push-Based Security Event Token (SET) Delivery Using HTTP POST over TLS

- **Track / Cells**: Track B (`B397`-`B399`)
- **Batch / Seat**: `21513-b300` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [RFC 8935: Push-Based Security Event Token (SET) Delivery Using HTTP](https://www.rfc-editor.org/info/rfc8935/)
  - [RFC 8417: Security Event Token (SET)](https://www.rfc-editor.org/info/rfc8417/)

## 1. Protocol Model and Roles

RFC 8935 (November 2020; Backman, Jones, Scurtescu, Ansari, and Nadalin) defines push-based delivery of RFC 8417 Security Event Tokens (SETs) from a **SET Transmitter** to a **SET Recipient** via HTTP `POST` over TLS (as the push counterpart to RFC 8936 poll-based delivery).

| Protocol Aspect         | RFC 8935 Requirement                                          | Security & Interop Rationale                                                                                         |
| ----------------------- | ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| HTTP Method & Transport | `POST` over TLS (`https`) to a recipient-provisioned endpoint | Protects event confidentiality and transmitter-to-recipient integrity in transit.                                    |
| `Content-Type` Header   | MUST be `application/secevent+jwt`                            | Explicitly signals an RFC 8417 SET payload rather than generic JSON or OAuth tokens.                                 |
| `Accept` Header         | MUST be `application/json`                                    | Ensures structured JSON error responses when transmission or validation fails.                                       |
| Request Body            | Raw compact-serialized JWT representing the SET               | No wrapper JSON object; body is the SET itself (`Accept-Language` MAY be included for localized error descriptions). |
| Success Response        | HTTP `202 Accepted` with an **empty** response body           | Decouples delivery acknowledgment from asynchronous downstream event processing.                                     |

## 2. Authentication, TLS Validation, and Event Semantics

- **Server Certificate Validation**: The SET Transmitter MUST validate the recipient's TLS server certificate using DNS-ID (RFC 6125) and/or DANE (RFC 6698).
- **HTTP Auth Schemes**: Delivery authentication relies on TLS plus standard HTTP authentication and authorization schemes (RFC 7235), independent of the SET's own JWS signature/issuer claims.
- **Statements, Not Commands**: Because SETs assert historical security facts rather than imperative commands, SET Recipients are permitted to ignore events that are not of interest while still acknowledging syntactically valid deliveries.

## 3. Retransmission, Backoff, and Privacy Guardrails

- **Bounded Retries & Backoff**: When transient transport or recipient errors occur, the SET Transmitter SHOULD delay retransmission appropriately (e.g., exponential backoff with jitter) to avoid overwhelming the SET Recipient, while bounding retry horizons to prevent queue buildup.
- **Idempotency via `jti`**: Recipients MUST tolerate duplicate deliveries caused by network timeouts after receipt by deduplicating on `(iss, jti)`.
- **Subject Correlation Minimization**: SET Issuers and Transmitters should select subject identifier formats carefully so pushed events do not unintentionally enable cross-service correlation or de-anonymization.
  | Protocol Aspect | RFC 8935 Requirement | Security & Interop Rationale |
  | --- | --- | --- |
  | HTTP Method & Transport | `POST` over TLS (`https`) to a recipient-provisioned endpoint | Protects event confidentiality and transmitter-to-recipient integrity in transit. |
  | `Content-Type` Header | MUST be `application/secevent+jwt` | Explicitly signals an RFC 8417 SET payload rather than generic JSON or OAuth tokens. |
  | `Accept` Header | MUST be `application/json` | Ensures structured JSON error responses when transmission or validation fails. |
  | Request Body | Raw compact-serialized JWT representing the SET | No wrapper JSON object; body is the SET itself (`Accept-Language` MAY be included for localized error descriptions). |
  | Success Response | HTTP `202 Accepted` with an **empty** response body | Decouples delivery acknowledgment from asynchronous downstream event processing. |

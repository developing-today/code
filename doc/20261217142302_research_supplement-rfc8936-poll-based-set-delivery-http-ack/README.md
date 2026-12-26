# RFC 8936: Poll-Based Security Event Token (SET) Delivery Using HTTP

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track B (`B400`-`B402`)
- **Primary Source**:
  - IETF RFC 8936 (Proposed Standard, November 2020): https://www.rfc-editor.org/info/rfc8936/

## 1. Scope & Relationship to RFC 8417 and RFC 8935

RFC 8936 defines how a stream of Security Event Tokens (SETs, RFC 8417) is transmitted from a **SET Transmitter** to a **SET Recipient** using recipient-initiated **HTTP POST over TLS**. It is the pull/poll counterpart to RFC 8935 (Push-Based SET Delivery) and is widely used in OpenID Shared Signals Framework (SSF) deployments where recipients sit behind firewalls or prefer controlling their own ingestion cadence.

## 2. Polling Flow & Request Parameters

A SET Recipient sends an HTTP `POST` (`application/json`) to a pre-arranged transmitter poll endpoint. A single poll request both acknowledges previously received SETs and requests the next batch:

- **`ack`** (optional JSON array of strings): List of `jti` (JWT ID) values of SETs that the recipient has successfully validated and retained. Once acknowledged, the transmitter stops redelivering those SETs.
- **`setErrs`** (optional JSON object): Map keyed by `jti` reporting parsing or validation errors (each entry carrying an `err` code and `description`) for SETs the recipient could not accept. Per RFC 8936, `setErrs` MUST NOT be used to report application-level business logic errors unrelated to SET parsing and validation.
- **`maxEvents`** (optional JSON integer): Upper bound on the number of SETs the transmitter may return in this response (`0` permits acknowledge-only requests without fetching new SETs).
- **`returnImmediately`** (optional JSON boolean): Controls short polling vs. long polling (RFC 6202). When `true`, the transmitter responds immediately even if zero SETs are available; when `false`, the transmitter may hold the connection open until one or more SETs become available or a server timeout expires. Transmitters are explicitly permitted to return immediately even when `returnImmediately` is `false`.

## 3. Poll Response Structure & Assurance Semantics

The transmitter responds with HTTP `200 OK` and a JSON object containing:

- **`sets`** (required JSON object): Map of `jti` string to serialized SET string (empty object `{}` when no SETs are available).
- **`moreAvailable`** (optional JSON boolean): Indicates whether additional unacknowledged SETs remain queued at the transmitter beyond those returned in `sets`, allowing the recipient to poll again immediately without waiting for its normal interval.

### Delivery Assurance & Failure Handling

- **At-least-once delivery**: Because a recipient validates and persists received SETs _before_ sending `ack` in a subsequent poll, network failures after `200 OK` cause unacknowledged SETs to be redelivered on the next poll. Recipients must deduplicate by `jti`.
- **Timely acknowledgement**: RFC 8936 requires recipients to acknowledge receipt in a timely fashion so transmitters can reclaim queue state and avoid unbounded redelivery loops.
- **Transport security**: All poll exchanges MUST occur over TLS, with mutual or bearer authentication established out of band between transmitter and recipient.

## 4. Verification Checklist for Spec & Protocol Reviews

- Verify poll clients support `maxEvents: 0` for clean final acknowledgement drains during shutdown.
- Ensure `setErrs` is strictly limited to SET syntax/signature/validation failures and never leaks downstream domain state.
- Confirm deduplication on `jti` is idempotent across repeated redeliveries when an `ack` request times out.
- **At-least-once delivery**: Because a recipient validates and persists received SETs _before_ sending `ack` in a subsequent poll, network failures after `200 OK` cause unacknowledged SETs to be redelivered on the next poll. Recipients must deduplicate by `jti`.

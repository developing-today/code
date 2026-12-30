# IETF RFC 1870: SMTP Service Extension for Message Size Declaration

- **Track / Cells**: Track E (`E787-E789`)
- **Batch**: `21513-b594` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 1870 -- SMTP Service Extension for Message Size Declaration](https://datatracker.ietf.org/doc/html/rfc1870)

## 1. Overview and Motivation

Base SMTP (RFC 5321 / RFC 821) provides no mechanism for a client to learn a server's maximum acceptable message size before transmitting the full message body via `DATA`, nor for the client to declare an estimated message size up front. Without size negotiation, a client can waste bandwidth transferring a large payload only to receive a `552` rejection after the terminating `<CRLF>.<CRLF>`.

IETF RFC 1870 (obsoleting RFC 1653) defines the `SIZE` Extended SMTP (ESMTP) service extension so servers can advertise a fixed maximum message size in the `EHLO` response and clients can declare estimated message sizes on the `MAIL FROM` command.

## 2. Protocol Mechanics

### 2.1 EHLO Keyword Advertisement

A compliant SMTP server advertises support in its multi-line `EHLO` response using the keyword `SIZE` followed by an optional non-negative decimal integer:

- `250-SIZE 26214400`: The server enforces a fixed maximum message size of 26,214,400 octets (25 MiB).
- `250-SIZE` or `250-SIZE 0`: The server supports the `SIZE` parameter on `MAIL FROM` but declares no fixed maximum message size (limits may still be enforced dynamically based on available spool space).

### 2.2 `MAIL FROM` Parameter Syntax

When the server advertises `SIZE`, the client may append `SIZE=<size-value>` to the `MAIL FROM` command:

```text
MAIL FROM:<sender@example.com> SIZE=1048576
```

- `<size-value>` is an estimate of the message size in octets, counting all header and body octets plus the `<CRLF>` line terminators (excluding transparency dot-stuffing and the final `<CRLF>.<CRLF>`).
- The estimate is intentionally an upper bound or close approximation so clients performing on-the-fly encoding or line-ending canonicalization do not fail on minor byte deltas.
- Per RFC 1870 Section 4, extending `MAIL FROM` increases the maximum permitted `MAIL` command line length by 26 octets (to accommodate ` SIZE=` plus up to 20 digits).

## 3. Reply Codes and Rejection Semantics

RFC 1870 distinguishes permanent policy rejections from transient resource exhaustion:

| Reply Code | Meaning                                                     | Client Handling                                        |
| :--------- | :---------------------------------------------------------- | :----------------------------------------------------- |
| `250`      | Estimated size accepted                                     | Proceed to `RCPT TO` and `DATA`                        |
| `452`      | Insufficient system storage (transient)                     | Retain message in queue and retry later                |
| `552`      | Message size exceeds fixed maximum message size (permanent) | Do not retry; generate non-delivery notification (DSN) |
| `501`      | Syntax error in `SIZE` parameter value                      | Fix client formatting; do not retry unchanged          |

Important enforcement nuance: accepting `MAIL FROM` with a `SIZE=` estimate does not waive enforcement during `DATA`. If the actual transmitted message exceeds the server's fixed limit or exhausts spool storage, the server still rejects after `DATA` with `552` or `452`.

## 4. Interaction with Other ESMTP Extensions

- **8BITMIME (RFC 6152) and BINARYMIME / CHUNKING (RFC 3030)**: The declared `SIZE=` value reflects the size of the message as transmitted in the selected body encoding (e.g., after any 7-bit Base64/quoted-printable downgrade if the server lacks `8BITMIME`).
- **PIPELINING (RFC 2920)**: Clients may pipeline `MAIL FROM:<...> SIZE=<n>` with `RCPT TO` commands, but must handle a `552`/`452` response to `MAIL FROM` gracefully by discarding subsequent pipelined `RCPT` failures and issuing `RSET`.
- **DSN (RFC 3461)**: Combined with `RET=HDRS` and enhanced status codes (`5.3.4` message too big for system, `4.3.1` mail system full), `SIZE` allows fast, bandwidth-sparing bounce generation.

## 5. Operational and Engineering Relevance

- **Admission control before payload transfer**: Declaring size metadata in control-plane envelopes before streaming large bodies is a foundational pattern applicable to RPC, blob-upload, and mail relay pipelines.
- **Permanent vs. transient error separation**: Clearly distinguishing fixed quota violations (`552`, non-retryable) from transient storage pressure (`452`, retryable with backoff) prevents retry storms against full queues.

## 6. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc1870`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.

# IETF RFC 4954: SMTP Service Extension for Authentication (`AUTH`)

- Story: `developing-today/code#21513` (Track E, cells `E781-E783`; parent `#18437`, epic `#20785`)
- Primary Source: IETF RFC 4954, "SMTP Service Extension for Authentication", July 2007 (`https://datatracker.ietf.org/doc/html/rfc4954`; obsoletes RFC 2554)
- Supporting References: IETF RFC 4422 (SASL), IETF RFC 5321 (SMTP), IETF RFC 6409 (Message Submission), IETF RFC 8314 (Cleartext Considered Obsolete)

## 1. Purpose and Capability Advertisement

RFC 4954 defines the `AUTH` SMTP service extension, allowing an SMTP client (typically an MUA connecting to an MSA on port 587 or 465) to authenticate its identity to the server using any registered **SASL** mechanism (e.g., `PLAIN`, `EXTERNAL`, `SCRAM-SHA-256`, `XOAUTH2`).

After `EHLO`, the server advertises supported SASL mechanisms as a space-separated list:

```text
250-mail.example.com
250-STARTTLS
250-8BITMIME
250 AUTH PLAIN SCRAM-SHA-256
```

Security rule: Servers SHOULD NOT advertise plaintext mechanisms (`PLAIN`, `LOGIN`) until an active TLS layer is negotiated (either implicit TLS on port 465 or `STARTTLS` followed by a fresh `EHLO`).

## 2. `AUTH` Command and SASL Exchange State Machine

```text
AUTH <mechanism> [<initial-response>]
```

1. **Initial Response**: Optional base64-encoded client-first SASL payload. To send a zero-length initial response (distinct from omitting it), the client sends a single `=`.
2. **Server Challenge (`334`)**: Server replies `334 <base64-challenge>` (or `334 ` for an empty challenge).
3. **Client Response**: Client replies with `<base64-response><CRLF>`, or `*<CRLF>` to abort the authentication exchange (server MUST respond `501`).
4. **Completion**:
   - `235 2.7.0 Authentication successful` -- session transitions to authenticated state.
   - Only **one** successful `AUTH` is permitted per SMTP session; attempting `AUTH` again after success yields `503`.
   - `AUTH` is forbidden inside a mail transaction (between `MAIL FROM` and `DATA` completion / `RSET`).
   - If the SASL mechanism negotiates a security layer, the client MUST re-issue `EHLO` and discard prior capabilities.

## 3. Essential Reply Codes (RFC 4954 + RFC 3463)

| Code  | Enhanced | Meaning                                              |
| ----- | -------- | ---------------------------------------------------- |
| `235` | `2.7.0`  | Authentication succeeded                             |
| `334` | --       | Base64-encoded SASL server challenge                 |
| `432` | `4.7.12` | Password transition needed                           |
| `454` | `4.7.0`  | Temporary authentication failure (retry later)       |
| `504` | `5.5.4`  | Unrecognized or unsupported authentication mechanism |
| `530` | `5.7.0`  | Authentication required before `MAIL FROM`           |
| `534` | `5.7.9`  | Authentication mechanism is too weak for policy      |
| `535` | `5.7.8`  | Authentication credentials invalid                   |
| `538` | `5.7.11` | Encryption (TLS) required for requested mechanism    |

## 4. `MAIL FROM` `AUTH=` Parameter

RFC 4954 also adds an optional `AUTH=<xtext>` parameter to `MAIL FROM` allowing an authenticated relay to assert the original authenticated sender identity (or `AUTH=<>` when unknown/untrusted). Servers MUST ignore or strip untrusted `AUTH=` assertions unless the submitting client is explicitly authorized to act as a trusted relay.

## 5. Relevance to `developing-today/code`

When implementing or auditing outbound transactional email clients in `developing-today/code` services: (1) enforce TLS before `AUTH PLAIN`/`SCRAM-SHA-256`, (2) classify `454` as retryable vs. `530`/`535`/`538` as terminal credential/policy failures, and (3) never log base64 `AUTH` payloads since `PLAIN` base64 encodes raw credentials in cleartext.

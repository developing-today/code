# Research Supplement: RFC 6531 -- SMTP Extension for Internationalized Email (`SMTPUTF8`)

- **Track / Cells**: Track E (`E754-E756`)
- **Batch**: `21513-b568` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [RFC 6531: SMTP Extension for Internationalized Email](https://www.rfc-editor.org/info/rfc6531/) (J. Yao, W. Mao; Standards Track; February 2012; obsoletes RFC 5336)
  - [RFC Editor EAI Subject Index](https://www.rfc-editor.org/subjects/eai/)

## 1. Purpose and Service Extension Registration

RFC 6531 specifies the SMTP transport extension (`SMTPUTF8`) for transmitting and delivering email messages that carry internationalized (UTF-8) mailbox addresses or internationalized header fields as defined in RFC 6532.

- **Service extension name**: `Internationalized Email`
- **EHLO keyword**: `SMTPUTF8`
- **EHLO parameters**: None defined; an `EHLO` response MUST NOT contain parameters for `SMTPUTF8`, and a server advertising `SMTPUTF8` MUST be fully compliant with RFC 6531.
- **No new SMTP verbs**: The extension modifies existing command parameters rather than adding new commands.

## 2. Protocol Mechanics and Command Extensions

### 2.1 `MAIL`, `RCPT`, `VRFY`, and `EXPN`

- **`MAIL` command**: Adds an optional, valueless `SMTPUTF8` parameter indicating that the client is SMTPUTF8-aware and that the envelope or message may contain UTF-8. The maximum `MAIL` command line length is increased by 10 characters to accommodate the `SMTPUTF8` parameter.
- **Reverse-path and forward-path**: `MAIL` (reverse-path) and `RCPT` (forward-path) mailbox addresses are extended to allow Unicode characters encoded in UTF-8 (RFC 3629).
- **`VRFY` and `EXPN` commands**: Each gains an optional, valueless `SMTPUTF8` parameter signaling that the client can accept UTF-8 encoded Unicode characters in replies.

### 2.2 Mandatory `8BITMIME` Dependency and Message Body Rules

- **Mandatory `8BITMIME`**: Servers offering `SMTPUTF8` MUST also implement and advertise the `8BITMIME` extension (RFC 6152), ensuring 8-bit clean transport for UTF-8 headers and bodies.
- **Message body and headers**: Message header and body extensions follow RFC 6532 (Internationalized Email Headers).

### 2.3 Submission, LMTP, and Trace Fields

- `SMTPUTF8` is valid on the mail submission port (RFC 6409) and with the Local Mail Transfer Protocol (LMTP, RFC 2033).
- When `SMTPUTF8` is used, `Received:` trace fields record the appropriate `SMTPUTF8` `WITH` protocol clause registered via IANA (extending RFC 3848), preserving end-to-end transport observability.

## 3. Operational Takeaways for Mail Transport Implementations

1. **Strict capability enforcement**: Clients must only send UTF-8 envelope addresses or RFC 6532 headers after observing `SMTPUTF8` in the server's `EHLO` response; otherwise delivery must fail cleanly (or follow RFC 6533 DSN rules) rather than emitting raw 8-bit octets to an ASCII-only MTA.
2. **Buffer sizing**: Parsers enforcing RFC 5321 command-line length limits must account for the +10-character allowance on `MAIL` lines carrying `SMTPUTF8`.
3. **End-to-end EAI chain**: Reliable internationalized mail requires coordinated support across submission (RFC 6409 + RFC 6531), transport (`8BITMIME` + `SMTPUTF8`), header formatting (RFC 6532), DSNs (RFC 6533), and retrieval (IMAP/POP3 UTF-8).

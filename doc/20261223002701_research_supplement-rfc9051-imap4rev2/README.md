# Research Supplement: RFC 9051 -- IMAP4rev2

- **Batch**: `21513-b559` (Track C, items `C742-C744`)
- **Primary References**:
  - [RFC 9051 Info Page](https://www.rfc-editor.org/info/rfc9051/)
  - [RFC 9051 Full Specification](https://www.rfc-editor.org/rfc/rfc9051.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Protocol Scope and Replacement of IMAP4rev1

RFC 9051 (published August 2021) specifies the Internet Message Access Protocol Version 4rev2 (IMAP4rev2) and obsoletes RFC 3501 (IMAP4rev1). IMAP4rev2 allows a client to access and manipulate electronic mail messages stored on a server, addressing individual messages either by mutable message sequence numbers or by persistent unique identifiers (UIDs). Like IMAP4rev1, IMAP4rev2 intentionally excludes message submission; outgoing mail posting is handled separately by the Message Submission protocol (RFC 6409). Appendix E of RFC 9051 catalogs 30 explicit changes relative to RFC 3501.

## 2. Wire Framing, Pipelining, and Asynchronous Server Push

IMAP4rev2 uses a line-oriented CRLF-terminated protocol consisting of tagged client commands, untagged server data responses, command continuation requests, and tagged completion responses. Because each client command carries a distinct tag, clients may pipeline multiple commands in flight without waiting for prior tagged completions, subject to command-ordering constraints. Conversely, clients must be prepared to accept untagged server responses at any time. This asynchronous contract underpins push-style mailbox updates via `IDLE` alongside `EXISTS`, `EXPUNGE`, and `FETCH` untagged notifications; RFC 9051 directs clients using `IDLE` to reissue the command at least every 29 minutes to prevent inactivity timeouts.

## 3. Transport Security and Hardening Requirements

RFC 9051 aligns transport security with RFC 8314 by treating TLS as mandatory for operational deployments, supporting both implicit TLS on port 993 and explicit `STARTTLS` upgrade on port 143. When upgrading a cleartext connection via `STARTTLS`, implementations must purge any buffered plaintext input received prior to TLS negotiation to prevent plaintext command-injection attacks. The specification also highlights authentication hardening, recommending rate limiting and operational defenses against brute-force and password-spraying attacks.

## 4. Relevance to developing-today/code

For stateful network protocols and mailbox or event-stream synchronization layers in `developing-today/code`, RFC 9051 provides a concrete reference pattern for:

1. Separating mutable sequence indices from immutable UIDs for safe concurrent state reconciliation.
2. Enforcing strict buffer-discard boundaries across protocol security upgrades (`STARTTLS`-style transitions).
3. Bounding long-lived push subscriptions with explicit periodic renewal intervals (the 29-minute `IDLE` refresh ceiling).

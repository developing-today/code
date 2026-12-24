# Research Supplement: RFC 7888 -- IMAP4 Non-synchronizing Literals (`LITERAL+` and `LITERAL-`)

- **Batch**: `21513-b442` (`code-producer-seat`)
- **Cells**: `C586-C588` (Track C -- IMAP / Messaging Protocol Specifications)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 7888: IMAP4 Non-synchronizing Literals](https://www.rfc-editor.org/info/rfc7888/) (A. Melnikov, IETF ART Area / IMAPAPND WG, Proposed Standard, May 2016; DOI `10.17487/RFC7888`)
  - [RFC 2088: IMAP4 non-synchronizing literals](https://www.rfc-editor.org/info/rfc2088/) (J. Myers, January 1997; obsoleted by RFC 7888)

## 1. Scope and Protocol Purpose

RFC 7888 specifies two IMAP4 extensions -- **`LITERAL+`** and **`LITERAL-`** -- that introduce an alternate literal syntax ("non-synchronizing literals") allowing clients to transmit literal octets immediately without waiting for the server's `+` command continuation request. RFC 7888 obsoletes RFC 2088, updates IANA capability registrations, clarifies interactions with `BINARY` and `MULTIAPPEND` (RFC 3502), and adds the size-bounded `LITERAL-` capability to reduce server-side memory and bandwidth exhaustion risks.

## 2. Normative Semantics (`LITERAL+` vs `LITERAL-`)

| Capability | Permitted Non-Synchronizing Literal Size        | Primary Trade-Off                                                                                                                               |
| ---------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `LITERAL+` | Unbounded in all IMAP commands                  | Eliminates round trips for large uploads (e.g., `APPEND`), but increases server DoS exposure when rejecting oversized literals.                 |
| `LITERAL-` | Strictly `<= 4096` bytes (`4096` bytes or less) | Eliminates round trips for small literals (search strings, credentials, mailbox names) while forcing synchronizing literals for large payloads. |

### Rejection Handling for Non-Synchronizing Literals

When a server rejects a command containing a non-synchronizing literal, RFC 7888 highlights two concrete operational paths:

1. **Drain and Reject**: Read the declared octet count of the non-synchronizing literal and reject the command (the server may transmit the tagged `BAD`/`NO` response before finishing the read, though draining large payloads wastes bandwidth).
2. **Terminate Connection**: Send an untagged `BYE` response explaining the rejection (optionally paired with an `ALERT` response code) and close the TCP connection, forcing the client to reconnect or surface the error.

## 3. Extension Interactions and Security Boundaries

- **MULTIAPPEND (RFC 3502)**: Both `LITERAL+` and `LITERAL-` compose with `MULTIAPPEND` in the same manner, allowing pipelined multi-message appends subject to the `LITERAL-` 4096-byte ceiling.
- **APPENDLIMIT (RFC 7889)**: Clients using synchronizing literals for large `APPEND` payloads allow servers to enforce per-mailbox or server-wide size limits before the client transmits message bodies.
- **Security Considerations**: Non-synchronizing literals can amplify memory and I/O consumption on IMAP servers and serve as a denial-of-service vector; `LITERAL-` partially mitigates this by capping unconfirmed client transmissions at 4096 bytes.
- **IANA Registry**: `LITERAL+` (updated reference) and `LITERAL-` (new registration) are recorded in the IMAP4 capabilities registry (`imap-capabilities`).

## 4. Verification & Design Takeaways for Spec-Gen

- Protocol parsers handling IMAP4 client-to-server streams should distinguish `{N}` (synchronizing) from `{N+}` (non-synchronizing) and enforce the 4096-octet boundary whenever only `LITERAL-` is advertised.
- State-machine tests should cover both drain-then-reject and untagged-`BYE` disconnect paths so clients never desynchronize framing on rejected literals.

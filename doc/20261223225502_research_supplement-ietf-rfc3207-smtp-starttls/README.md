# Research Supplement: IETF RFC 3207 -- SMTP Service Extension for Secure SMTP over TLS (`STARTTLS`)

- **Track / Cells**: Track E (`E799-E801`)
- **Batch**: `21513-b604` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 3207 (February 2002, obsoletes RFC 2487): _SMTP Service Extension for Secure SMTP over Transport Layer Security_: https://www.rfc-editor.org/info/rfc3207/

## 1. Protocol Overview and Capability Advertisement

RFC 3207 defines the `STARTTLS` SMTP service extension (obsoleting RFC 2487), enabling an SMTP client and server to upgrade a plaintext SMTP connection (commonly on port 25 for MTA-to-MTA relay or port 587 for submission) to a TLS-protected channel.

An SMTP server that supports TLS upgrade advertises the `STARTTLS` keyword with no parameters in its multiline `EHLO` response. A client that wishes to negotiate TLS issues the bare command `STARTTLS` with no parameters.

## 2. Server Response Codes to `STARTTLS`

RFC 3207 specifies three primary responses to the `STARTTLS` command:

- `220 Ready to start TLS` -- The server is ready to begin TLS negotiation immediately after this response.
- `501 Syntax error (no parameters allowed)` -- The client supplied unexpected parameters with the `STARTTLS` command.
- `454 TLS not available due to temporary reason` -- TLS cannot be started temporarily; the client must decide whether to continue in plaintext (if permitted by local policy), retry later, or close the connection.

When a server policy requires TLS before permitting mail transactions or authentication, the server may reject non-`EHLO`/`STARTTLS`/`QUIT` commands with `530 Must issue a STARTTLS command first` (or `554` where applicable).

## 3. Section 4.2 State Discard and Re-Issuing `EHLO`

Upon completion of the TLS handshake (Section 4.2, _Result of the STARTTLS Command_):

1. **Mandatory State Discard**: Both client and server **MUST** discard any knowledge obtained prior to the start of the TLS negotiation. The server discards prior client state (such as earlier `EHLO` arguments), and the client discards prior server capability lists obtained before TLS.
2. **Fresh `EHLO` Required**: The client must issue a new `EHLO` command over the newly established TLS channel. The server may advertise a different set of SMTP extensions (for example, `AUTH` mechanisms that were intentionally withheld in plaintext) and MUST NOT advertise `STARTTLS` again once TLS is active.
3. **Pipelining Barrier**: Clients must not pipeline commands after `STARTTLS` prior to completing the TLS handshake, preventing plaintext command injection across the security boundary.

## 4. Security Boundaries and Downgrade Threats

- **Hop-by-hop, not end-to-end**: RFC 3207 explicitly notes that SMTP over TLS protects only a single client-to-server hop, not the full end-to-end delivery path across intermediate relays.
- **Opportunistic downgrade risk**: Because initial `EHLO` advertisement occurs in plaintext, an active on-path attacker can strip the `STARTTLS` keyword from the `EHLO` response or inject a `454` error to force plaintext fallback unless policy mechanisms such as MTA-STS (RFC 8461), DANE, or implicit TLS (RFC 8314 on port 465) enforce TLS and certificate verification.

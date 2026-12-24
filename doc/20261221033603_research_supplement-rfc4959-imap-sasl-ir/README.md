# Research Supplement: RFC 4959 -- IMAP Extension for SASL Initial Client Response (`SASL-IR`)

- **Batch**: `21513-b473` (`offset-producer-seat`, Track C, cells `C628-C630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: R. Siemborski and A. Gulbrandsen, _IMAP Extension for Simple Authentication and Security Layer (SASL) Initial Client Response_, RFC 4959, Standards Track, September 2007 (`https://www.rfc-editor.org/info/rfc4959/`, DOI `https://doi.org/10.17487/RFC4959`)
- **Supporting References**: RFC 3501 (IMAP4rev1), RFC 4422 (SASL), RFC 4616 (PLAIN SASL), RFC 4648 (Base64), RFC 9051 (IMAP4rev2, which folds `SASL-IR` into the base protocol)

## 1. Motivation and Capability Advertisement

In base IMAP4rev1 (RFC 3501), the `AUTHENTICATE <mechanism>` command always requires an extra round-trip: the client sends `AUTHENTICATE PLAIN`, waits for the server's `+ ` command-continuation request, and only then sends its initial Base64-encoded SASL response.

RFC 4959 eliminates this unnecessary round-trip for client-first SASL mechanisms (such as `PLAIN` or OAuth Bearer) by extending `AUTHENTICATE` to accept an optional **initial client response** inline on the command line. Servers supporting this extension advertise the `SASL-IR` capability token in `CAPABILITY` responses (and IMAP4rev2 / RFC 9051 incorporates `SASL-IR` into the base specification).

## 2. Extended `AUTHENTICATE` Syntax and Encoding (Sections 3 & 7)

RFC 4959 extends the RFC 3501 `authenticate` ABNF rule with an optional trailing argument:

```abnf
authenticate = "AUTHENTICATE" SP auth-type [SP (base64 / "=")] *(CRLF base64)
```

Key protocol rules:

1. **Base64 encoding**: As with any IMAP SASL client response, the initial client response **MUST** be Base64-encoded per RFC 4648 Section 4 without embedded line breaks.
2. **Zero-length initial response**: A zero-length initial client response is encoded as a single equals sign (`"="`), distinguishing an empty initial response from the omission of the optional argument.
3. **Client gating**: Clients **MUST NOT** send an initial client response unless the server has advertised `SASL-IR` (or IMAP4rev2) and the chosen SASL mechanism supports an initial client response per RFC 4422.
4. **Error handling**: If the server rejects the initial response or does not recognize the mechanism, it returns a tagged `NO` or `BAD` response directly (or, for mechanisms that return a final error challenge such as SASL OAuth, sends a continuation challenge followed by client acknowledgment before final tagged `NO`).

## 3. Security Considerations (Section 6)

- Sending credentials in an initial client response (e.g., `AUTHENTICATE PLAIN <base64>`) transmits authentication material in the very first command packet. Implementations should protect such exchanges with TLS (e.g., implicit TLS or `STARTTLS`) and avoid logging raw `AUTHENTICATE` command lines containing Base64 credentials.

## 4. Relevance to Protocol Parser and Client/Server Specs

For IMAP parser and state-machine verification (`developing-today/code`):

- Parse both `AUTHENTICATE <mech>` and `AUTHENTICATE <mech> <base64|"=">`, distinguishing `"="` (empty initial response) from absent argument.
- Verify that clients suppress the inline initial response when `SASL-IR` is absent from server capabilities and fall back to the RFC 3501 `+ ` continuation handshake.

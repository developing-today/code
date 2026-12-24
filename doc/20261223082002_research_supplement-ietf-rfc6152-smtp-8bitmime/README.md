# IETF RFC 6152 (STD 71): SMTP Service Extension for 8-bit MIME Transport

- **Batch**: `21513-b587` (`Track E`, cells `E778-E780`)
- **Primary References**:
  - IETF RFC 6152 / STD 71 (Internet Standard, March 2011, J. Klensin, N. Freed, M. Rose, D. Crocker Ed.; obsoletes RFC 1652): `https://www.rfc-editor.org/info/rfc6152/`
  - STD 71 Index: `https://www.rfc-editor.org/info/std71/`

## Scope and Protocol Purpose

Base SMTP (`RFC 5321`) restricts message body octets to 7-bit US-ASCII (`0x00..0x7F`) with line-length limits. RFC 6152 (`STD 71`) standardizes the `8BITMIME` SMTP and Submit service extension so mail transfer agents (MTAs) can relay MIME message bodies containing 8-bit octets (`0x80..0xFF`) natively without forcing Quoted-Printable or Base64 encoding on every hop. Importantly, RFC 6152 explicitly preserves SMTP line-length and CRLF framing rules -- it does **not** permit unencoded arbitrary binary transfer (which requires `RFC 3030` `CHUNKING` + `BINARYMIME`).

## Extension Framework and Syntax

RFC 6152 defines the `8bit-MIMEtransport` extension with six normative properties:

| Element                | Specification                                             |
| ---------------------- | --------------------------------------------------------- |
| Service Extension Name | `8bit-MIMEtransport`                                      |
| EHLO Keyword           | `8BITMIME` (takes no EHLO parameters)                     |
| Additional SMTP Verbs  | None                                                      |
| `MAIL FROM` Parameter  | Optional `BODY=<body-value>` parameter                    |
| ABNF (`RFC 5234`)      | `body-value = "7BIT" / "8BITMIME"`                        |
| IANA Registry          | Registered in SMTP Service Extensions for SMTP and Submit |

## Client/Server Transaction Flow

1. **Capability Discovery**: Client issues `EHLO`; a supporting server advertises `250-8BITMIME`.
2. **Envelope Declaration**: Client specifies `MAIL FROM:<sender> BODY=8BITMIME` (or `BODY=7BIT`).
3. **Data Transfer**: Server accepts recipients and responds `354 Send 8BITMIME message, ending in CRLF.CRLF.` to `DATA`; the message still terminates with standard dot-stuffed `CRLF.CRLF`.
4. **7-Bit Downgrade Requirement**: When an MTA holding an `8BITMIME` message must relay to a next-hop server that does not advertise `8BITMIME`, it must either convert the 8-bit MIME body parts to a 7-bit content-transfer-encoding (Quoted-Printable or Base64) or bounce the message as undeliverable.

## Security and Operational Notes

RFC 6152 notes that because MIME semantics are transport-neutral, advertising `8BITMIME` introduces no additional malware-dissemination vector beyond unextended 7-bit SMTP. However, cryptographic signature schemes (such as DKIM) can break if an intermediate relay performs a 7-bit downgrade conversion after signing, making end-to-end `8BITMIME` support or conservative 7-bit transfer encoding important for signed mail pipelines.

# IETF RFC 3030: SMTP Service Extensions for Transmission of Large and Binary MIME Messages

- **Batch**: `21513-b585` (`Track E`, cells `E775-E777`)
- **Primary Reference**:
  - IETF RFC 3030 (Standards Track, December 2000, G. Vaudreuil; obsoletes RFC 1830): `https://www.rfc-editor.org/info/rfc3030/`

## Scope and Motivation

Classic SMTP (`DATA` command) requires byte-stuffing leading dots (`CRLF.CRLF` termination) and scanning every octet of a message stream, which imposes significant CPU overhead on large messages and prevents raw binary MIME payloads from transiting unencoded. RFC 3030 defines two complementary ESMTP service extensions -- `CHUNKING` and `BINARYMIME` -- that replace dot-stuffed `DATA` framing with explicit length-prefixed chunks and permit raw binary MIME transmission.

## The `CHUNKING` Service Extension and `BDAT` Verb

- **EHLO Keyword**: `CHUNKING` (no parameters).
- **New SMTP Verb (`BDAT`)**: Serves as a direct alternative to the `DATA` command.
- **Arguments**: `BDAT <chunk-size> [LAST]`
  1. `<chunk-size>`: Decimal integer giving the exact length in octets of the immediately following data chunk.
  2. `LAST` (optional): Indicates that this chunk is the final chunk of the message.
- **Framing Benefit**: Because the receiver reads an exact octet count instead of scanning for `CRLF.CRLF`, neither sender nor receiver needs to perform dot-stuffing/unstuffing, and `BDAT` commands can be pipelined alongside `RFC 2920` SMTP Command Pipelining to reduce round-trip latency.

## The `BINARYMIME` Service Extension

- **EHLO Keyword**: `BINARYMIME` (no parameters).
- **Mandatory Dependency**: `BINARYMIME` can ONLY be used when the server also advertises `CHUNKING`.
- **`MAIL FROM` Parameter**: Extends the `BODY=` parameter (originally introduced for `8BITMIME`) with a new value: `BODY=BINARYMIME`.
- **Downgrade / Conversion Requirements**: If a relay holding a `BINARYMIME` message must forward it to a next-hop server that does not advertise `BINARYMIME`, the relay must convert the message to valid 7bit or 8bit MIME:
  1. The conversion MUST cause no loss of information, applying MIME content-transfer-encodings (such as Base64 or Quoted-Printable) as needed.
  2. The resulting message MUST be valid 7bit or 8bit MIME and MUST NOT introduce nested Base64 or Quoted-Printable encodings.

## Comparison: Classic `DATA` vs. `CHUNKING` (`BDAT`) vs. `BINARYMIME`

| Mechanism           | EHLO Keyword(s)           | Framing Delimiter                        | Binary Octets Allowed       | Pipelining Friendly                 |
| ------------------- | ------------------------- | ---------------------------------------- | --------------------------- | ----------------------------------- |
| Classic SMTP `DATA` | None                      | `CRLF.CRLF` with dot-stuffing            | No (7bit lines)             | Partial (sync barrier after `DATA`) |
| `CHUNKING`          | `CHUNKING`                | Explicit octet count (`BDAT <n> [LAST]`) | With `BINARYMIME`           | Yes (`RFC 2920` pipelining)         |
| `BINARYMIME`        | `CHUNKING` + `BINARYMIME` | `BDAT <n> [LAST]` + `BODY=BINARYMIME`    | Yes (arbitrary binary MIME) | Yes                                 |

## Operational Notes

Mail relays supporting `CHUNKING` must enforce message-size limits cumulatively across all `BDAT` chunks up to `LAST`, reject `BODY=BINARYMIME` if `CHUNKING` is absent, and ensure strict MIME-structure parsing when performing lossless downgrade conversions to 7bit/8bit hops.

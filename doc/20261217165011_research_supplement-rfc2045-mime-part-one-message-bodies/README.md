# RFC 2045: MIME Part One -- Format of Internet Message Bodies

- **Track / Cells**: Track C (`C406`, `C407`, `C408`)
- **Batch**: `21513-b307`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc2045/

## Specification Metadata

- **Published**: November 1996 (N. Freed, N. Borenstein), Draft Standard
- **Obsoletes**: RFC 1521, RFC 1522, RFC 1590 (which revised RFC 1341 and RFC 1342)
- **MIME Series Context**: Part One of the five-part MIME specification (RFC 2045 body format, RFC 2046 media types, RFC 2047 header extensions, RFC 2048 registration procedures, RFC 2049 conformance criteria).

## Core Entity Model and Data Domains (Section 2)

MIME structures messages recursively using **entities** (either a top-level message or a **body part** inside a `multipart` entity). RFC 2045 defines three transport data domains:

- **7bit data (Section 2.7)**: Lines of 998 octets or fewer between `CRLF` separators, using only US-ASCII octets (`1..127`) with no bare `CR`, bare `LF`, or `NUL` octets.
- **8bit data (Section 2.8)**: Lines of 998 octets or fewer between `CRLF` separators, permitting octets with the high bit set (`128..255`), still prohibiting bare `CR`/`LF` and `NUL`.
- **Binary data (Section 2.9)**: Arbitrary sequences of octets with no line-length or byte-value restrictions.

## MIME Header Fields

- **`MIME-Version` (Section 4)**: Mandatory top-level header (`MIME-Version: 1.0`) signaling MIME conformance.
- **`Content-Type` (Section 5)**: Declares `type "/" subtype *(";" parameter)`.
  - A **subtype is mandatory** -- there are no default subtypes.
  - Top-level `type`, `subtype`, and parameter **names** are case-insensitive (`TEXT`, `Text`, and `TeXt` are equivalent). Parameter **values** are normally case-sensitive unless specified otherwise by the media type.
  - Default when omitted (Section 5.2): `text/plain; charset=us-ascii`.
- **`Content-Transfer-Encoding` (Section 6)**: Declares either a transport domain indicator (`7bit`, `8bit`, `binary`) or a reversible wire encoding (`quoted-printable`, `base64`) applied to the canonical form of the entity body.
- **`Content-ID` (Section 7)** and **`Content-Description` (Section 8)**: Optional headers providing globally unique entity identifiers (matching `msg-id` syntax) and human-readable descriptions.

## Wire Encodings (Sections 6.7 and 6.8)

- **Quoted-Printable (Section 6.7)**: Designed for mostly printable US-ASCII text with occasional non-ASCII or control octets. Non-safe octets encode as `=XX` (uppercase hex), lines are capped at 76 characters, and a trailing `=` at the end of a line denotes a non-significant **soft line break** removed during decoding.
- **Base64 (Section 6.8)**: Designed for arbitrary binary payloads. Encodes 24-bit input groups into four 6-bit printable ASCII characters (`A-Z`, `a-z`, `0-9`, `+`, `/`), padded with `=`, with encoded lines wrapped at 76 characters maximum.

## Parser Implementation Checklist

1. Treat `Content-Type` type, subtype, and parameter attribute names case-insensitively while preserving parameter value case.
2. Reject or flag missing subtypes rather than inventing a fallback subtype.
3. Strip soft line breaks (`=` followed immediately by `CRLF`) during Quoted-Printable decoding, and ignore whitespace outside the Base64 alphabet when decoding strictly per Section 6.8.
4. Distinguish transport domain labels (`7bit`, `8bit`, `binary`) from active transfer encodings (`quoted-printable`, `base64`) -- the former require no decoding step.

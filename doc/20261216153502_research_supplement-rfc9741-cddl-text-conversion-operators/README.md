# RFC 9741: CDDL Additional Control Operators for the Conversion and Processing of Text

- **Batch**: `21513-b257` (`Track C`, cells `C340`-`C342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Overview and Evolution Beyond RFC 8610 / RFC 9165

Published as a Proposed Standard in March 2025 by Carsten Bormann, **RFC 9741** (_Concise Data Definition Language (CDDL): Additional Control Operators for the Conversion and Processing of Text_) extends CDDL's control-operator mechanism (RFC 8610 Section 3.8, previously extended by RFC 9090 and RFC 9165). Many protocol schemas model data whose logical payload is a byte string, integer, or structured value, yet transport it inside a text string (for example, base64url-encoded keys, hex digests, decimal integers in JSON, or stringified JSON payloads). RFC 9741 standardizes an opinionated, generally applicable set of control operators for specifying those text representations cleanly in CDDL.

## 2. Control Operators Defined in RFC 9741 (Table 1)

In CDDL control expressions `target .op controller`, `t` denotes the left-hand target type and `c` denotes the right-hand controller type:

| Control Operator(s)            | Target (`t`)      | Controller (`c`) | Purpose                                                                                                                                  |
| ------------------------------ | ----------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `.b64u`, `.b64c`               | `text`            | `bytes`          | Strict Base64url (`b64u`) and classic Base64 (`b64c`) text representation of byte strings.                                               |
| `.b64u-sloppy`, `.b64c-sloppy` | `text`            | `bytes`          | Sloppy-tolerant Base64url and classic Base64 variants (accepting non-canonical padding/bits where required for legacy interoperability). |
| `.hex`, `.hexlc`, `.hexuc`     | `text`            | `bytes`          | Base16 (hexadecimal) text representation of byte strings (case-insensitive `.hex`, lowercase `.hexlc`, uppercase `.hexuc`).              |
| `.b32`, `.h32`                 | `text`            | `bytes`          | Base32 (`.b32`) and Base32hex (`.h32`) text representation of byte strings.                                                              |
| `.b45`                         | `text`            | `bytes`          | Base45 text representation of byte strings (commonly used in QR-code payloads).                                                          |
| `.base10`                      | `text`            | `int`            | Base-10 decimal text representation of integer numbers (for example, 64-bit integers encoded as strings in JSON).                        |
| `.printf`                      | `text`            | `array`          | Printf-style formatted text representation derived from a format string and data-item arguments.                                         |
| `.json`                        | `text`            | `any`            | Text representation of an embedded JSON value matching the controller CDDL type.                                                         |
| `.join`                        | `text` or `bytes` | `array`          | Constructs a text string or byte string by concatenating elements from a controller array of components.                                 |

## 3. Design Philosophy and Regex Alignment

- **Opinionated Selection**: RFC 9741 intentionally defines a frugal, opinionated set of operators targeting the most common wire-format encodings rather than every conceivable variant, while explicitly leaving the IANA registry open to future registrations.
- **I-Regexp Alignment (RFC 9485)**: Any regular expressions referenced in RFC 9741 conform to RFC 9485 (I-Regexp), ensuring interoperable behavior across CDDL validation engines.
- **Separation of Text and Byte Strings**: Consistent with RFC 8610 and RFC 9165, `.join` operates over either `text` or `bytes` targets without blurring the boundary between UTF-8 text strings and raw byte strings.

## 4. Practical Schema Benefits

1. **Replace Brittle Hex/Base64 Regexes**: Specifying `digest = text .hexlc (bytes .size 32)` validates both exact hex casing and decoded octet length in one readable rule instead of hand-crafted regex character classes.
2. **Typed Embedded JSON**: Using `payload = text .json my-inner-struct` lets CDDL validators check nested JSON-in-string fields structurally rather than leaving them as opaque `tstr`.

## 5. Primary References

- RFC 9741: _Concise Data Definition Language (CDDL): Additional Control Operators for the Conversion and Processing of Text_ (March 2025): https://www.rfc-editor.org/info/rfc9741/
- IETF Datatracker draft record (`draft-ietf-cbor-cddl-more-control`): https://datatracker.ietf.org/doc/draft-ietf-cbor-cddl-more-control/07/

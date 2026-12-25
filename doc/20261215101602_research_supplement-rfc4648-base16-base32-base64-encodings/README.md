# RFC 4648: The Base16, Base32, and Base64 Data Encodings

- **Track / Cells**: Track C (`C265`, `C266`, `C267`)
- **Batch**: `21513-b201` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Standardized Alphabets and Bit Quanta

RFC 4648 (obsoleting RFC 3548) standardizes five binary-to-text encodings and documents historical interoperability discrepancies:

| Encoding    | Bits / Char | Quantum (Input -> Output)     | Alphabet Highlights                                 |
| ----------- | ----------- | ----------------------------- | --------------------------------------------------- |
| `base64`    | 6           | 3 octets (24 bits) -> 4 chars | `A-Z`, `a-z`, `0-9`, `+`, `/` (pad `=`)             |
| `base64url` | 6           | 3 octets (24 bits) -> 4 chars | Replaces `+`/`/` with `-`/`_` for URLs & filenames  |
| `base32`    | 5           | 5 octets (40 bits) -> 8 chars | `A-Z`, `2-7` (case-insensitive; omits `0,1,8,9`)    |
| `base32hex` | 5           | 5 octets (40 bits) -> 8 chars | `0-9`, `A-V` (preserves lexicographical sort order) |
| `base16`    | 4           | 1 octet (8 bits) -> 2 chars   | `0-9`, `A-F` (no padding needed)                    |

## 2. Interoperability Rules and Canonical Decoding

- **No implicit line wrapping (Section 3.1)**: Unlike MIME Content-Transfer-Encoding (which wraps at 76 characters), RFC 4648 encodings do **not** insert line feeds unless explicitly mandated by a referencing protocol.
- **Padding (`=`, Section 3.2)**: `base64` / `base64url` outputs are padded with `=` to a multiple of 4 characters (1 remaining octet -> `==`; 2 remaining octets -> `=`); `base32` / `base32hex` pad to a multiple of 8 characters. Referencing specifications may explicitly omit padding (common with `base64url` in JWT/JWS).
- **Non-alphabet characters (Section 3.3)**: Implementations MUST reject encoded data containing characters outside the chosen alphabet unless a referencing specification explicitly permits ignoring them (for example, whitespace).
- **Canonical encoding (Section 3.5)**: When the final input quantum leaves trailing unused bits in the last encoded character, encoders MUST set those pad bits to zero. Security-sensitive protocols SHOULD reject non-zero pad bits to eliminate covert channels and malleability (multiple encoded strings decoding to the same byte sequence).

## 3. Primary Sources

- RFC 4648 -- The Base16, Base32, and Base64 Data Encodings: https://www.rfc-editor.org/info/rfc4648/
  | Encoding | Bits / Char | Quantum (Input -> Output) | Alphabet Highlights |
  | --- | --- | --- | --- |
  | `base64` | 6 | 3 octets (24 bits) -> 4 chars | `A-Z`, `a-z`, `0-9`, `+`, `/` (pad `=`) |
  | `base64url` | 6 | 3 octets (24 bits) -> 4 chars | Replaces `+`/`/` with `-`/`_` for URLs & filenames |
  | `base32` | 5 | 5 octets (40 bits) -> 8 chars | `A-Z`, `2-7` (case-insensitive; omits `0,1,8,9`) |
  | `base32hex` | 5 | 5 octets (40 bits) -> 8 chars | `0-9`, `A-V` (preserves lexicographical sort order) |
  | `base16` | 4 | 1 octet (8 bits) -> 2 chars | `0-9`, `A-F` (no padding needed) |

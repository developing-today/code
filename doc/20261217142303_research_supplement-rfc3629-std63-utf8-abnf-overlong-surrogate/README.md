# RFC 3629 (STD 63): UTF-8 Byte Sequences, Overlong/Surrogate Rejection, and BOM Guidance

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track C (`C400`-`C402`)
- **Primary Source**:
  - F. Yergeau, _UTF-8, a transformation format of ISO 10646_, IETF STD 63 / RFC 3629 (November 2003, obsoletes RFC 2279): https://www.rfc-editor.org/info/rfc3629

## 1. Core Design Properties & Range Restriction

RFC 3629 (STD 63) standardizes UTF-8 as the Internet protocol encoding for Unicode scalar values across `U+0000` through `U+10FFFF` (matching the UTF-16 accessible range and obsoleting RFC 2279's 5- and 6-byte sequences):

- **US-ASCII transparency**: Code points `U+0000..U+007F` encode as single bytes `0x00..0x7F`; continuation bytes (`0x80..0xBF`) never collide with ASCII bytes.
- **Self-synchronizing**: Character boundaries can be located from any offset in a byte stream, and the leading octet determines sequence length (1 to 4 octets).
- **Never-appearing octets**: Bytes `0xC0`, `0xC1`, and `0xF5..0xFF` can NEVER appear in valid UTF-8.
- **Lexicographical preservation**: Unsigned byte-order comparison of valid UTF-8 strings matches code-point order (UTF-32 order).

## 2. Normative Byte-Sequence Ranges (ABNF, Section 4)

Every Unicode scalar value has exactly one valid UTF-8 encoding:

| Length | Code Point Range       | Byte 1     | Byte 2     | Byte 3     | Byte 4     |
| ------ | ---------------------- | ---------- | ---------- | ---------- | ---------- |
| 1      | `U+0000`--`U+007F`     | `00`--`7F` | --         | --         | --         |
| 2      | `U+0080`--`U+07FF`     | `C2`--`DF` | `80`--`BF` | --         | --         |
| 3      | `U+0800`--`U+0FFF`     | `E0`       | `A0`--`BF` | `80`--`BF` | --         |
| 3      | `U+1000`--`U+CFFF`     | `E1`--`EC` | `80`--`BF` | `80`--`BF` | --         |
| 3      | `U+D000`--`U+D7FF`     | `ED`       | `80`--`9F` | `80`--`BF` | --         |
| 3      | `U+E000`--`U+FFFF`     | `EE`--`EF` | `80`--`BF` | `80`--`BF` | --         |
| 4      | `U+10000`--`U+3FFFF`   | `F0`       | `90`--`BF` | `80`--`BF` | `80`--`BF` |
| 4      | `U+40000`--`U+FFFFF`   | `F1`--`F3` | `80`--`BF` | `80`--`BF` | `80`--`BF` |
| 4      | `U+100000`--`U+10FFFF` | `F4`       | `80`--`8F` | `80`--`BF` | `80`--`BF` |

## 3. Mandatory Rejection Rules & Security Considerations (Sections 3 & 10)

RFC 3629 upgraded RFC 2279's advisory warning into a normative **MUST NOT** decode invalid sequences:

- **Overlong encodings**: Encoding a code point in more bytes than its minimal row (e.g., `C0 80` for `U+0000`, `C0 AF` for `/`, `E0 80..9F`, `F0 80..8F`) MUST be rejected. Accepting overlong encodings historically enabled path-traversal (`../`) and filter-bypass vulnerabilities.
- **UTF-16 surrogates (`U+D800..U+DFFF`)**: Bytes `ED A0..BF 80..BF` do not represent Unicode scalar values and MUST be rejected. Consequently, CESU-8 (6-byte surrogate pairs for supplementary characters) and WTF-8 are NOT valid UTF-8.
- **Out-of-range code points (`> U+10FFFF`)**: Sequences starting with `F4 90..BF` or `F5..FF` MUST be rejected.
- **Truncated / unexpected continuation bytes**: Bare `80..BF` or truncated multi-byte sequences at EOF MUST fail validation.
- **Byte Order Mark (BOM, `U+FEFF` = `EF BB BF`)**: Protocols specifying UTF-8 SHOULD forbid emitting a BOM where ASCII compatibility is required (e.g., headers, scripts, structured tokens) and must define explicitly whether a leading BOM is stripped or rejected.

## 4. Verification Checklist for Parsers & Wire Protocols

- Test decoders against boundary invalid vectors: `C0 80`, `C1 BF`, `E0 9F BF`, `ED A0 80`, `ED BF BF`, `F0 8F BF BF`, `F4 90 80 80`, `F5 80 80 80`, and truncated 2/3/4-byte prefixes.
- Confirm wire formats explicitly document BOM policy (reject vs. strip) so leading `EF BB BF` does not break token matching.
  - F. Yergeau, _UTF-8, a transformation format of ISO 10646_, IETF STD 63 / RFC 3629 (November 2003, obsoletes RFC 2279): https://www.rfc-editor.org/info/rfc3629
    | Length | Code Point Range | Byte 1 | Byte 2 | Byte 3 | Byte 4 |
    | --- | --- | --- | --- | --- | --- |
    | 1 | `U+0000`--`U+007F` | `00`--`7F` | -- | -- | -- |
    | 2 | `U+0080`--`U+07FF` | `C2`--`DF` | `80`--`BF` | -- | -- |
    | 3 | `U+0800`--`U+0FFF` | `E0` | `A0`--`BF` | `80`--`BF` | -- |
    | 3 | `U+1000`--`U+CFFF` | `E1`--`EC` | `80`--`BF` | `80`--`BF` | -- |
    | 3 | `U+D000`--`U+D7FF` | `ED` | `80`--`9F` | `80`--`BF` | -- |
    | 3 | `U+E000`--`U+FFFF` | `EE`--`EF` | `80`--`BF` | `80`--`BF` | -- |
    | 4 | `U+10000`--`U+3FFFF` | `F0` | `90`--`BF` | `80`--`BF` | `80`--`BF` |
    | 4 | `U+40000`--`U+FFFFF` | `F1`--`F3` | `80`--`BF` | `80`--`BF` | `80`--`BF` |
    | 4 | `U+100000`--`U+10FFFF` | `F4` | `80`--`8F` | `80`--`BF` | `80`--`BF` |

# id-encoding

Pure, zero-dependency text encodings for bytes, each checked by Roc expects against its published test vectors.

| Module | Public API | What it does | Checked against |
| --- | --- | --- | --- |
| `Base16` | `encode`, `encode_upper`, `decode` | Hex: lowercase (`encode`) or uppercase (`encode_upper`) out, either case in | RFC 4648 section 10 |
| `Base32` | `encode`, `encode_unpadded`, `decode`, `encode_hex`, `encode_hex_unpadded`, `decode_hex` | RFC 4648 base32 and base32hex: padded or unpadded uppercase out, either case and optional padding in | RFC 4648 section 10 |
| `Base58` | `encode`, `decode` | Bitcoin-alphabet base58, leading zero bytes as `1` | Bitcoin Core `base58_encode_decode.json` |
| `Base64` | `encode`, `encode_unpadded`, `decode`, `encode_url`, `decode_url` | Standard padded or unpadded base64 and unpadded URL-safe base64url | RFC 4648 section 10 |
| `Radix` | `encode`, `decode`, `digits`, `index_of`, `backwards` | Shared engine and list helpers for 4-, 5- and 6-bit encodings | the modules above |

Every `decode` (including `Base32.decode_hex` and `Base64.decode_url`) returns `Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])`. `InvalidChar` holds the byte offset of the first character outside the alphabet. `BadLength` means a character is missing or extra, `BadPadding` that `=` padding does not fill out the last block, and `TrailingBits` that the last character carries bits that should be zero. Decoders accept text with or without padding, so a JWT segment decodes with `Base64.decode_url`.

Run the vectors with `roc test packages/id-encoding/package.roc`.

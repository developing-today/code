# id-encoding

Pure, zero-dependency text encodings for bytes, each checked by Roc expects against its published test vectors.

| Module | What it does | Checked against |
| --- | --- | --- |
| `Base16` | Hex: lowercase (`encode`) or uppercase (`encode_upper`) out, either case in | RFC 4648 section 10 |
| `Base32` | RFC 4648 base32: uppercase and padded out, either case and optional padding in | RFC 4648 section 10 |
| `Base58` | Bitcoin-alphabet base58, leading zero bytes as `1` | Bitcoin Core `base58_encode_decode.json` |
| `Base64` | Standard padded base64 and unpadded URL-safe base64url | RFC 4648 section 10 |
| `Radix` | The shared engine for 4-, 5- and 6-bit encodings | the modules above |

Every `decode` returns `Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])`. `InvalidChar` holds the byte offset of the first character outside the alphabet. `BadLength` means a character is missing or extra, `BadPadding` that `=` padding does not fill out the last block, and `TrailingBits` that the last character carries bits that should be zero. Decoders accept text with or without padding, so a JWT segment decodes with `Base64.decode_url`.

Run the vectors with `roc test packages/id-encoding/package.roc`.

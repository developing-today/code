# id-encoding

Pure, zero-dependency text encodings for bytes, each checked by Roc expects against its published test vectors.

| Module | Public API | What it does | Checked against |
| --- | --- | --- | --- |
| `Base16` | `encode`, `encode_upper`, `encode_str`, `encode_str_upper`, `decode`, `encoded_len`, `decoded_len`, `is_valid` | Hex: lowercase (`encode`) or uppercase (`encode_upper`) out, either case in, plus UTF-8 string wrappers, length helpers, and validation | RFC 4648 section 10 |
| `Base32` | `encode`, `encode_unpadded`, `decode`, `encode_hex`, `encode_hex_unpadded`, `decode_hex`, `encode_str`, `encode_unpadded_str`, `encode_hex_str`, `encode_hex_unpadded_str`, `decode_str`, `decode_hex_str`, `encoded_len`, `encoded_len_unpadded`, `decoded_max_len`, `is_valid`, `is_valid_hex` | RFC 4648 base32 and base32hex: padded or unpadded uppercase out, either case and optional padding in, plus UTF-8 string wrappers, length bounds, and validation | RFC 4648 section 10 |
| `Base58` | `encode`, `encode_str`, `decode`, `is_valid` | Bitcoin-alphabet base58, leading zero bytes as `1`, plus UTF-8 string encoding and O(n) alphabet validation | Bitcoin Core `base58_encode_decode.json` |
| `Base64` | `encode`, `encode_unpadded`, `decode`, `encode_url`, `encode_url_padded`, `decode_url`, `encoded_len`, `encoded_len_unpadded`, `is_valid`, `is_valid_url` | Standard padded or unpadded base64 and unpadded/padded URL-safe base64url, plus length helpers and validation | RFC 4648 section 10 |
| `Radix` | `encode`, `decode`, `digits`, `index_of`, `contains`, `backwards`, `padding_len`, `encoded_len`, `is_valid` | Shared engine, length/padding calculators, validation, and list helpers for 4-, 5- and 6-bit encodings | the modules above |

Every byte `decode` (including `Base32.decode_hex` and `Base64.decode_url`) returns `Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])`. `InvalidChar` holds the byte offset of the first character outside the alphabet. `BadLength` means a character is missing or extra, `BadPadding` that `=` padding does not fill out the last block, and `TrailingBits` that the last character carries bits that should be zero. Decoders accept text with or without padding, so a JWT segment decodes with `Base64.decode_url`. `Base32.decode_str` and `Base32.decode_hex_str` additionally validate UTF-8 and return `Try(Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits, BadUtf8])`, while `Base16.decoded_len` returns `Try(U64, [BadLength])`.

Run the vectors with `roc test packages/id-encoding/package.roc`.

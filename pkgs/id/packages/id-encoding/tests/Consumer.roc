import encoding.Base16
import encoding.Base32
import encoding.Base58
import encoding.Base64

Consumer := {}.{}

# Exact binary vectors from independent bit grouping and base-58 conversion.
bytes : List(U8)
bytes = [0, 0, 255, 16, 128]

expect Base16.encode(bytes) == "0000ff1080"
expect Base16.encode_upper(bytes) == "0000FF1080"
expect Base16.decode(Base16.encode_upper(bytes)) == Ok(bytes)
expect Base16.decode("0000FF1080") == Ok(bytes)
expect Base16.normalize("0000FF1080") == Ok("0000ff1080")
expect Base16.is_lowercase("0000ff1080") == Bool.True
expect Base16.is_lowercase("0000FF1080") == Bool.False
expect Base16.decode_str(Base16.encode_str_upper("hello")) == Ok("hello")
expect Base16.decode_str("ff") == Err(BadUtf8)
expect Base32.encode(bytes) == "AAAP6EEA"
expect Base32.decode("aaap6eea") == Ok(bytes)
expect Base58.encode(bytes) == "112Ug4F"
expect Base58.decode("112Ug4F") == Ok(bytes)
expect Base64.encode(bytes) == "AAD/EIA="
expect Base64.decode("AAD/EIA") == Ok(bytes)

# The alphabets are intentionally not interchangeable.
high_bytes : List(U8)
high_bytes = [251, 255, 0, 16]

expect Base64.encode(high_bytes) == "+/8AEA=="
expect Base64.encode_url(high_bytes) == "-_8AEA"
expect Base64.decode_url("-_8AEA==") == Ok(high_bytes)
expect Base64.decode("-_8AEA") == Err(InvalidChar(0))
expect Base64.decode_url("+/8AEA==") == Err(InvalidChar(0))

# Invalid representations remain distinguishable at the public boundary.
expect Base16.decode("00g0") == Err(InvalidChar(2))
expect Base32.decode("MZ======") == Err(TrailingBits)
expect Base58.decode("11O") == Err(InvalidChar(2))
expect Base64.decode("+/9=") == Err(TrailingBits)
expect Base64.decode("+/8==") == Err(BadPadding)

# Unpadded Base32 and RFC 4648 section 7 Base32hex remain distinct from standard Base32.
expect Base32.encode_unpadded(Str.to_utf8("foo")) == "MZXW6"
expect Base32.encode_hex(bytes) == "000FU440"
expect Base32.encode_hex_unpadded(Str.to_utf8("foo")) == "CPNMU"
expect Base32.decode_hex("000fu440") == Ok(bytes)
expect Base32.decode_hex("CPNMU") == Ok(Str.to_utf8("foo"))
expect Base32.decode_hex("MZXW6===") == Err(InvalidChar(1))
expect Base32.decode("000FU440") == Err(InvalidChar(0))
expect Base32.decode_hex("CP======") == Err(TrailingBits)

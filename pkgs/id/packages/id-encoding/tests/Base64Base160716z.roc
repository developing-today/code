# Strictly additive RFC 4648 Base64/Base16 vector, length-formula, and UTF-8 tests (Refs #5199).
import encoding.Base16
import encoding.Base64

Base64Base160716z := {}.{}

# RFC 4648 Section 10 Base64 standard test vectors and unpadded/URL-safe variants.
expect {
    Base64.encode_str("") == ""
        and Base64.encode_str("f") == "Zg=="
        and Base64.encode_str("fo") == "Zm8="
        and Base64.encode_str("foo") == "Zm9v"
        and Base64.encode_str("foob") == "Zm9vYg=="
        and Base64.encode_str("fooba") == "Zm9vYmE="
        and Base64.encode_str("foobar") == "Zm9vYmFy"
        and Base64.encode_unpadded_str("f") == "Zg"
        and Base64.encode_unpadded_str("fo") == "Zm8"
        and Base64.encode_url_str("foobar") == "Zm9vYmFy"
        and Base64.encode_url_padded_str("f") == "Zg=="
}

# Exact Base64 padded and unpadded output length formulas for 0..6 input bytes.
expect {
    Base64.encoded_len(0) == 0
        and Base64.encoded_len(1) == 4
        and Base64.encoded_len(2) == 4
        and Base64.encoded_len(3) == 4
        and Base64.encoded_len(4) == 8
        and Base64.encoded_len_unpadded(0) == 0
        and Base64.encoded_len_unpadded(1) == 2
        and Base64.encoded_len_unpadded(2) == 3
        and Base64.encoded_len_unpadded(3) == 4
        and Base64.encoded_len_unpadded(4) == 6
        and Base64.encoded_len_unpadded(5) == 7
        and Base64.encoded_len_unpadded(6) == 8
}

# Base64 UTF-8 string round-trip and invalid UTF-8 rejection.
expect {
    bad_utf8_b64 = Base64.encode([255.U8, 254])
    Base64.decode_str(Base64.encode_str("roc-core-0716z")) == Ok("roc-core-0716z")
        and Base64.decode_str(bad_utf8_b64) == Err(BadUtf8)
}

# Base16 length helpers, validation predicates, case checks, and normalization.
expect {
    Base16.encoded_len(0) == 0
        and Base16.encoded_len(16) == 32
        and Base16.decoded_len("deadbeef") == Ok(4)
        and Base16.decoded_len("abc") == Err(BadLength)
        and Base16.is_valid("0a1B2c")
        and !Base16.is_valid("0a1B2")
        and !Base16.is_valid("zz")
        and Base16.is_lowercase("09af")
        and !Base16.is_lowercase("09AF")
        and Base16.is_uppercase("09AF")
        and !Base16.is_uppercase("09af")
        and Base16.encode_str("hi") == "6869"
        and Base16.encode_str_upper("hi") == "6869"
        and Base16.normalize("DeAdBeEf") == Ok("deadbeef")
        and Base16.decode_str("6869") == Ok("hi")
}

//! Canonical textual encodings for generated identifiers.

use std::fmt;

/// Version of the stable names returned by [`IdEncoding::as_str`].
pub const ID_ENCODING_REGISTRY_VERSION: u16 = 1;

/// A canonical textual encoding for displaying identifier bytes.
///
/// This registry is separate from [`super::Format`]: byte formats describe
/// generated material, while ID encodings describe identifier display
/// strings. Later slices can add profiles without changing existing names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdEncoding {
    /// Lowercase hexadecimal, preserving leading zero bytes.
    Base16Lower,
    /// Lowercase base 36, preserving leading zero bytes.
    Base36Lower,
    /// Bitcoin Base58 using the alphabet that excludes lookalike glyphs.
    Base58Btc,
    /// RFC 4648 §5 base64url (`A–Z`, `a–z`, `0–9`, `-`, `_`) without `=`
    /// padding. A positional encoding, so every byte round-trips and
    /// leading zero bytes are preserved.
    Base64UrlNoPad,
    /// RFC 4648 §6 lowercase base32 without `=` padding.
    Base32Lower,
    /// RFC 4648 §4 standard base64 (`A–Z`, `a–z`, `0–9`, `+`, `/`)
    /// without `=` padding.
    Base64NoPad,
    /// RFC 4648 §7 lowercase base32hex (extended hex alphabet
    /// `0–9`, `a–v`) without `=` padding.
    Base32HexLower,
    /// Base 62 (`0–9`, `A–Z`, `a–z` in that order), preserving
    /// leading zero bytes as leading `0` characters (#21759).
    Base62,
}

impl IdEncoding {
    /// The stable registry name for this encoding.
    pub const fn as_str(self) -> &'static str {
        match self {
            IdEncoding::Base16Lower => "base16-lower",
            IdEncoding::Base36Lower => "base36-lower",
            IdEncoding::Base58Btc => "base58-btc",
            IdEncoding::Base64UrlNoPad => "base64url-nopad",
            IdEncoding::Base32Lower => "base32-lower",
            IdEncoding::Base64NoPad => "base64-nopad",
            IdEncoding::Base32HexLower => "base32hex-lower",
            IdEncoding::Base62 => "base62",
        }
    }

    /// Encode identifier bytes using this profile.
    pub fn encode(self, bytes: &[u8]) -> String {
        match self {
            IdEncoding::Base16Lower => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let mut out = String::with_capacity(bytes.len() * 2);
                for byte in bytes {
                    out.push(char::from(HEX[usize::from(byte >> 4)]));
                    out.push(char::from(HEX[usize::from(byte & 0x0f)]));
                }
                out
            }
            IdEncoding::Base36Lower => encode_base36_lower(bytes),
            IdEncoding::Base58Btc => encode_base58_btc(bytes),
            IdEncoding::Base64UrlNoPad => encode_base64url_nopad(bytes),
            IdEncoding::Base32Lower => encode_base32_lower(bytes),
            IdEncoding::Base64NoPad => encode_base64_nopad(bytes, BASE64_ALPHABET),
            IdEncoding::Base32HexLower => encode_base32hex_lower(bytes),
            IdEncoding::Base62 => encode_base62(bytes),
        }
    }

    /// Decode a canonical identifier display string.
    pub fn decode(self, text: &str) -> Result<Vec<u8>, IdEncodingError> {
        match self {
            IdEncoding::Base16Lower => {
                if text.len() % 2 != 0 {
                    return Err(IdEncodingError::NonCanonical);
                }
                let mut out = Vec::with_capacity(text.len() / 2);
                for pair in text.as_bytes().chunks_exact(2) {
                    let high = hex_nibble(pair[0])?;
                    let low = hex_nibble(pair[1])?;
                    out.push((high << 4) | low);
                }
                Ok(out)
            }
            IdEncoding::Base36Lower => decode_base36_lower(text),
            IdEncoding::Base58Btc => decode_base58_btc(text),
            IdEncoding::Base64UrlNoPad => decode_base64url_nopad(text),
            IdEncoding::Base32Lower => decode_base32_lower(text),
            IdEncoding::Base64NoPad => decode_base64_nopad_std(text),
            IdEncoding::Base32HexLower => decode_base32hex_lower(text),
            IdEncoding::Base62 => decode_base62(text),
        }
    }
}

const BASE58_BTC_ALPHABET: &[u8; 58] =
    b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

fn encode_base58_btc(bytes: &[u8]) -> String {
    let zero_prefix_len = bytes.iter().take_while(|&&byte| byte == 0).count();
    let mut digits = Vec::<u8>::new();

    for &byte in &bytes[zero_prefix_len..] {
        let mut carry = usize::from(byte);
        for digit in &mut digits {
            carry += usize::from(*digit) << 8;
            *digit = (carry % BASE58_BTC_ALPHABET.len()) as u8;
            carry /= BASE58_BTC_ALPHABET.len();
        }
        while carry > 0 {
            digits.push((carry % BASE58_BTC_ALPHABET.len()) as u8);
            carry /= BASE58_BTC_ALPHABET.len();
        }
    }

    let mut encoded = String::with_capacity(zero_prefix_len + digits.len());
    encoded.extend(std::iter::repeat_n('1', zero_prefix_len));
    for digit in digits.iter().rev() {
        encoded.push(char::from(BASE58_BTC_ALPHABET[usize::from(*digit)]));
    }
    encoded
}

fn decode_base58_btc(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    let zero_prefix_len = text.bytes().take_while(|&byte| byte == b'1').count();
    let mut little_endian = vec![0u8];

    for byte in text.bytes().skip(zero_prefix_len) {
        let digit = BASE58_BTC_ALPHABET
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or(IdEncodingError::InvalidDigit)?;
        let mut carry = digit;
        for value_byte in &mut little_endian {
            let value = usize::from(*value_byte) * BASE58_BTC_ALPHABET.len() + carry;
            *value_byte = value as u8;
            carry = value >> 8;
        }
        while carry > 0 {
            little_endian.push(carry as u8);
            carry >>= 8;
        }
    }

    while little_endian.last() == Some(&0) {
        little_endian.pop();
    }
    little_endian.reverse();
    let mut decoded = vec![0; zero_prefix_len];
    decoded.extend(little_endian);
    if encode_base58_btc(&decoded) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

/// Decode a canonical unpadded base64 string in the given alphabet,
/// rejecting padding, characters outside the alphabet, and non-zero
/// padding bits in the final chunk (which would let several strings
/// decode to the same bytes).
fn decode_base64_nopad(text: &str, alphabet: &[u8; 64]) -> Result<Vec<u8>, IdEncodingError> {
    if text.bytes().any(|byte| byte == b'=') {
        // `=` terminates a padded form; this profile is unpadded.
        return Err(IdEncodingError::NonCanonical);
    }

    let mut decoded = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = alphabet
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or(IdEncodingError::InvalidDigit)?;
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            decoded.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if bits >= 6 {
        // No byte count encodes to a string of length 1 (mod 4).
        return Err(IdEncodingError::NonCanonical);
    }
    if buffer != 0 {
        // Leftover bits must be zero for the encoding to be canonical.
        return Err(IdEncodingError::NonCanonical);
    }
    if encode_base64_nopad(&decoded, alphabet) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

/// Decode a canonical `base64url-nopad` string (RFC 4648 §5).
pub(super) fn decode_base64url_nopad(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    decode_base64_nopad(text, BASE64URL_ALPHABET)
}

/// Decode a canonical `base64-nopad` string (RFC 4648 §4).
pub(super) fn decode_base64_nopad_std(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    decode_base64_nopad(text, BASE64_ALPHABET)
}

const BASE32_LOWER_ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

fn encode_base32_lower(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut buffer = 0u16;
    let mut bits = 0u32;
    for &byte in bytes {
        buffer = (buffer << 8) | u16::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            encoded.push(char::from(
                BASE32_LOWER_ALPHABET[usize::from((buffer >> bits) as u8 & 0x1f)],
            ));
            buffer &= (1u16 << bits) - 1;
        }
    }
    if bits > 0 {
        encoded.push(char::from(
            BASE32_LOWER_ALPHABET[usize::from((buffer << (5 - bits)) as u8 & 0x1f)],
        ));
    }
    encoded
}

fn decode_base32_lower(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    if text.len() % 8 == 1 || text.len() % 8 == 3 || text.len() % 8 == 6 {
        return Err(IdEncodingError::NonCanonical);
    }
    let mut decoded = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer = 0u16;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = BASE32_LOWER_ALPHABET
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or_else(|| match byte {
                b'A'..=b'Z' | b'=' => IdEncodingError::NonCanonical,
                _ => IdEncodingError::InvalidDigit,
            })?;
        buffer = (buffer << 5) | value as u16;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            decoded.push((buffer >> bits) as u8);
            buffer &= (1u16 << bits) - 1;
        }
    }
    if buffer != 0 || encode_base32_lower(&decoded) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

const BASE32HEX_LOWER_ALPHABET: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

fn encode_base32hex_lower(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut buffer = 0u16;
    let mut bits = 0u32;
    for &byte in bytes {
        buffer = (buffer << 8) | u16::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            encoded.push(char::from(
                BASE32HEX_LOWER_ALPHABET[usize::from((buffer >> bits) as u8 & 0x1f)],
            ));
            buffer &= (1u16 << bits) - 1;
        }
    }
    if bits > 0 {
        encoded.push(char::from(
            BASE32HEX_LOWER_ALPHABET[usize::from((buffer << (5 - bits)) as u8 & 0x1f)],
        ));
    }
    encoded
}

fn decode_base32hex_lower(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    if text.len() % 8 == 1 || text.len() % 8 == 3 || text.len() % 8 == 6 {
        return Err(IdEncodingError::NonCanonical);
    }
    let mut decoded = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer = 0u16;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = BASE32HEX_LOWER_ALPHABET
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or_else(|| match byte {
                b'A'..=b'V' | b'=' => IdEncodingError::NonCanonical,
                _ => IdEncodingError::InvalidDigit,
            })?;
        buffer = (buffer << 5) | value as u16;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            decoded.push((buffer >> bits) as u8);
            buffer &= (1u16 << bits) - 1;
        }
    }
    if buffer != 0 || encode_base32hex_lower(&decoded) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

/// Registered identifier encodings in stable iteration order.
pub const fn id_encodings() -> &'static [IdEncoding] {
    &[
        IdEncoding::Base16Lower,
        IdEncoding::Base36Lower,
        IdEncoding::Base58Btc,
        IdEncoding::Base64UrlNoPad,
        IdEncoding::Base32Lower,
        IdEncoding::Base64NoPad,
        IdEncoding::Base32HexLower,
        IdEncoding::Base62,
    ]
}

/// Why an identifier display string could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdEncodingError {
    /// The string contains a character outside the profile's alphabet.
    InvalidDigit,
    /// The string is valid data but not in the profile's unique canonical form.
    NonCanonical,
}

impl fmt::Display for IdEncodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdEncodingError::InvalidDigit => f.write_str("invalid digit for ID encoding"),
            IdEncodingError::NonCanonical => f.write_str("non-canonical ID encoding"),
        }
    }
}

impl std::error::Error for IdEncodingError {}

const fn hex_nibble(byte: u8) -> Result<u8, IdEncodingError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Err(IdEncodingError::NonCanonical),
        _ => Err(IdEncodingError::InvalidDigit),
    }
}

const BASE36_LOWER: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Base62 alphabet in index order: digits, uppercase, lowercase.
/// The order is part of the stable `base62` registry profile; other
/// orderings in the wild must not be decoded as this profile.
const BASE62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn encode_base36_lower(bytes: &[u8]) -> String {
    encode_radix(bytes, BASE36_LOWER)
}

fn encode_base62(bytes: &[u8]) -> String {
    encode_radix(bytes, BASE62)
}

/// Positional radix encoding preserving leading zero bytes as
/// leading zero digits (`alphabet[0]`).
fn encode_radix(bytes: &[u8], alphabet: &[u8]) -> String {
    let radix = u16::try_from(alphabet.len()).expect("radix alphabet fits u16");
    let leading_zero_bytes = bytes.iter().take_while(|&&byte| byte == 0).count();
    let mut value = bytes[leading_zero_bytes..].to_vec();
    let mut digits = Vec::new();

    while !value.is_empty() {
        let mut remainder = 0u16;
        let mut quotient = Vec::with_capacity(value.len());
        for byte in value {
            let current = remainder * 256 + u16::from(byte);
            let digit = (current / radix) as u8;
            remainder = current % radix;
            if !quotient.is_empty() || digit != 0 {
                quotient.push(digit);
            }
        }
        digits.push(alphabet[usize::from(remainder)]);
        value = quotient;
    }

    let mut encoded = String::with_capacity(leading_zero_bytes + digits.len());
    for _ in 0..leading_zero_bytes {
        encoded.push(char::from(alphabet[0]));
    }
    for digit in digits.into_iter().rev() {
        encoded.push(char::from(digit));
    }
    encoded
}

fn decode_base36_lower(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    // Uppercase letters name the same digits but are not the
    // canonical lowercase profile.
    if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return Err(IdEncodingError::NonCanonical);
    }
    decode_radix(text, BASE36_LOWER)
}

fn decode_base62(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    decode_radix(text, BASE62)
}

/// Decode a canonical radix string. A leading zero digit is only
/// canonical for a leading zero byte, which the re-encode check
/// enforces exactly.
fn decode_radix(text: &str, alphabet: &[u8]) -> Result<Vec<u8>, IdEncodingError> {
    let radix = u16::try_from(alphabet.len()).expect("radix alphabet fits u16");
    let encoded = text.as_bytes();
    let leading_zero_bytes = encoded
        .iter()
        .take_while(|&&byte| byte == alphabet[0])
        .count();
    let mut value = Vec::<u8>::new();

    for &byte in &encoded[leading_zero_bytes..] {
        let digit = alphabet
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or(IdEncodingError::InvalidDigit)? as u16;
        let mut carry = digit;
        for byte in value.iter_mut().rev() {
            let current = u16::from(*byte) * radix + carry;
            *byte = current as u8;
            carry = current >> 8;
        }
        while carry != 0 {
            value.insert(0, carry as u8);
            carry >>= 8;
        }
    }

    let mut decoded = vec![0; leading_zero_bytes];
    decoded.extend(value);
    if encode_radix(&decoded, alphabet) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

/// The RFC 4648 §5 URL-safe alphabet, in index order.
const BASE64URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The RFC 4648 §4 standard alphabet, in index order.
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `bytes` without `=` padding in the given 64-character
/// alphabet. The output length is `ceil(8 * bytes.len() / 6)`.
fn encode_base64_nopad(bytes: &[u8], alphabet: &[u8; 64]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        text.push(alphabet[(n >> 18) as usize & 0x3f] as char);
        text.push(alphabet[(n >> 12) as usize & 0x3f] as char);
        if chunk.len() > 1 {
            text.push(alphabet[(n >> 6) as usize & 0x3f] as char);
        }
        if chunk.len() > 2 {
            text.push(alphabet[n as usize & 0x3f] as char);
        }
    }
    text
}

/// Encodes `bytes` in the `base64url-nopad` profile: RFC 4648 §5,
/// no padding. The output length is `ceil(8 * bytes.len() / 6)`
/// characters drawn only from [`BASE64URL_ALPHABET`].
pub(super) fn encode_base64url_nopad(bytes: &[u8]) -> String {
    encode_base64_nopad(bytes, BASE64URL_ALPHABET)
}

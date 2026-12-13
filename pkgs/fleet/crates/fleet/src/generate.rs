//! GEN-01: the typed, in-memory generation contract (#18642, parent
//! #9162; design `generators.md` GEN-01 in draft PR #9245).
//!
//! This module is the API seam later generator slices consume
//! (passwords, tokens, SSH, iroh, PKI). It settles four things and
//! nothing more:
//!
//! - **Typed request and result.** [`GenerateRequest`] names a
//!   contract version, an [`Algorithm`], a [`Format`] and a
//!   [`Classification`]. [`GeneratedArtifact`] carries a stable opaque
//!   [`ArtifactId`], the same identity fields, and the material.
//! - **Pure generation.** [`generate`] takes the request, an explicit
//!   [`EntropySource`] and an optional explicit [`Signer`]. It returns
//!   bytes in memory and performs no file, provider, stdout or network
//!   effect. There is no ambient signer lookup: a signer is used only
//!   when the caller passes one.
//! - **Fail before drawing.** Every check on the request and the signer
//!   runs before the first byte of entropy is drawn, so a refused
//!   request consumes none. An entropy failure is fatal: it returns
//!   [`GenerateError::EntropyUnavailable`] and no artifact.
//! - **Redaction.** Secret material lives in [`SecretBytes`], an owned
//!   zeroizing buffer whose `Debug` prints only its length. Errors
//!   carry static reasons only. [`GeneratedArtifact::receipt`] is the
//!   ordinary serialization and never contains material. The only way
//!   to bytes is an explicit call: [`SecretBytes::expose`], or
//!   [`materialize`] under an [`OutputPolicy`] that allows a reveal.
//! - **Entropy accounting.** Each artifact records its effective source
//!   entropy in bits in its receipt. Generic secret random-byte requests
//!   require at least 128 bits by default and reject below-floor requests
//!   before reading entropy. Password policies default to a 70-bit floor.
//!
//! Production entropy is [`OsEntropy`], the operating system CSPRNG
//! through `getrandom`. The [`EntropySource`] and [`Signer`] traits are
//! narrow seams so tests can inject deterministic or failing fixtures;
//! no production path constructs one of those fixtures.
//!
//! The versioned byte-format registry starts with raw bytes and canonical
//! RFC 4648 Base16-lower, Base64URL-no-pad and standard padded Base64
//! output. The ID display registry starts with canonical lowercase
//! Base16; additional ID encodings, key pairs, CLI or MCP registration,
//! persistence and provider writes remain later slices. The existing
//! `fleet secrets get/list` resolver is untouched.
//! The module is linked only into builds with the `generate` feature
//! (full).

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

mod bigint;
use bigint::{BigUint, SignedBig};

/// The contract version this module implements. A request naming any
/// other version is refused before entropy is drawn.
pub const CONTRACT_VERSION: u16 = 1;

/// Version of the stable byte-encoding names returned by [`Format::as_str`].
pub const ENCODING_REGISTRY_VERSION: u16 = 1;

/// The largest [`Algorithm::RandomBytes`] length accepted, in bytes.
/// Larger requests are a policy the contract will not satisfy.
pub const MAX_RANDOM_BYTES: usize = 4096;

/// Length of an [`ArtifactId`], in bytes.
pub const ARTIFACT_ID_LEN: usize = 16;

/// Default minimum entropy for generic secret random-byte requests.
pub const DEFAULT_ENTROPY_FLOOR_BITS: u32 = 128;

/// A stable opaque identity for one generated object.
///
/// The ID is drawn from the same entropy source as the material, is
/// independent of any display name or path ([`GenerateRequest::locator`]),
/// and is the identity later slices persist. Renaming the locator never
/// changes it, and two artifacts with the same locator are still two
/// objects.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArtifactId([u8; ARTIFACT_ID_LEN]);

impl ArtifactId {
    /// The ID's raw bytes.
    pub fn as_bytes(&self) -> &[u8; ARTIFACT_ID_LEN] {
        &self.0
    }
}

impl fmt::Display for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("gen-")?;
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArtifactId({self})")
    }
}

/// Whether generated material is secret or public.
///
/// Secret material is only ever held in [`SecretBytes`]. Public
/// material is held as plain bytes and can never be read back as
/// secret material: [`GeneratedArtifact::secret`] returns `None` for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Classification {
    Secret,
    Public,
}

impl Classification {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Classification::Secret => "secret",
            Classification::Public => "public",
        }
    }
}

/// What to generate. Later slices add variants; the wire name of an
/// existing variant never changes meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Algorithm {
    /// `len` uniformly random bytes from the entropy source. The one
    /// primitive this slice ships, so the contract can be exercised
    /// end to end without choosing any password or key algorithm.
    RandomBytes { len: usize },
    /// A password of `len` characters sampled uniformly over the
    /// strings satisfying a [`PasswordPolicy`] (GEN-02, #18658).
    /// Produced by [`generate_password`], which owns the policy;
    /// [`generate`] refuses this algorithm because the policy does
    /// not travel in a [`GenerateRequest`].
    AsciiPassword { len: usize },
    /// A password sampled from caller-supplied Unicode grapheme
    /// clusters (GEN-02, #21758). Produced by
    /// [`generate_grapheme_password`], which owns the policy;
    /// [`generate`] refuses this algorithm because the alphabet does
    /// not travel in a [`GenerateRequest`].
    GraphemePassword { len: usize },
    /// A passphrase of `words` words sampled uniformly from the
    /// pinned EFF large wordlist (GEN-02, #21758). Produced by
    /// [`generate_passphrase`], which owns the policy;
    /// [`generate`] refuses this algorithm because the policy does
    /// not travel in a [`GenerateRequest`].
    Passphrase { words: usize },
    /// An RFC 9562 UUIDv4 identifier (GEN-03, #18849). Produced by
    /// [`generate_uuid4`], which owns the construction;
    /// [`generate`] refuses this algorithm because the entry point
    /// is parameter-free and needs no request. A UUID is an
    /// identifier, never a bearer token: the artifact is always
    /// classified [`Classification::Public`].
    Uuid4,
    /// A 32-byte bearer token in the `base64url-nopad` profile
    /// (GEN-03 slice 2, #18919). Produced by
    /// [`generate_token_urlsafe`], which owns the construction;
    /// [`generate`] refuses this algorithm because the entry point
    /// is parameter-free and needs no request. A token is a bearer
    /// secret: the artifact is always classified
    /// [`Classification::Secret`].
    TokenUrlsafe,
}

impl Algorithm {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Algorithm::RandomBytes { .. } => "random-bytes",
            Algorithm::AsciiPassword { .. } => "ascii-password",
            Algorithm::GraphemePassword { .. } => "grapheme-password",
            Algorithm::Passphrase { .. } => "passphrase",
            Algorithm::Uuid4 => "uuid4",
            Algorithm::TokenUrlsafe => "token-urlsafe",
        }
    }

    /// Whether this algorithm takes a signer. None does in this slice.
    pub fn uses_signer(self) -> bool {
        match self {
            Algorithm::RandomBytes { .. } => false,
            Algorithm::AsciiPassword { .. } => false,
            Algorithm::GraphemePassword { .. } => false,
            Algorithm::Passphrase { .. } => false,
            Algorithm::Uuid4 => false,
            Algorithm::TokenUrlsafe => false,
        }
    }

    /// The formats this algorithm can produce.
    fn supports(self, format: Format) -> bool {
        match (self, format) {
            (
                Algorithm::RandomBytes { .. },
                Format::Raw | Format::Base16Lower | Format::Base64UrlNoPad | Format::Base64StdPad,
            ) => true,
            (Algorithm::AsciiPassword { .. }, Format::Raw) => true,
            (Algorithm::GraphemePassword { .. }, Format::Raw) => true,
            (Algorithm::Passphrase { .. }, Format::Raw) => true,
            (Algorithm::Uuid4, Format::Raw) => true,
            (Algorithm::TokenUrlsafe, Format::Base64UrlNoPad) => true,
            _ => false,
        }
    }
}

/// The byte format of the material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Format {
    /// The bytes as generated, with no encoding.
    Raw,
    /// RFC 4648 Base16 encoded as lowercase hexadecimal ASCII.
    Base16Lower,
    /// RFC 4648 §5 base64url (`A–Z`, `a–z`, `0–9`, `-`, `_`) with
    /// no `=` padding: the explicit `base64url-nopad` profile
    /// (GEN-03 slice 2, #18919).
    Base64UrlNoPad,
    /// RFC 4648 §4 Base64 (`A–Z`, `a–z`, `0–9`, `+`, `/`) with
    /// required `=` padding: the explicit `base64-std-pad` profile
    /// (GEN-006 slice 2, #20148).
    Base64StdPad,
}

impl Format {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Raw => "raw",
            Format::Base16Lower => "base16-lower",
            Format::Base64UrlNoPad => "base64url-nopad",
            Format::Base64StdPad => "base64-std-pad",
        }
    }

    /// The registry version for an encoded format, or `None` for raw bytes.
    pub const fn encoding_registry_version(self) -> Option<u16> {
        match self {
            Format::Raw => None,
            Format::Base16Lower | Format::Base64UrlNoPad | Format::Base64StdPad => {
                Some(ENCODING_REGISTRY_VERSION)
            }
        }
    }
}

/// Version of the stable names returned by [`IdEncoding::as_str`].
pub const ID_ENCODING_REGISTRY_VERSION: u16 = 1;

/// A canonical textual encoding for displaying identifier bytes.
///
/// This registry is separate from [`Format`]: byte formats describe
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
fn decode_base64url_nopad(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    decode_base64_nopad(text, BASE64URL_ALPHABET)
}

/// Decode a canonical `base64-nopad` string (RFC 4648 §4).
fn decode_base64_nopad_std(text: &str) -> Result<Vec<u8>, IdEncodingError> {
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

fn encode_base36_lower(bytes: &[u8]) -> String {
    let leading_zero_bytes = bytes.iter().take_while(|&&byte| byte == 0).count();
    let mut value = bytes[leading_zero_bytes..].to_vec();
    let mut digits = Vec::new();

    while !value.is_empty() {
        let mut remainder = 0u16;
        let mut quotient = Vec::with_capacity(value.len());
        for byte in value {
            let current = remainder * 256 + u16::from(byte);
            let digit = (current / 36) as u8;
            remainder = current % 36;
            if !quotient.is_empty() || digit != 0 {
                quotient.push(digit);
            }
        }
        digits.push(BASE36_LOWER[usize::from(remainder)]);
        value = quotient;
    }

    let mut encoded = String::with_capacity(leading_zero_bytes + digits.len());
    for _ in 0..leading_zero_bytes {
        encoded.push('0');
    }
    for digit in digits.into_iter().rev() {
        encoded.push(char::from(digit));
    }
    encoded
}

fn decode_base36_lower(text: &str) -> Result<Vec<u8>, IdEncodingError> {
    let encoded = text.as_bytes();
    let leading_zero_bytes = encoded.iter().take_while(|&&byte| byte == b'0').count();
    let mut value = Vec::<u8>::new();

    for &byte in &encoded[leading_zero_bytes..] {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'z' => byte - b'a' + 10,
            b'A'..=b'Z' => return Err(IdEncodingError::NonCanonical),
            _ => return Err(IdEncodingError::InvalidDigit),
        };
        let mut carry = u16::from(digit);
        for byte in value.iter_mut().rev() {
            let current = u16::from(*byte) * 36 + carry;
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
    if encode_base36_lower(&decoded) != text {
        return Err(IdEncodingError::NonCanonical);
    }
    Ok(decoded)
}

/// A versioned generation request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateRequest {
    /// Must equal [`CONTRACT_VERSION`].
    pub version: u16,
    pub algorithm: Algorithm,
    pub format: Format,
    pub classification: Classification,
    /// An optional display name or path. It is a locator, never the
    /// identity, and it appears in receipts, so it must not hold
    /// secret material.
    pub locator: Option<String>,
    /// Minimum source entropy accepted for this request, in bits.
    /// Defaults to [`DEFAULT_ENTROPY_FLOOR_BITS`]. A named policy may
    /// deliberately choose a different floor with
    /// [`GenerateRequest::with_entropy_floor_bits`].
    pub entropy_floor_bits: u32,
}

impl GenerateRequest {
    /// A version-1 request for secret random bytes in raw format.
    pub fn secret_random_bytes(len: usize) -> Self {
        GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::RandomBytes { len },
            format: Format::Raw,
            classification: Classification::Secret,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        }
    }

    /// Set the minimum source entropy accepted for this request.
    pub fn with_entropy_floor_bits(mut self, bits: u32) -> Self {
        self.entropy_floor_bits = bits;
        self
    }
}

/// Why generation or materialization refused. Every variant carries a
/// static reason only, so no error can carry material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GenerateError {
    /// The request is malformed or names an unsupported version.
    InvalidRequest(&'static str),
    /// The request is well formed but asks for something the policy
    /// will not produce (for example a zero or oversized length).
    PolicyUnsatisfiable(&'static str),
    /// The entropy source failed. Fatal: no artifact is returned.
    EntropyUnavailable,
    /// The algorithm and format, or the algorithm and a supplied
    /// signer, are not a supported combination.
    UnsupportedCapability(&'static str),
    /// A supplied signer cannot sign (for example a public-only key or
    /// a certificate without its private key).
    SignerDenied(&'static str),
    /// A sink or output policy refused the material.
    SinkDenied(&'static str),
    /// A sink could not persist its output.
    SinkFailure(&'static str),
    /// The generated material does not match what was requested.
    IntegrityFailure(&'static str),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenerateError::InvalidRequest(r) => write!(f, "invalid generation request: {r}"),
            GenerateError::PolicyUnsatisfiable(r) => {
                write!(f, "generation policy unsatisfiable: {r}")
            }
            GenerateError::EntropyUnavailable => {
                f.write_str("entropy unavailable; nothing was generated")
            }
            GenerateError::UnsupportedCapability(r) => {
                write!(f, "unsupported generation capability: {r}")
            }
            GenerateError::SignerDenied(r) => write!(f, "signer denied: {r}"),
            GenerateError::SinkDenied(r) => write!(f, "sink denied: {r}"),
            GenerateError::SinkFailure(r) => write!(f, "sink failed: {r}"),
            GenerateError::IntegrityFailure(r) => write!(f, "generation integrity failure: {r}"),
        }
    }
}

impl std::error::Error for GenerateError {}

/// The entropy source failed to fill a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntropyError;

/// The narrow entropy seam. Production uses [`OsEntropy`]; tests inject
/// deterministic or failing fixtures.
pub trait EntropySource {
    /// Fill `buf` entirely with random bytes, or fail.
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError>;
}

/// The operating system CSPRNG, through `getrandom`. The only
/// production entropy source.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsEntropy;

impl EntropySource for OsEntropy {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
        getrandom::fill(buf).map_err(|_| EntropyError)
    }
}

/// The narrow signer seam. A signer is only ever passed explicitly to
/// [`generate`]; nothing in this module looks one up.
pub trait Signer {
    /// Whether this signer holds private key material it can sign
    /// with. A public-only key or a bare certificate returns `false`
    /// and is refused with [`GenerateError::SignerDenied`].
    fn holds_private_key(&self) -> bool;
}

/// Owned secret bytes, zeroized on drop. `Debug` shows only the length,
/// and the type has no `Display`, `PartialEq` or serialization, so the
/// bytes leave only through [`SecretBytes::expose`].
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    /// The secret bytes. Every call site is an explicit reveal.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// The number of secret bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no secret bytes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes(<redacted, {} bytes>)", self.0.len())
    }
}

/// Generated material, by classification.
#[derive(Debug)]
pub enum Material {
    Secret(SecretBytes),
    Public(Vec<u8>),
}

impl Material {
    fn len(&self) -> usize {
        match self {
            Material::Secret(s) => s.len(),
            Material::Public(p) => p.len(),
        }
    }

    fn classification(&self) -> Classification {
        match self {
            Material::Secret(_) => Classification::Secret,
            Material::Public(_) => Classification::Public,
        }
    }
}

/// One generated object, in memory.
#[derive(Debug)]
pub struct GeneratedArtifact {
    id: ArtifactId,
    version: u16,
    algorithm: Algorithm,
    format: Format,
    locator: Option<String>,
    effective_entropy_bits: f64,
    password_profile: Option<&'static str>,
    password_constraints: Option<PasswordConstraintReceipt>,
    passphrase: Option<PassphraseReceipt>,
    material: Material,
}

#[derive(Debug)]
struct PasswordConstraintReceipt {
    required_classes: Vec<String>,
    fallback_used: bool,
    rejection_attempts: usize,
}

#[derive(Debug)]
struct PassphraseReceipt {
    word_count: usize,
    separator: String,
}

impl GeneratedArtifact {
    pub fn id(&self) -> ArtifactId {
        self.id
    }

    pub fn version(&self) -> u16 {
        self.version
    }

    pub fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn classification(&self) -> Classification {
        self.material.classification()
    }

    pub fn locator(&self) -> Option<&str> {
        self.locator.as_deref()
    }

    /// The base-2 logarithm of the source sample space, before encoding.
    pub fn effective_entropy_bits(&self) -> f64 {
        self.effective_entropy_bits
    }

    /// Change the display name or path. The [`ArtifactId`] is unchanged.
    pub fn relocate(&mut self, locator: Option<String>) {
        self.locator = locator;
    }

    /// The secret material, or `None` when the artifact is public. A
    /// public value can never be used as secret material.
    pub fn secret(&self) -> Option<&SecretBytes> {
        match &self.material {
            Material::Secret(s) => Some(s),
            Material::Public(_) => None,
        }
    }

    /// The public material, or `None` when the artifact is secret.
    pub fn public(&self) -> Option<&[u8]> {
        match &self.material {
            Material::Public(p) => Some(p),
            Material::Secret(_) => None,
        }
    }

    /// The ordinary, provenance-safe serialization: identity, version,
    /// algorithm, format, classification, locator and material byte
    /// length. Grapheme passwords also carry their requested grapheme
    /// count and unit. It never contains material, secret or public.
    pub fn receipt(&self) -> serde_json::Value {
        let mut receipt = serde_json::json!({
            "contract_version": self.version,
            "id": self.id.to_string(),
            "algorithm": self.algorithm.as_str(),
            "format": self.format.as_str(),
            "encoding_registry_version": self.format.encoding_registry_version(),
            "classification": self.classification().as_str(),
            "locator": self.locator,
            "length": self.material.len(),
            "effective_entropy_bits": self.effective_entropy_bits,
        });
        if let Algorithm::GraphemePassword { len } = self.algorithm {
            receipt["generation_length"] = serde_json::json!(len);
            receipt["generation_length_unit"] = serde_json::json!("extended-grapheme-clusters");
        }
        if let Some(profile) = self.password_profile {
            receipt["password_profile"] = serde_json::json!(profile);
        }
        if let Some(constraints) = &self.password_constraints {
            receipt["required_classes"] = serde_json::json!(constraints.required_classes);
            receipt["constraint_fallback_used"] = serde_json::json!(constraints.fallback_used);
            receipt["constraint_rejection_attempts"] =
                serde_json::json!(constraints.rejection_attempts);
        }
        if let Some(passphrase) = &self.passphrase {
            receipt["passphrase_word_count"] = serde_json::json!(passphrase.word_count);
            receipt["passphrase_separator"] = serde_json::json!(passphrase.separator);
            receipt["wordlist"] = serde_json::json!(EFF_LARGE_WORDLIST_NAME);
            receipt["wordlist_word_count"] = serde_json::json!(EFF_LARGE_WORDLIST_WORD_COUNT);
            receipt["wordlist_sha256"] = serde_json::json!(EFF_LARGE_WORDLIST_SHA256);
        }
        receipt
    }
}

/// Check the request and signer. Runs before any entropy is drawn.
fn check(request: &GenerateRequest, signer: Option<&dyn Signer>) -> Result<(), GenerateError> {
    if request.version != CONTRACT_VERSION {
        return Err(GenerateError::InvalidRequest(
            "unsupported contract version",
        ));
    }
    if !request.algorithm.supports(request.format) {
        return Err(GenerateError::UnsupportedCapability(
            "algorithm does not produce this format",
        ));
    }
    match request.algorithm {
        Algorithm::RandomBytes { len } => {
            if len == 0 {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "length must be at least one byte",
                ));
            }
            if len > MAX_RANDOM_BYTES {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "length exceeds the random-bytes limit",
                ));
            }
            let effective_entropy_bits = (len as f64) * 8.0;
            if effective_entropy_bits < f64::from(request.entropy_floor_bits) {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "effective entropy is below the policy floor",
                ));
            }
        }
        Algorithm::AsciiPassword { .. } => {
            return Err(GenerateError::UnsupportedCapability(
                "ascii passwords carry a policy; use generate_password",
            ));
        }
        Algorithm::GraphemePassword { .. } => {
            return Err(GenerateError::UnsupportedCapability(
                "grapheme passwords carry an alphabet; use generate_grapheme_password",
            ));
        }
        Algorithm::Passphrase { .. } => {
            return Err(GenerateError::UnsupportedCapability(
                "passphrases carry a policy; use generate_passphrase",
            ));
        }
        Algorithm::Uuid4 => {
            return Err(GenerateError::UnsupportedCapability(
                "uuid4 generation is parameter-free; use generate_uuid4",
            ));
        }
        Algorithm::TokenUrlsafe => {
            return Err(GenerateError::UnsupportedCapability(
                "token generation is parameter-free; use generate_token_urlsafe",
            ));
        }
    }
    if let Some(signer) = signer {
        if !signer.holds_private_key() {
            return Err(GenerateError::SignerDenied("signer holds no private key"));
        }
        if !request.algorithm.uses_signer() {
            return Err(GenerateError::UnsupportedCapability(
                "algorithm does not take a signer",
            ));
        }
    }
    Ok(())
}

/// Generate one artifact in memory.
///
/// Pure apart from the entropy draw: no file, provider, stdout or
/// network effect, and no signer other than the one passed. All checks
/// run before entropy is drawn; on any error, including an entropy
/// failure, no artifact is returned.
pub fn generate(
    request: &GenerateRequest,
    entropy: &mut dyn EntropySource,
    signer: Option<&dyn Signer>,
) -> Result<GeneratedArtifact, GenerateError> {
    check(request, signer)?;

    let len = match request.algorithm {
        Algorithm::RandomBytes { len } => len,
        // Passphrase length is words, not bytes; check() refuses passphrases
        // and password policies before this generic byte-generation path.
        Algorithm::AsciiPassword { .. }
        | Algorithm::GraphemePassword { .. }
        | Algorithm::Passphrase { .. }
        | Algorithm::Uuid4
        | Algorithm::TokenUrlsafe => {
            unreachable!("checked above")
        }
    };
    let mut bytes = Zeroizing::new(vec![0u8; len]);
    entropy
        .fill(&mut bytes)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;

    if bytes.len() != len {
        return Err(GenerateError::IntegrityFailure(
            "material length differs from the request",
        ));
    }
    let bytes = match request.format {
        Format::Raw => bytes,
        Format::Base16Lower => encode_base16_lower(&bytes),
        Format::Base64UrlNoPad => Zeroizing::new(encode_base64url_nopad(&bytes).into_bytes()),
        Format::Base64StdPad => encode_base64_standard_padded(&bytes),
    };
    let material = match request.classification {
        Classification::Secret => Material::Secret(SecretBytes(bytes)),
        Classification::Public => Material::Public(bytes.to_vec()),
    };
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: request.version,
        algorithm: request.algorithm,
        format: request.format,
        locator: request.locator.clone(),
        effective_entropy_bits: (len as f64) * 8.0,
        password_profile: None,
        passphrase: None,
        password_constraints: None,
        material,
    })
}

/// Encode bytes as lowercase RFC 4648 Base16. The returned buffer is
/// zeroizing because it may contain a textual representation of secret
/// material.
fn encode_base16_lower(bytes: &[u8]) -> Zeroizing<Vec<u8>> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = Zeroizing::new(Vec::with_capacity(bytes.len() * 2));
    for byte in bytes {
        out.push(HEX[usize::from(byte >> 4)]);
        out.push(HEX[usize::from(byte & 0x0f)]);
    }
    out
}

/// Encode bytes as canonical RFC 4648 §4 Base64 with required padding.
/// The output buffer is zeroizing because it may contain secret text.
fn encode_base64_standard_padded(bytes: &[u8]) -> Zeroizing<Vec<u8>> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Zeroizing::new(Vec::with_capacity(bytes.len().div_ceil(3) * 4));
    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = chunk.get(1).copied().map_or(0, u32::from);
        let third = chunk.get(2).copied().map_or(0, u32::from);
        let bits = (first << 16) | (second << 8) | third;

        out.push(ALPHABET[((bits >> 18) & 0x3f) as usize]);
        out.push(ALPHABET[((bits >> 12) & 0x3f) as usize]);
        if chunk.len() > 1 {
            out.push(ALPHABET[((bits >> 6) & 0x3f) as usize]);
        } else {
            out.push(b'=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(bits & 0x3f) as usize]);
        } else {
            out.push(b'=');
        }
    }
    out
}

/// What [`materialize`] may hand a sink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputPolicy {
    /// Whether secret material may be handed to the sink. Off by
    /// default: a secret artifact is refused unless the caller opts in.
    pub reveal_secret: bool,
}

/// Where materialized bytes go. Implementations own the effect (a file,
/// a provider, stdout); this module performs none itself.
pub trait Sink {
    /// Accept the artifact's receipt and its material bytes.
    fn accept(&mut self, receipt: &serde_json::Value, material: &[u8])
    -> Result<(), GenerateError>;
}

/// Hand an artifact to an explicit sink under an explicit policy. The
/// only path that gives a sink material; [`generate`] never calls it.
pub fn materialize(
    artifact: &GeneratedArtifact,
    sink: &mut dyn Sink,
    policy: OutputPolicy,
) -> Result<(), GenerateError> {
    let material: &[u8] = match &artifact.material {
        Material::Secret(s) => {
            if !policy.reveal_secret {
                return Err(GenerateError::SinkDenied(
                    "output policy does not allow a secret reveal",
                ));
            }
            s.expose()
        }
        Material::Public(p) => p,
    };
    sink.accept(&artifact.receipt(), material)
}

/// A stdout sink that writes only the selected artifact's material bytes.
/// Receipts and diagnostics remain outside the material stream; secret bytes
/// still require an explicit [`OutputPolicy::reveal_secret`] opt-in through
/// [`materialize`].
pub struct StdoutSink<W> {
    writer: W,
}

impl<W: Write> StdoutSink<W> {
    /// Wrap stdout or another byte writer for deterministic testing.
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    /// Return the wrapped writer after materialization.
    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> Sink for StdoutSink<W> {
    fn accept(
        &mut self,
        _receipt: &serde_json::Value,
        material: &[u8],
    ) -> Result<(), GenerateError> {
        self.writer
            .write_all(material)
            .map_err(|_| GenerateError::SinkFailure("unable to write stdout material"))
    }
}

/// A JSON-lines sink with a material-free receipt and a distinct
/// RFC 4648 Base64 field for the artifact bytes. Secrets still pass through
/// [`materialize`] and require explicit reveal.
pub struct JsonSink<W> {
    writer: W,
}

impl<W: Write> JsonSink<W> {
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> Sink for JsonSink<W> {
    fn accept(
        &mut self,
        receipt: &serde_json::Value,
        material: &[u8],
    ) -> Result<(), GenerateError> {
        // Keep the encoded secret in a zeroizing buffer and stream it
        // directly; the receipt itself remains unchanged and material-free.
        let encoded = encode_base64_standard_padded(material);
        self.writer
            .write_all(b"{\"receipt\":")
            .map_err(|_| GenerateError::SinkFailure("unable to write JSON material"))?;
        serde_json::to_writer(&mut self.writer, receipt)
            .map_err(|_| GenerateError::SinkFailure("unable to serialize JSON receipt"))?;
        self.writer
            .write_all(b",\"material_base64\":\"")
            .and_then(|()| self.writer.write_all(&encoded))
            .and_then(|()| self.writer.write_all(b"\"}\n"))
            .map_err(|_| GenerateError::SinkFailure("unable to write JSON material"))
    }
}

/// A YAML 1.2 mapping sink with a material-free JSON flow receipt and a
/// distinct RFC 4648 Base64 field. Secrets still require explicit reveal
/// through [`materialize`]. Encoded material stays in a zeroizing buffer.
pub struct YamlSink<W> {
    writer: W,
}

impl<W: Write> YamlSink<W> {
    /// Wrap a byte writer for YAML output.
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    /// Return the wrapped writer after materialization.
    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> Sink for YamlSink<W> {
    fn accept(
        &mut self,
        receipt: &serde_json::Value,
        material: &[u8],
    ) -> Result<(), GenerateError> {
        let encoded = encode_base64_standard_padded(material);
        self.writer
            .write_all(b"receipt: ")
            .map_err(|_| GenerateError::SinkFailure("unable to write YAML material"))?;
        // JSON is a YAML 1.2 flow mapping, including its string escapes.
        // Serialize only the material-free receipt; never allocate secret text.
        serde_json::to_writer(&mut self.writer, receipt)
            .map_err(|_| GenerateError::SinkFailure("unable to serialize YAML receipt"))?;
        self.writer
            .write_all(b"\nmaterial_base64: \"")
            .and_then(|()| self.writer.write_all(&encoded))
            .and_then(|()| self.writer.write_all(b"\"\n"))
            .map_err(|_| GenerateError::SinkFailure("unable to write YAML material"))
    }
}

/// A filesystem sink for one public artifact and its separate secret.
pub struct FilePairSink {
    public_path: PathBuf,
    secret_path: PathBuf,
}

impl FilePairSink {
    /// Create a sink that writes public and secret material to different paths.
    pub fn new(public_path: impl AsRef<Path>, secret_path: impl AsRef<Path>) -> Self {
        Self {
            public_path: public_path.as_ref().to_path_buf(),
            secret_path: secret_path.as_ref().to_path_buf(),
        }
    }

    /// Write a public artifact and a secret artifact to separate files.
    ///
    /// The caller must explicitly allow revealing secret material. New
    /// files are created without replacing existing paths; on Unix the
    /// secret is created at mode 0600 and the public file is finalized
    /// at mode 0644.
    pub fn materialize_pair(
        &self,
        public: &GeneratedArtifact,
        secret: &GeneratedArtifact,
        policy: OutputPolicy,
    ) -> Result<(), GenerateError> {
        if public.classification() != Classification::Public {
            return Err(GenerateError::SinkDenied(
                "public output requires public material",
            ));
        }
        if secret.classification() != Classification::Secret {
            return Err(GenerateError::SinkDenied(
                "secret output requires secret material",
            ));
        }
        let public_bytes = material_bytes(public, policy)?;
        let secret_bytes = material_bytes(secret, policy)?;
        ensure_distinct_output_paths(&self.public_path, &self.secret_path)?;

        // Create the secret first so an interruption cannot expose it
        // through the public file's permissions. If the public write
        // fails, remove the newly created secret output.
        write_output_file(&self.secret_path, secret_bytes, 0o600)?;
        if let Err(error) = write_output_file(&self.public_path, public_bytes, 0o644) {
            if fs::remove_file(&self.secret_path).is_err() {
                return Err(GenerateError::SinkFailure(
                    "public output failed and secret rollback failed",
                ));
            }
            return Err(error);
        }
        Ok(())
    }
}

fn material_bytes(
    artifact: &GeneratedArtifact,
    policy: OutputPolicy,
) -> Result<&[u8], GenerateError> {
    match &artifact.material {
        Material::Secret(secret) => {
            if !policy.reveal_secret {
                return Err(GenerateError::SinkDenied(
                    "output policy does not allow a secret reveal",
                ));
            }
            Ok(secret.expose())
        }
        Material::Public(public) => Ok(public),
    }
}

fn ensure_distinct_output_paths(
    public_path: &Path,
    secret_path: &Path,
) -> Result<(), GenerateError> {
    fn canonical_destination(path: &Path) -> Result<(PathBuf, PathBuf), GenerateError> {
        let file_name = path
            .file_name()
            .ok_or(GenerateError::SinkDenied("output path must name a file"))?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let parent = fs::canonicalize(parent)
            .map_err(|_| GenerateError::SinkFailure("output directory is unavailable"))?;
        Ok((parent, PathBuf::from(file_name)))
    }

    if canonical_destination(public_path)? == canonical_destination(secret_path)? {
        return Err(GenerateError::SinkDenied(
            "public and secret outputs must be different files",
        ));
    }
    Ok(())
}

fn write_output_file(path: &Path, bytes: &[u8], mode: u32) -> Result<(), GenerateError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let mut file = options
            .open(path)
            .map_err(|_| GenerateError::SinkFailure("unable to create output file"))?;
        let result = (|| {
            file.write_all(bytes)
                .map_err(|_| GenerateError::SinkFailure("unable to write output file"))?;
            file.sync_all()
                .map_err(|_| GenerateError::SinkFailure("unable to sync output file"))?;
            file.set_permissions(fs::Permissions::from_mode(mode))
                .map_err(|_| GenerateError::SinkFailure("unable to set output permissions"))?;
            file.sync_all()
                .map_err(|_| GenerateError::SinkFailure("unable to sync output permissions"))
        })();
        if result.is_err() {
            drop(file);
            let _ = fs::remove_file(path);
        }
        result
    }
    #[cfg(not(unix))]
    {
        let _ = (path, bytes, mode);
        Err(GenerateError::UnsupportedCapability(
            "file pair output requires Unix permission modes",
        ))
    }
}

/// A POSIX ustar archive sink for one public artifact and its separate
/// secret, written to a single byte stream.
///
/// The archive carries exactly three entries, in order:
///
/// - `receipt.json` (mode 0644): a JSON object holding both artifacts'
///   material-free [`GeneratedArtifact::receipt`] values under `public`
///   and `secret` keys.
/// - `public.bin` (mode 0644): the public artifact's material bytes.
/// - `secret.bin` (mode 0600): the secret artifact's material bytes.
///
/// Public and secret material therefore stay separated inside one
/// archive the same way [`FilePairSink`] separates them on disk: by
/// entry name and by the entry permission mode a standard tar reader
/// reports. The secret bytes pass through the same
/// [`OutputPolicy::reveal_secret`] gate as every other sink: without an
/// explicit reveal the archive is refused before any byte is written.
/// Headers are deterministic (zero mtime, uid and gid, no owner names),
/// so the same pair of artifacts always archives to the same bytes.
/// The format is written directly — no compression and no external
/// archive crate — and entry data is never buffered beyond the
/// caller's own material slices.
pub struct ArchiveSink<W> {
    writer: W,
}

impl<W: Write> ArchiveSink<W> {
    /// Wrap a byte writer that receives the archive stream.
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    /// Return the wrapped writer after archiving.
    pub fn into_inner(self) -> W {
        self.writer
    }

    /// Write the public and secret artifacts as one ustar archive.
    ///
    /// The caller must explicitly allow revealing secret material.
    /// Classification and policy are both checked before any byte
    /// reaches the writer, so a refused archive leaves it untouched.
    pub fn materialize_archive(
        &mut self,
        public: &GeneratedArtifact,
        secret: &GeneratedArtifact,
        policy: OutputPolicy,
    ) -> Result<(), GenerateError> {
        if public.classification() != Classification::Public {
            return Err(GenerateError::SinkDenied(
                "public output requires public material",
            ));
        }
        if secret.classification() != Classification::Secret {
            return Err(GenerateError::SinkDenied(
                "secret output requires secret material",
            ));
        }
        let public_bytes = material_bytes(public, policy)?;
        let secret_bytes = material_bytes(secret, policy)?;
        let receipts = serde_json::json!({
            "public": public.receipt(),
            "secret": secret.receipt(),
        });
        let receipt_bytes = serde_json::to_vec(&receipts)
            .map_err(|_| GenerateError::SinkFailure("unable to serialize archive receipt"))?;
        write_archive_entry(&mut self.writer, "receipt.json", 0o644, &receipt_bytes)?;
        write_archive_entry(&mut self.writer, "public.bin", 0o644, public_bytes)?;
        write_archive_entry(&mut self.writer, "secret.bin", 0o600, secret_bytes)?;
        self.writer
            .write_all(&[0u8; 1024])
            .map_err(|_| GenerateError::SinkFailure("unable to write archive material"))
    }
}

/// Write one ustar entry: a 512-byte header, the data, and zero
/// padding up to the next 512-byte boundary.
fn write_archive_entry<W: Write>(
    writer: &mut W,
    name: &str,
    mode: u32,
    data: &[u8],
) -> Result<(), GenerateError> {
    let header = archive_header(name, mode, data.len() as u64)?;
    writer
        .write_all(&header)
        .and_then(|()| writer.write_all(data))
        .map_err(|_| GenerateError::SinkFailure("unable to write archive material"))?;
    let padding = (512 - data.len() % 512) % 512;
    if padding > 0 {
        writer
            .write_all(&[0u8; 512][..padding])
            .map_err(|_| GenerateError::SinkFailure("unable to write archive material"))?;
    }
    Ok(())
}

/// Build one deterministic POSIX ustar header. Entry names are the
/// fixed names of [`ArchiveSink`], always far below the 100-byte
/// ustar name field; the size field holds 11 octal digits, far above
/// the largest artifact this module can generate.
fn archive_header(name: &str, mode: u32, size: u64) -> Result<[u8; 512], GenerateError> {
    let mut header = [0u8; 512];
    let name_bytes = name.as_bytes();
    if name_bytes.len() > 100 {
        return Err(GenerateError::SinkDenied("archive entry name is too long"));
    }
    header[..name_bytes.len()].copy_from_slice(name_bytes);
    // Octal fields are zero-padded ASCII with a NUL terminator, per
    // the ustar layout; the checksum field is spaces while summing.
    fn write_octal(header: &mut [u8; 512], offset: usize, width: usize, value: u64) {
        let text = format!("{:0width$o}", value, width = width - 1);
        header[offset..offset + width - 1].copy_from_slice(text.as_bytes());
        header[offset + width - 1] = 0;
    }
    write_octal(&mut header, 100, 8, u64::from(mode));
    write_octal(&mut header, 108, 8, 0);
    write_octal(&mut header, 116, 8, 0);
    write_octal(&mut header, 124, 12, size);
    write_octal(&mut header, 136, 12, 0);
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    write_octal(&mut header, 329, 8, 0);
    write_octal(&mut header, 337, 8, 0);
    let checksum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let text = format!("{checksum:06o}");
    header[148..154].copy_from_slice(text.as_bytes());
    header[154] = 0;
    header[155] = b' ';
    Ok(header)
}

// ---------------------------------------------------------------------
// GEN-02 slice 1 (#18658): uniform ASCII password policy sampler.
//
// A password is sampled *uniformly over the set of strings that
// satisfy the policy* — never by planting required-class characters
// at chosen positions, which would bias both positions and
// characters. Sampling is sequential: at each position, every
// candidate character is weighted by the exact number of completions
// of the remaining positions that still satisfy the classes not yet
// seen (inclusion–exclusion over the missing classes, in exact
// big-integer arithmetic). The product of the per-position weights
// over the running totals telescopes to 1 / (number of valid
// strings) for every valid string, so all valid strings are equally
// likely and no invalid string can be produced. Policy validation
// runs entirely before the first entropy draw, so a refused policy
// consumes no entropy; an entropy failure returns no artifact. The
// material is secret and lives in [`SecretBytes`] under the GEN-01
// redaction rules; entropy metadata derives from the exact count of
// valid strings, never from `length * log2(alphabet)` when class
// requirements shrink the space.

/// The longest password [`generate_password`] will produce.
pub const MAX_PASSWORD_LEN: usize = 256;

/// The default password length: 32 characters.
pub const DEFAULT_PASSWORD_LEN: usize = 32;

/// Default minimum effective entropy for generated human passwords.
pub const DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS: u32 = 70;

/// One ASCII character class a [`PasswordPolicy`] can require.
/// Membership is defined over visible non-space ASCII
/// (U+0021–U+007E): `A`–`Z`, `a`–`z` and `0`–`9` are the first three
/// classes; every other visible ASCII character is a symbol. The
/// classes partition any alphabet this module accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AsciiClass {
    Uppercase,
    Lowercase,
    Digits,
    Symbols,
}

impl AsciiClass {
    /// The class of one character, or `None` outside visible
    /// non-space ASCII.
    fn of(c: char) -> Option<AsciiClass> {
        match c {
            'A'..='Z' => Some(AsciiClass::Uppercase),
            'a'..='z' => Some(AsciiClass::Lowercase),
            '0'..='9' => Some(AsciiClass::Digits),
            '\u{21}'..='\u{7e}' => Some(AsciiClass::Symbols),
            _ => None,
        }
    }
}

/// A password policy for [`generate_password`]. The default policy
/// produces exactly 32 characters from U+0021–U+007E with no class
/// requirements or exclusions and a 70-bit entropy floor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordPolicy {
    /// Number of characters. Must be at least 1 and at most
    /// [`MAX_PASSWORD_LEN`].
    pub length: usize,
    /// An explicit alphabet, or `None` for all of U+0021–U+007E.
    /// Every character must be visible non-space ASCII; duplicates
    /// are ignored, keeping first occurrence order.
    pub alphabet: Option<Vec<char>>,
    /// Classes that must each appear at least once. A class with no
    /// member in the effective alphabet makes the policy
    /// unsatisfiable, as do more required classes than characters.
    pub required: Vec<AsciiClass>,
    /// Characters removed from the alphabet before sampling.
    pub excluded: Vec<char>,
    /// An optional display name or path, carried into the artifact
    /// exactly as [`GenerateRequest::locator`] is. Never secret.
    pub locator: Option<String>,
    /// Minimum effective entropy accepted before sampling. Defaults to
    /// [`DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS`].
    pub entropy_floor_bits: u32,
}

impl Default for PasswordPolicy {
    fn default() -> Self {
        PasswordPolicy {
            length: DEFAULT_PASSWORD_LEN,
            alphabet: None,
            required: Vec::new(),
            excluded: Vec::new(),
            locator: None,
            entropy_floor_bits: DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS,
        }
    }
}

/// A policy after validation: the effective alphabet and the
/// de-duplicated required classes, with each class's member count
/// in the alphabet.
struct ResolvedPolicy {
    alphabet: Vec<char>,
    required: Vec<AsciiClass>,
    class_sizes: Vec<usize>,
}

impl PasswordPolicy {
    /// Validate the policy and resolve its effective alphabet. Runs
    /// no entropy; every refusal [`generate_password`] makes before
    /// sampling comes from here.
    fn resolve(&self) -> Result<ResolvedPolicy, GenerateError> {
        if self.length == 0 {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password length must be at least one character",
            ));
        }
        if self.length > MAX_PASSWORD_LEN {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password length exceeds the password limit",
            ));
        }
        let mut alphabet: Vec<char> = Vec::new();
        let raw: Vec<char> = match &self.alphabet {
            Some(a) => a.clone(),
            None => ('\u{21}'..='\u{7e}').collect(),
        };
        for c in raw {
            if AsciiClass::of(c).is_none() {
                return Err(GenerateError::InvalidRequest(
                    "alphabet character outside visible non-space ASCII",
                ));
            }
            if !alphabet.contains(&c) {
                alphabet.push(c);
            }
        }
        for c in &self.excluded {
            if AsciiClass::of(*c).is_none() {
                return Err(GenerateError::InvalidRequest(
                    "excluded character outside visible non-space ASCII",
                ));
            }
        }
        alphabet.retain(|c| !self.excluded.contains(c));
        if alphabet.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "alphabet is empty after exclusions",
            ));
        }
        let mut required: Vec<AsciiClass> = Vec::new();
        for class in &self.required {
            if !required.contains(class) {
                required.push(*class);
            }
        }
        if required.len() > self.length {
            return Err(GenerateError::PolicyUnsatisfiable(
                "more required classes than characters",
            ));
        }
        let mut class_sizes = Vec::with_capacity(required.len());
        for class in &required {
            let size = alphabet
                .iter()
                .filter(|c| AsciiClass::of(**c) == Some(*class))
                .count();
            if size == 0 {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "required class has no member in the alphabet",
                ));
            }
            class_sizes.push(size);
        }
        Ok(ResolvedPolicy {
            alphabet,
            required,
            class_sizes,
        })
    }

    /// The exact number of strings satisfying this policy, as a
    /// decimal string. Derived from the same completion counts the
    /// sampler uses, so it is the actual valid sample space.
    pub fn sample_space_count(&self) -> Result<String, GenerateError> {
        let resolved = self.resolve()?;
        Ok(
            count_completions(self.length, &resolved.class_sizes, resolved.alphabet.len())
                .to_decimal(),
        )
    }

    /// The entropy of one generated password, in bits: the base-2
    /// logarithm of the exact number of valid strings.
    pub fn entropy_bits(&self) -> Result<f64, GenerateError> {
        let resolved = self.resolve()?;
        Ok(
            count_completions(self.length, &resolved.class_sizes, resolved.alphabet.len())
                .log2_approx(),
        )
    }
}

/// Exact count of strings of `remaining` characters over an alphabet
/// of `alphabet_len` characters in which every class in
/// `missing_sizes` (given by its member count in the alphabet)
/// appears at least once: inclusion–exclusion over the missing
/// classes. `0^0` is 1, so `remaining == 0` counts 1 exactly when
/// nothing is missing.
fn count_completions(remaining: usize, missing_sizes: &[usize], alphabet_len: usize) -> BigUint {
    let mut total = SignedBig::zero();
    for subset in 0..(1usize << missing_sizes.len()) {
        let mut removed = 0usize;
        let mut bits = 0usize;
        for (i, size) in missing_sizes.iter().enumerate() {
            if subset & (1 << i) != 0 {
                removed += size;
                bits += 1;
            }
        }
        let term = BigUint::pow_small((alphabet_len - removed) as u64, remaining);
        if bits % 2 == 0 {
            total.add(&term);
        } else {
            total.sub(&term);
        }
    }
    total.into_big()
}

/// Generate one password artifact under `policy`.
///
/// Validation runs before any entropy is drawn; on any error,
/// including an entropy failure part-way through sampling, no
/// artifact is returned. The material is classified
/// [`Classification::Secret`].
pub fn generate_password(
    policy: &PasswordPolicy,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let resolved = policy.resolve()?;
    let effective_entropy_bits = policy.entropy_bits()?;
    if effective_entropy_bits < f64::from(policy.entropy_floor_bits) {
        return Err(GenerateError::PolicyUnsatisfiable(
            "effective entropy is below the policy floor",
        ));
    }

    // Missing classes by index into resolved.required, with the
    // member sizes count_completions needs.
    let mut missing: Vec<usize> = (0..resolved.required.len()).collect();
    let mut password = Zeroizing::new(String::with_capacity(policy.length));
    for pos in 0..policy.length {
        let remaining = policy.length - pos;
        let missing_sizes: Vec<usize> = missing.iter().map(|&i| resolved.class_sizes[i]).collect();
        let total = count_completions(remaining, &missing_sizes, resolved.alphabet.len());
        let mut pick = total
            .draw_below(entropy)
            .map_err(|_| GenerateError::EntropyUnavailable)?;
        let mut chosen = None;
        for c in &resolved.alphabet {
            let class = AsciiClass::of(*c).expect("alphabet validated");
            let next_missing: Vec<usize> = missing
                .iter()
                .copied()
                .filter(|&i| resolved.required[i] != class)
                .collect();
            let next_sizes: Vec<usize> = next_missing
                .iter()
                .map(|&i| resolved.class_sizes[i])
                .collect();
            let weight = count_completions(remaining - 1, &next_sizes, resolved.alphabet.len());
            if pick < weight {
                chosen = Some((*c, next_missing));
                break;
            }
            pick = pick.sub(&weight);
        }
        let (c, next_missing) = chosen.expect("weights sum to the total count");
        password.push(c);
        missing = next_missing;
    }
    debug_assert!(missing.is_empty(), "all required classes satisfied");

    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: CONTRACT_VERSION,
        algorithm: Algorithm::AsciiPassword { len: policy.length },
        format: Format::Raw,
        locator: policy.locator.clone(),
        effective_entropy_bits,
        password_profile: None,
        passphrase: None,
        password_constraints: None,
        material: Material::Secret(SecretBytes(Zeroizing::new(
            std::mem::take(&mut *password).into_bytes(),
        ))),
    })
}

// ---------------------------------------------------------------------
// GEN-02 slice 2 (#21758): a grapheme-atomic Unicode alphabet.

/// Bound on random candidate strings attempted by
/// [`generate_grapheme_password`] when adjacent graphemes join under
/// Unicode segmentation rules. Rejection keeps every accepted
/// candidate sequence equally likely; later slices may add a
/// constructive fallback for constrained alphabets.
pub const MAX_GRAPHEME_PASSWORD_ATTEMPTS: usize = 128;

/// Maximum distinct class requirements represented by the exact sampler.
pub const MAX_REQUIRED_GRAPHEME_CLASSES: usize = 8;

/// Maximum alphabet size for constrained generation's composition check.
pub const MAX_CONSTRAINED_GRAPHEME_ALPHABET: usize = 256;

/// Default grapheme counts for the built-in password profiles.
pub const DEFAULT_CLEAR_PASSWORD_LEN: usize = 24;
pub const DEFAULT_STANDARD_PASSWORD_LEN: usize = 32;
pub const DEFAULT_LONG_PASSWORD_LEN: usize = 64;

const STANDARD_PASSWORD_ALPHABET: &str = "!\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

/// Named password alphabets layered on the grapheme-atomic generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphemePasswordProfile {
    /// Human-readable letters and digits with common look-alikes removed.
    Clear,
    /// Printable ASCII, including punctuation.
    Standard,
    /// A longer printable-ASCII password for machine use.
    Long,
}

impl GraphemePasswordProfile {
    /// Stable, lowercase profile name used in receipts.
    pub const fn as_str(self) -> &'static str {
        match self {
            GraphemePasswordProfile::Clear => "clear",
            GraphemePasswordProfile::Standard => "standard",
            GraphemePasswordProfile::Long => "long",
        }
    }

    /// Build this profile's default policy. Length is measured in
    /// extended grapheme clusters by [`generate_grapheme_password`].
    pub fn default_policy(self) -> GraphemePasswordPolicy {
        let (length, symbols): (usize, &str) = match self {
            GraphemePasswordProfile::Clear => (
                DEFAULT_CLEAR_PASSWORD_LEN,
                "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789",
            ),
            GraphemePasswordProfile::Standard => {
                (DEFAULT_STANDARD_PASSWORD_LEN, STANDARD_PASSWORD_ALPHABET)
            }
            GraphemePasswordProfile::Long => {
                (DEFAULT_LONG_PASSWORD_LEN, STANDARD_PASSWORD_ALPHABET)
            }
        };
        GraphemePasswordPolicy {
            length,
            alphabet: symbols.chars().map(String::from).collect(),
            locator: None,
            entropy_floor_bits: None,
        }
    }
}

/// A password policy whose alphabet entries are complete Unicode
/// grapheme clusters. `length` counts clusters, not bytes or scalar
/// values. The explicit alphabet keeps normalization and site-specific
/// acceptance a caller decision; entries are preserved byte-for-byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphemePasswordPolicy {
    /// Number of Unicode grapheme clusters in the generated password.
    pub length: usize,
    /// Candidate clusters. Every entry must contain exactly one
    /// extended grapheme cluster; duplicates are ignored.
    pub alphabet: Vec<String>,
    /// Optional non-secret display name or path, copied to the receipt.
    pub locator: Option<String>,
    /// Optional entropy floor override. `None` uses the default
    /// [`DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS`] floor.
    pub entropy_floor_bits: Option<u32>,
}

impl GraphemePasswordPolicy {
    fn resolve(&self) -> Result<Vec<String>, GenerateError> {
        if self.length == 0 {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password length must be at least one grapheme",
            ));
        }
        if self.length > MAX_PASSWORD_LEN {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password length exceeds the password limit",
            ));
        }
        if self.alphabet.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "grapheme alphabet is empty",
            ));
        }
        let mut alphabet: Vec<String> = Vec::with_capacity(self.alphabet.len());
        for cluster in &self.alphabet {
            if cluster.is_empty() || cluster.graphemes(true).count() != 1 {
                return Err(GenerateError::InvalidRequest(
                    "every alphabet entry must be exactly one grapheme cluster",
                ));
            }
            if cluster.chars().any(char::is_control) {
                return Err(GenerateError::InvalidRequest(
                    "grapheme alphabet contains a control character",
                ));
            }
            if !alphabet.contains(cluster) {
                alphabet.push(cluster.clone());
            }
        }
        Ok(alphabet)
    }
}

/// A named grapheme class that a constrained password must contain.
/// At least one member must be present in the policy alphabet. Classes
/// may overlap; selecting one grapheme can satisfy several classes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphemeClassRequirement {
    /// Stable, non-secret name recorded in the artifact receipt.
    pub name: String,
    /// Grapheme clusters that belong to this class.
    pub members: Vec<String>,
}

/// Required classes for [`generate_grapheme_password_with_constraints`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphemePasswordConstraints {
    /// Each class must appear at least once in the output. Members
    /// absent from the policy alphabet are ignored.
    pub required_classes: Vec<GraphemeClassRequirement>,
}

/// Draw a uniform index without modulo bias. The rejected tail has a
/// size strictly smaller than `bound`, so every returned index has the
/// same number of source values.
fn draw_uniform_index(
    bound: usize,
    entropy: &mut dyn EntropySource,
) -> Result<usize, GenerateError> {
    let bound = u64::try_from(bound)
        .map_err(|_| GenerateError::PolicyUnsatisfiable("grapheme alphabet is too large"))?;
    if bound == 0 {
        return Err(GenerateError::PolicyUnsatisfiable(
            "grapheme alphabet is empty",
        ));
    }
    let accepted = u64::MAX - (u64::MAX % bound);
    loop {
        let mut bytes = [0u8; 8];
        entropy
            .fill(&mut bytes)
            .map_err(|_| GenerateError::EntropyUnavailable)?;
        let draw = u64::from_le_bytes(bytes);
        if draw < accepted {
            return Ok((draw % bound) as usize);
        }
    }
}

/// Generate a secret password with grapheme-cluster length semantics.
///
/// Each attempt selects alphabet entries uniformly and independently.
/// If adjacent entries combine into fewer grapheme clusters in the
/// joined output, the entire candidate is rejected. Conditioning a
/// uniform draw on that validity predicate keeps the accepted candidate
/// strings uniform. Validation of each alphabet entry happens before
/// entropy is drawn; entropy failure or exhausting the retry bound
/// returns no artifact.
pub fn generate_grapheme_password(
    policy: &GraphemePasswordPolicy,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let alphabet = policy.resolve()?;
    let effective_entropy_bits = (policy.length as f64) * (alphabet.len() as f64).log2();
    let entropy_floor_bits = policy
        .entropy_floor_bits
        .unwrap_or(DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS);
    if effective_entropy_bits < f64::from(entropy_floor_bits) {
        return Err(GenerateError::PolicyUnsatisfiable(
            "effective entropy is below the policy floor",
        ));
    }
    for _ in 0..MAX_GRAPHEME_PASSWORD_ATTEMPTS {
        let mut password = Zeroizing::new(String::new());
        for _ in 0..policy.length {
            let index = draw_uniform_index(alphabet.len(), entropy)?;
            password.push_str(&alphabet[index]);
        }
        if password.graphemes(true).count() != policy.length {
            continue;
        }

        let mut id = [0u8; ARTIFACT_ID_LEN];
        entropy
            .fill(&mut id)
            .map_err(|_| GenerateError::EntropyUnavailable)?;
        return Ok(GeneratedArtifact {
            id: ArtifactId(id),
            version: CONTRACT_VERSION,
            algorithm: Algorithm::GraphemePassword { len: policy.length },
            format: Format::Raw,
            locator: policy.locator.clone(),
            effective_entropy_bits,
            password_profile: None,
            passphrase: None,
            password_constraints: None,
            material: Material::Secret(SecretBytes(Zeroizing::new(
                std::mem::take(&mut *password).into_bytes(),
            ))),
        });
    }
    Err(GenerateError::PolicyUnsatisfiable(
        "grapheme alphabet could not form the requested length within the retry limit",
    ))
}

/// Generate a password using one of the named built-in profiles.
///
/// The selected profile is included in the provenance-safe receipt;
/// generated material remains available only through the explicit
/// secret-material accessors.
pub fn generate_grapheme_password_profile(
    profile: GraphemePasswordProfile,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let mut artifact = generate_grapheme_password(&profile.default_policy(), entropy)?;
    artifact.password_profile = Some(profile.as_str());
    Ok(artifact)
}

/// Generate a grapheme password while satisfying every required class.
///
/// The first phase samples uniformly from the unconstrained policy and
/// rejects candidates that miss a class. After
/// [`MAX_GRAPHEME_CONSTRAINT_ATTEMPTS`] misses, a constructive sampler
/// draws uniformly from the exact constrained sample space. To keep
/// the count exact, this API accepts at most
/// [`MAX_CONSTRAINED_GRAPHEME_ALPHABET`] entries and requires every
/// ordered pair of alphabet entries to remain two grapheme clusters
/// when joined.
pub fn generate_grapheme_password_with_constraints(
    policy: &GraphemePasswordPolicy,
    constraints: &GraphemePasswordConstraints,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let alphabet = policy.resolve()?;
    if alphabet.len() > MAX_CONSTRAINED_GRAPHEME_ALPHABET {
        return Err(GenerateError::PolicyUnsatisfiable(
            "constrained grapheme alphabet exceeds the supported size",
        ));
    }
    // The exact sample-space count treats grapheme entries as independent
    // symbols. Refuse alphabets whose entries can merge at a boundary so
    // both rejection and constructive sampling share that exact space.
    for left in &alphabet {
        for right in &alphabet {
            if format!("{left}{right}").graphemes(true).count() != 2 {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "constrained grapheme alphabet contains entries that merge when joined",
                ));
            }
        }
    }
    let (class_masks, class_names, required_mask) =
        resolve_grapheme_constraints(&alphabet, constraints)?;
    let sample_space = count_class_completions(policy.length, required_mask, &class_masks);
    if sample_space.is_zero() {
        return Err(GenerateError::PolicyUnsatisfiable(
            "required grapheme classes cannot be satisfied",
        ));
    }
    let effective_entropy_bits = sample_space.log2_approx();
    let entropy_floor_bits = policy
        .entropy_floor_bits
        .unwrap_or(DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS);
    if effective_entropy_bits < f64::from(entropy_floor_bits) {
        return Err(GenerateError::PolicyUnsatisfiable(
            "constrained password entropy is below the policy floor",
        ));
    }

    for attempt in 1..=MAX_GRAPHEME_CONSTRAINT_ATTEMPTS {
        let mut password = Zeroizing::new(String::new());
        let mut satisfied = 0u8;
        for _ in 0..policy.length {
            let index = draw_uniform_index(alphabet.len(), entropy)?;
            password.push_str(&alphabet[index]);
            let mask = class_masks[index];
            satisfied |= mask;
        }
        if satisfied == required_mask {
            return constrained_artifact(
                policy,
                password,
                effective_entropy_bits,
                &class_names,
                false,
                attempt,
                entropy,
            );
        }
    }

    let password = sample_constrained_graphemes(
        policy.length,
        &alphabet,
        &class_masks,
        required_mask,
        entropy,
    )?;
    constrained_artifact(
        policy,
        password,
        effective_entropy_bits,
        &class_names,
        true,
        MAX_GRAPHEME_CONSTRAINT_ATTEMPTS,
        entropy,
    )
}

/// Maximum unconstrained candidates tried before constrained fallback.
pub const MAX_GRAPHEME_CONSTRAINT_ATTEMPTS: usize = 128;

fn resolve_grapheme_constraints(
    alphabet: &[String],
    constraints: &GraphemePasswordConstraints,
) -> Result<(Vec<u8>, Vec<String>, u8), GenerateError> {
    if constraints.required_classes.len() > MAX_REQUIRED_GRAPHEME_CLASSES {
        return Err(GenerateError::PolicyUnsatisfiable(
            "too many required grapheme classes",
        ));
    }
    let mut names = Vec::with_capacity(constraints.required_classes.len());
    let mut member_sets = Vec::with_capacity(constraints.required_classes.len());
    for class in &constraints.required_classes {
        if class.name.trim().is_empty() || class.name.chars().any(char::is_control) {
            return Err(GenerateError::InvalidRequest(
                "grapheme class names must be non-empty and printable",
            ));
        }
        if names.contains(&class.name) {
            return Err(GenerateError::InvalidRequest(
                "grapheme class names must be unique",
            ));
        }
        if class.members.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "required grapheme class has no members",
            ));
        }
        let mut members = Vec::new();
        for member in &class.members {
            if member.is_empty()
                || member.graphemes(true).count() != 1
                || member.chars().any(char::is_control)
            {
                return Err(GenerateError::InvalidRequest(
                    "class members must be visible single grapheme clusters",
                ));
            }
            if alphabet.contains(member) && !members.contains(member) {
                members.push(member.clone());
            }
        }
        if members.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "required grapheme class has no member in the alphabet",
            ));
        }
        names.push(class.name.clone());
        member_sets.push(members);
    }
    if names.len() > u8::BITS as usize {
        return Err(GenerateError::PolicyUnsatisfiable(
            "too many required grapheme classes",
        ));
    }
    let class_masks = alphabet
        .iter()
        .map(|cluster| {
            member_sets
                .iter()
                .enumerate()
                .fold(0u8, |mask, (index, members)| {
                    if members.contains(cluster) {
                        mask | (1 << index)
                    } else {
                        mask
                    }
                })
        })
        .collect();
    let required_mask = if names.is_empty() {
        0
    } else {
        ((1u16 << names.len()) - 1) as u8
    };
    Ok((class_masks, names, required_mask))
}

fn count_class_completions(remaining: usize, missing: u8, class_masks: &[u8]) -> BigUint {
    let mut total = SignedBig::zero();
    let mut subset = missing;
    loop {
        let removed = class_masks
            .iter()
            .filter(|mask| **mask & subset != 0)
            .count();
        let available = class_masks.len() - removed;
        let term = BigUint::pow_small(available as u64, remaining);
        if subset.count_ones() % 2 == 0 {
            total.add(&term);
        } else {
            total.sub(&term);
        }
        if subset == 0 {
            break;
        }
        subset = (subset - 1) & missing;
    }
    total.into_big()
}

fn sample_constrained_graphemes(
    length: usize,
    alphabet: &[String],
    class_masks: &[u8],
    required_mask: u8,
    entropy: &mut dyn EntropySource,
) -> Result<Zeroizing<String>, GenerateError> {
    let mut missing = required_mask;
    let mut password = Zeroizing::new(String::new());
    for position in 0..length {
        let remaining = length - position;
        let total = count_class_completions(remaining, missing, class_masks);
        let mut pick = total
            .draw_below(entropy)
            .map_err(|_| GenerateError::EntropyUnavailable)?;
        let mut chosen = None;
        for (cluster, mask) in alphabet.iter().zip(class_masks) {
            let next_missing = missing & !mask;
            let weight = count_class_completions(remaining - 1, next_missing, class_masks);
            if pick < weight {
                chosen = Some((cluster, next_missing));
                break;
            }
            pick = pick.sub(&weight);
        }
        let (cluster, next_missing) = chosen.expect("completion weights sum to total");
        password.push_str(cluster);
        missing = next_missing;
    }
    debug_assert_eq!(missing, 0, "all required classes were generated");
    Ok(password)
}

fn constrained_artifact(
    policy: &GraphemePasswordPolicy,
    mut password: Zeroizing<String>,
    effective_entropy_bits: f64,
    class_names: &[String],
    fallback_used: bool,
    rejection_attempts: usize,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: CONTRACT_VERSION,
        algorithm: Algorithm::GraphemePassword { len: policy.length },
        format: Format::Raw,
        locator: policy.locator.clone(),
        effective_entropy_bits,
        password_profile: None,
        passphrase: None,
        password_constraints: Some(PasswordConstraintReceipt {
            required_classes: class_names.to_vec(),
            fallback_used,
            rejection_attempts,
        }),
        material: Material::Secret(SecretBytes(Zeroizing::new(
            std::mem::take(&mut *password).into_bytes(),
        ))),
    })
}

// ---------------------------------------------------------------------
// GEN-02 passphrase slice (#21758): passphrases sampled uniformly
// from the pinned EFF large wordlist.
//
// The wordlist is vendored byte-for-byte from the EFF's canonical
// download (https://www.eff.org/files/2016/07/18/eff_large_wordlist.txt)
// at `src/generate/eff_large_wordlist.txt` and pinned two ways: its
// SHA-256 must equal [`EFF_LARGE_WORDLIST_SHA256`], and every line's
// dice key must be the exact base-6 sequence 11111..=66666 in order.
// Either check failing refuses generation before any entropy is
// drawn, so a corrupted or swapped list can never silently change
// the sample space. Each word is drawn with the same unbiased
// rejection sampler as the grapheme generators, so a passphrase of
// `n` words carries exactly `n * log2(7776)` bits of entropy.

/// Stable wordlist identifier recorded in receipts.
pub const EFF_LARGE_WORDLIST_NAME: &str = "eff-large-wordlist-1.0";

/// Number of words in the pinned EFF large wordlist: 6^5.
pub const EFF_LARGE_WORDLIST_WORD_COUNT: usize = 7776;

/// SHA-256 of the pinned wordlist file's bytes, as vendored.
pub const EFF_LARGE_WORDLIST_SHA256: &str =
    "addd35536511597a02fa0a9ff1e5284677b8883b83e986e43f15a3db996b903e";

const EFF_LARGE_WORDLIST_TEXT: &str = include_str!("generate/eff_large_wordlist.txt");

/// Default number of words in a generated passphrase. Six words
/// carry ~77.5 bits, above the module's 70-bit default floor.
pub const DEFAULT_PASSPHRASE_WORDS: usize = 6;

/// Maximum number of words in a generated passphrase.
pub const MAX_PASSPHRASE_WORDS: usize = 64;

/// Default separator joining passphrase words.
pub const DEFAULT_PASSPHRASE_SEPARATOR: &str = "-";

/// A passphrase policy: how many words to draw from the pinned EFF
/// large wordlist, and how to join them. The wordlist itself is not
/// a policy input — it is pinned by the module — so every caller
/// samples the same space and receipts stay comparable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassphrasePolicy {
    /// Number of words in the generated passphrase.
    pub words: usize,
    /// Separator inserted between words. May be empty; must not
    /// contain control characters.
    pub separator: String,
    /// Optional non-secret display name or path, copied to the receipt.
    pub locator: Option<String>,
    /// Optional entropy floor override. `None` uses the default
    /// [`DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS`] floor.
    pub entropy_floor_bits: Option<u32>,
}

impl Default for PassphrasePolicy {
    fn default() -> Self {
        PassphrasePolicy {
            words: DEFAULT_PASSPHRASE_WORDS,
            separator: DEFAULT_PASSPHRASE_SEPARATOR.to_string(),
            locator: None,
            entropy_floor_bits: None,
        }
    }
}

/// Verify the pin and return the wordlist words in dice order.
///
/// The checksum runs over the vendored bytes on every call: 7,776
/// short lines hash in well under a millisecond, and re-verifying
/// per call means no caller can observe an unverified list.
fn eff_large_wordlist() -> Result<Vec<&'static str>, GenerateError> {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(EFF_LARGE_WORDLIST_TEXT.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    if hex != EFF_LARGE_WORDLIST_SHA256 {
        return Err(GenerateError::PolicyUnsatisfiable(
            "pinned EFF wordlist checksum does not match its pin",
        ));
    }
    let mut words = Vec::with_capacity(EFF_LARGE_WORDLIST_WORD_COUNT);
    for (index, line) in EFF_LARGE_WORDLIST_TEXT.lines().enumerate() {
        let (key, word) = line
            .split_once('\t')
            .ok_or(GenerateError::PolicyUnsatisfiable(
                "pinned EFF wordlist line is malformed",
            ))?;
        // The dice key for this position: five base-6 digits, each
        // one higher than the numeric digit, most significant first.
        let mut remainder = index;
        let mut expected = [0u8; 5];
        for slot in expected.iter_mut().rev() {
            *slot = b'1' + u8::try_from(remainder % 6).expect("base-6 digit fits in u8");
            remainder /= 6;
        }
        if key.as_bytes() != expected || word.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "pinned EFF wordlist sequence does not match its pin",
            ));
        }
        words.push(word);
    }
    if words.len() != EFF_LARGE_WORDLIST_WORD_COUNT {
        return Err(GenerateError::PolicyUnsatisfiable(
            "pinned EFF wordlist word count does not match its pin",
        ));
    }
    Ok(words)
}

/// Generate a passphrase from the pinned EFF large wordlist.
///
/// Each word is an independent uniform draw over all 7,776 entries,
/// so the effective entropy is exactly `words * log2(7776)` bits.
/// Validation of the policy and the wordlist pin happens before any
/// entropy is drawn; an entropy failure returns no artifact.
pub fn generate_passphrase(
    policy: &PassphrasePolicy,
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    if policy.words == 0 {
        return Err(GenerateError::PolicyUnsatisfiable(
            "passphrase must contain at least one word",
        ));
    }
    if policy.words > MAX_PASSPHRASE_WORDS {
        return Err(GenerateError::PolicyUnsatisfiable(
            "passphrase word count exceeds the passphrase limit",
        ));
    }
    if policy.separator.chars().any(char::is_control) {
        return Err(GenerateError::InvalidRequest(
            "passphrase separator contains a control character",
        ));
    }
    let words = eff_large_wordlist()?;
    let effective_entropy_bits = (policy.words as f64) * (words.len() as f64).log2();
    let entropy_floor_bits = policy
        .entropy_floor_bits
        .unwrap_or(DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS);
    if effective_entropy_bits < f64::from(entropy_floor_bits) {
        return Err(GenerateError::PolicyUnsatisfiable(
            "effective entropy is below the policy floor",
        ));
    }
    let mut passphrase = Zeroizing::new(String::new());
    for position in 0..policy.words {
        if position > 0 {
            passphrase.push_str(&policy.separator);
        }
        let index = draw_uniform_index(words.len(), entropy)?;
        passphrase.push_str(words[index]);
    }
    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: CONTRACT_VERSION,
        algorithm: Algorithm::Passphrase {
            words: policy.words,
        },
        format: Format::Raw,
        locator: policy.locator.clone(),
        effective_entropy_bits,
        password_profile: None,
        password_constraints: None,
        passphrase: Some(PassphraseReceipt {
            word_count: policy.words,
            separator: policy.separator.clone(),
        }),
        material: Material::Secret(SecretBytes(Zeroizing::new(
            std::mem::take(&mut *passphrase).into_bytes(),
        ))),
    })
}

// ---------------------------------------------------------------------
// GEN-03 slice 1 (#18849): RFC 9562 UUIDv4 identifiers.
//
// A UUIDv4 is formed from exactly 16 entropy bytes: the version
// nibble and variant bits are overwritten per RFC 9562 §5.4 and the
// remaining 122 bits are the drawn bytes, rendered in the canonical
// 36-character lowercase hyphenated form. A UUID here is an
// identifier, not a bearer token, so the artifact is always
// classified [`Classification::Public`] and its material is the
// public text. Generation is in memory only, on the GEN-01 entropy
// seam; an entropy failure at either draw returns no artifact.

/// The number of entropy bytes one UUIDv4 is formed from.
pub const UUID4_BYTE_LEN: usize = 16;

/// The length of the canonical UUID text form: 32 hex digits and
/// four hyphens.
pub const UUID4_TEXT_LEN: usize = 36;

/// Generate one UUIDv4 identifier artifact.
///
/// Draws exactly [`UUID4_BYTE_LEN`] entropy bytes for the UUID,
/// then the [`ArtifactId`] draw every generator in this module
/// makes. On any entropy failure no artifact is returned.
pub fn generate_uuid4(entropy: &mut dyn EntropySource) -> Result<GeneratedArtifact, GenerateError> {
    let mut bytes = [0u8; UUID4_BYTE_LEN];
    entropy
        .fill(&mut bytes)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    // RFC 9562 §5.4: version 4 in the high nibble of byte 6, and
    // the 10 variant bits in byte 8.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut text = String::with_capacity(UUID4_TEXT_LEN);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push_str(&format!("{b:02x}"));
    }
    debug_assert_eq!(text.len(), UUID4_TEXT_LEN);

    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: CONTRACT_VERSION,
        algorithm: Algorithm::Uuid4,
        format: Format::Raw,
        locator: None,
        effective_entropy_bits: 122.0,
        password_profile: None,
        passphrase: None,
        password_constraints: None,
        material: Material::Public(text.into_bytes()),
    })
}

// ---------------------------------------------------------------------
// GEN-03 slice 2 (#18919): URL-safe bearer tokens.
//
// A token is formed from exactly 32 entropy bytes — 256 bits from
// the source bytes, never a number inferred from the encoded
// length — and rendered in the `base64url-nopad` profile: RFC 4648
// §5's URL-safe alphabet with no `=` padding, which makes the
// canonical text 43 characters. The encoding is reversible and
// carries no entropy of its own. A token is a bearer secret, so the
// artifact is always classified [`Classification::Secret`] and its
// material lives in [`SecretBytes`] under the GEN-01 redaction
// rules. Generation is in memory only, on the GEN-01 entropy seam;
// an entropy failure at either draw returns no artifact, never a
// partial token.

/// The number of entropy bytes one URL-safe token is formed from.
pub const TOKEN_URLSAFE_BYTE_LEN: usize = 32;

/// The length of the canonical token text: 43 unpadded base64url
/// characters for [`TOKEN_URLSAFE_BYTE_LEN`] bytes.
pub const TOKEN_URLSAFE_TEXT_LEN: usize = 43;

/// The entropy of one URL-safe token, in bits: exactly the 256 bits
/// of its [`TOKEN_URLSAFE_BYTE_LEN`] source bytes. The encoded text
/// is 43 characters, but the encoding adds no entropy, so the count
/// is never derived from the text length.
pub const TOKEN_URLSAFE_ENTROPY_BITS: u32 = 256;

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
fn encode_base64url_nopad(bytes: &[u8]) -> String {
    encode_base64_nopad(bytes, BASE64URL_ALPHABET)
}

/// Generate one URL-safe bearer token artifact.
///
/// Draws exactly [`TOKEN_URLSAFE_BYTE_LEN`] entropy bytes for the
/// token, then the [`ArtifactId`] draw every generator in this
/// module makes. On any entropy failure no artifact is returned.
pub fn generate_token_urlsafe(
    entropy: &mut dyn EntropySource,
) -> Result<GeneratedArtifact, GenerateError> {
    let mut bytes = Zeroizing::new([0u8; TOKEN_URLSAFE_BYTE_LEN]);
    entropy
        .fill(&mut *bytes)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    let text = Zeroizing::new(encode_base64url_nopad(&*bytes));
    debug_assert_eq!(text.len(), TOKEN_URLSAFE_TEXT_LEN);

    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: CONTRACT_VERSION,
        algorithm: Algorithm::TokenUrlsafe,
        format: Format::Base64UrlNoPad,
        locator: None,
        effective_entropy_bits: TOKEN_URLSAFE_ENTROPY_BITS as f64,
        password_profile: None,
        passphrase: None,
        password_constraints: None,
        material: Material::Secret(SecretBytes(Zeroizing::new(text.as_bytes().to_vec()))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            for _ in 0..100 {
                let path = std::env::temp_dir().join(format!(
                    "fleet-generate-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create isolated test directory: {error}"),
                }
            }
            panic!("unable to create unique test directory")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Oracle fixture: deterministic entropy that counts draws, so a
    /// test can prove a refused request drew nothing.
    struct CountingEntropy {
        next: u8,
        draws: usize,
    }

    struct InputEntropy {
        material: Vec<u8>,
        draws: usize,
    }

    struct ConstantEntropy(u8);

    struct PatternEntropy {
        next_index: u8,
    }

    struct FallbackEntropy {
        calls: usize,
        fallback_choice: u8,
    }

    impl CountingEntropy {
        fn new(start: u8) -> Self {
            CountingEntropy {
                next: start,
                draws: 0,
            }
        }
    }

    impl EntropySource for CountingEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            for b in buf.iter_mut() {
                *b = self.next;
                self.next = self.next.wrapping_add(1);
            }
            Ok(())
        }
    }

    impl EntropySource for ConstantEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            buf.fill(self.0);
            Ok(())
        }
    }

    impl EntropySource for PatternEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            buf.fill(0);
            if let Some(first) = buf.first_mut() {
                *first = self.next_index;
                self.next_index = self.next_index.wrapping_add(1);
            }
            Ok(())
        }
    }

    impl EntropySource for FallbackEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.calls += 1;
            buf.fill(if self.calls == 257 {
                self.fallback_choice
            } else {
                0
            });
            Ok(())
        }
    }

    impl EntropySource for InputEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            if self.draws == 1 {
                if buf.len() != self.material.len() {
                    return Err(EntropyError);
                }
                buf.copy_from_slice(&self.material);
            } else {
                buf.fill(0xa5);
            }
            Ok(())
        }
    }

    /// Oracle fixture: entropy that always fails.
    struct FailingEntropy {
        draws: usize,
    }

    impl EntropySource for FailingEntropy {
        fn fill(&mut self, _buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            Err(EntropyError)
        }
    }

    /// Oracle fixture: entropy that fills the material and then fails
    /// on the ID draw, the partial-failure case.
    struct FailSecondDraw {
        draws: usize,
    }

    impl EntropySource for FailSecondDraw {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            if self.draws == 1 {
                buf.fill(0xAB);
                Ok(())
            } else {
                Err(EntropyError)
            }
        }
    }

    /// Oracle fixture: a signer stub with a chosen private-key answer.
    struct StubSigner {
        private: bool,
    }

    impl Signer for StubSigner {
        fn holds_private_key(&self) -> bool {
            self.private
        }
    }

    /// Oracle fixture: a sink that records what it was given.
    #[derive(Default)]
    struct RecordingSink {
        calls: usize,
        material: Vec<u8>,
    }

    impl Sink for RecordingSink {
        fn accept(
            &mut self,
            _receipt: &serde_json::Value,
            material: &[u8],
        ) -> Result<(), GenerateError> {
            self.calls += 1;
            self.material = material.to_vec();
            Ok(())
        }
    }

    /// The marker byte pattern the fixture writes, as lowercase hex,
    /// so scans can look for the material in any rendering.
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn assert_no_material(text: &str, material: &[u8]) {
        assert!(
            !text.contains(&hex(material)),
            "hex of material leaked: {text}"
        );
        let decimal = format!("{material:?}");
        assert!(
            !text.contains(&decimal),
            "decimal list of material leaked: {text}"
        );
    }

    #[test]
    fn secret_random_bytes_round_trip() {
        let mut e = CountingEntropy::new(0x10);
        let a = generate(&GenerateRequest::secret_random_bytes(16), &mut e, None).unwrap();
        assert_eq!(
            a.secret().unwrap().expose(),
            &[
                0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
                0x1e, 0x1f
            ]
        );
        assert_eq!(a.classification(), Classification::Secret);
        assert_eq!(a.algorithm(), Algorithm::RandomBytes { len: 16 });
        assert_eq!(a.format(), Format::Raw);
        assert_eq!(a.version(), CONTRACT_VERSION);
        assert_eq!(a.effective_entropy_bits(), 128.0);
        assert_eq!(a.receipt()["effective_entropy_bits"].as_f64(), Some(128.0));
        assert!(a.public().is_none());
        assert_eq!(e.draws, 2, "one draw for material, one for the id");
    }

    proptest! {
        /// Oracle: a uniformly drawn raw byte string of length N has exactly 256^N
        /// possible values, so log2(space) is 8*N bits.
        #[test]
        fn effective_entropy_matches_raw_byte_space(len in 16usize..=MAX_RANDOM_BYTES) {
            let oracle_bits = (len as u32) * 8;
            let request = GenerateRequest::secret_random_bytes(len);
            let artifact = generate(&request, &mut CountingEntropy::new(0), None).unwrap();
            prop_assert_eq!(artifact.effective_entropy_bits(), f64::from(oracle_bits));
            prop_assert_eq!(
                artifact.receipt()["effective_entropy_bits"].as_f64(),
                Some(f64::from(oracle_bits))
            );
        }
    }

    #[test]
    fn below_floor_refuses_before_drawing_entropy() {
        let request = GenerateRequest::secret_random_bytes(15);
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate(&request, &mut entropy, None),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        assert_eq!(entropy.draws, 0, "below-floor request drew entropy");
    }

    fn encoded_random_bytes_request(len: usize, format: Format) -> GenerateRequest {
        GenerateRequest {
            format,
            ..GenerateRequest::secret_random_bytes(len)
        }
        .with_entropy_floor_bits(0)
    }

    fn base16_lower_oracle(bytes: &[u8]) -> Vec<u8> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = Vec::with_capacity(bytes.len() * 2);
        for byte in bytes {
            out.push(HEX[usize::from(byte >> 4)]);
            out.push(HEX[usize::from(byte & 0x0f)]);
        }
        out
    }

    /// Oracle: the lowercase RFC 4648 alphabet maps each input nibble
    /// independently; the fixture bytes make every output digit visible.
    #[test]
    fn random_bytes_base16_lower_matches_canonical_vector() {
        let mut e = CountingEntropy::new(0);
        let artifact = generate(
            &encoded_random_bytes_request(4, Format::Base16Lower),
            &mut e,
            None,
        )
        .unwrap();
        assert_eq!(artifact.secret().unwrap().expose(), b"00010203");
        assert_eq!(artifact.format(), Format::Base16Lower);
        assert_eq!(artifact.receipt()["format"], "base16-lower");
        assert_eq!(
            artifact.receipt()["encoding_registry_version"],
            ENCODING_REGISTRY_VERSION
        );
        assert_eq!(artifact.receipt()["length"], 8);
        assert_eq!(artifact.effective_entropy_bits(), 32.0);
        assert_eq!(artifact.classification(), Classification::Secret);
        assert_no_material(
            &format!("{:?}", artifact),
            artifact.secret().unwrap().expose(),
        );
    }

    /// Oracle: RFC 4648 §5's independent decoder recovers the original
    /// random bytes from the registry's canonical unpadded Base64URL text.
    #[test]
    fn random_bytes_base64url_nopad_round_trip() {
        let mut e = CountingEntropy::new(0);
        let artifact = generate(
            &encoded_random_bytes_request(3, Format::Base64UrlNoPad),
            &mut e,
            None,
        )
        .unwrap();
        let encoded = std::str::from_utf8(artifact.secret().unwrap().expose()).unwrap();
        assert_eq!(encoded, "AAEC");
        assert_eq!(decode_base64url_nopad(encoded), [0, 1, 2]);
        assert_eq!(artifact.format(), Format::Base64UrlNoPad);
    }

    /// Acceptance oracle: the exact RFC 4648 §4 vector [0xfb, 0xff]
    /// uses the standard alphabet and required padding; the decoder
    /// below is independent of the production encoder.
    #[test]
    fn random_bytes_base64_std_pad_matches_rfc4648_fixture() {
        let mut entropy = InputEntropy {
            material: vec![0xfb, 0xff],
            draws: 0,
        };
        let artifact = generate(
            &encoded_random_bytes_request(2, Format::Base64StdPad),
            &mut entropy,
            None,
        )
        .expect("standard padded Base64 is supported for random bytes");
        let encoded = artifact.secret().expect("secret output").expose();
        assert_eq!(encoded, b"+/8=");
        assert_eq!(
            decode_base64_standard_padded(encoded).unwrap(),
            [0xfb, 0xff]
        );
        assert_eq!(artifact.format(), Format::Base64StdPad);
        assert_eq!(artifact.receipt()["format"], "base64-std-pad");
        assert_eq!(artifact.format().encoding_registry_version(), Some(1));
        assert_eq!(artifact.algorithm(), Algorithm::RandomBytes { len: 2 });
        assert_eq!(artifact.classification(), Classification::Secret);
        assert_eq!(artifact.receipt()["length"], 4);
        assert!(decode_base64_standard_padded(b"-_8=").is_err());
        assert!(decode_base64_standard_padded(b"+/8").is_err());
        assert!(decode_base64_standard_padded(b"+/9=").is_err());
        assert_eq!(
            entropy.draws, 2,
            "one draw for the two input bytes and one for the id"
        );
        assert_no_material(&format!("{:?}", artifact), encoded);
        assert_no_material(&artifact.receipt().to_string(), encoded);
    }

    proptest! {
        /// Invariant: standard Base64 output is canonical and decodes to
        /// exactly the source bytes. The decoder below is independent of
        /// the production encoder and rejects bad alphabet/padding bits.
        #[test]
        fn random_bytes_base64_std_pad_round_trip_is_canonical(source in proptest::collection::vec(any::<u8>(), 1..128)) {
            let mut entropy = InputEntropy { material: source.clone(), draws: 0 };
            let artifact = generate(
                &encoded_random_bytes_request(source.len(), Format::Base64StdPad),
                &mut entropy,
                None,
            ).expect("standard padded Base64 is supported for random bytes");
            let encoded = artifact.secret().expect("secret output").expose();
            let decoded = decode_base64_standard_padded(encoded);
            prop_assert_eq!(decoded, Ok(source.clone()));
            prop_assert_eq!(encoded.len(), source.len().div_ceil(3) * 4);
            prop_assert_eq!(artifact.format().as_str(), "base64-std-pad");
            prop_assert_eq!(artifact.format().encoding_registry_version(), Some(ENCODING_REGISTRY_VERSION));
            prop_assert_eq!(artifact.algorithm(), Algorithm::RandomBytes { len: source.len() });
        }
    }

    proptest! {
        /// Invariant: canonical Base16 decodes exactly to the generated bytes.
        /// Oracle: this test's independent nibble encoder and decoder.
        #[test]
        fn random_bytes_base16_round_trip_is_canonical(source in proptest::collection::vec(any::<u8>(), 1..128)) {
            let mut entropy = InputEntropy { material: source.clone(), draws: 0 };
            let artifact = generate(
                &encoded_random_bytes_request(source.len(), Format::Base16Lower),
                &mut entropy,
                None,
            ).expect("valid Base16 request");
            let encoded = artifact.secret().expect("secret output").expose();
            let decoded: Result<Vec<u8>, _> = encoded.chunks_exact(2).map(|pair| {
                let nibble = |c: u8| match c {
                    b'0'..=b'9' => Ok(c - b'0'),
                    b'a'..=b'f' => Ok(c - b'a' + 10),
                    _ => Err(()),
                };
                Ok::<u8, ()>((nibble(pair[0])? << 4) | nibble(pair[1])?)
            }).collect();
            prop_assert_eq!(decoded.unwrap(), source.clone());
            prop_assert_eq!(encoded.len(), source.len() * 2);
            prop_assert_eq!(encoded, base16_lower_oracle(&source));
            prop_assert_eq!(artifact.format().encoding_registry_version(), Some(ENCODING_REGISTRY_VERSION));
        }
    }

    #[test]
    fn entropy_failure_returns_no_artifact() {
        let mut e = FailingEntropy { draws: 0 };
        let r = generate(&GenerateRequest::secret_random_bytes(32), &mut e, None);
        assert!(matches!(r, Err(GenerateError::EntropyUnavailable)));
        assert_eq!(e.draws, 1);
    }

    #[test]
    fn entropy_failure_after_material_returns_no_artifact() {
        let mut e = FailSecondDraw { draws: 0 };
        let r = generate(&GenerateRequest::secret_random_bytes(32), &mut e, None);
        assert!(matches!(r, Err(GenerateError::EntropyUnavailable)));
        assert_eq!(e.draws, 2);
    }

    #[test]
    fn refused_requests_draw_no_entropy() {
        let cases: Vec<(GenerateRequest, Option<StubSigner>)> = vec![
            (
                GenerateRequest {
                    version: CONTRACT_VERSION + 1,
                    ..GenerateRequest::secret_random_bytes(16)
                },
                None,
            ),
            (GenerateRequest::secret_random_bytes(0), None),
            (
                GenerateRequest::secret_random_bytes(MAX_RANDOM_BYTES + 1),
                None,
            ),
            (
                GenerateRequest::secret_random_bytes(16),
                Some(StubSigner { private: false }),
            ),
            (
                GenerateRequest::secret_random_bytes(16),
                Some(StubSigner { private: true }),
            ),
        ];
        for (req, signer) in cases {
            let mut e = CountingEntropy::new(0);
            let r = generate(&req, &mut e, signer.as_ref().map(|s| s as &dyn Signer));
            assert!(r.is_err(), "request should be refused: {req:?}");
            assert_eq!(e.draws, 0, "refused request drew entropy: {req:?}");
        }
    }

    #[test]
    fn error_classes_are_distinct() {
        let mut e = CountingEntropy::new(0);
        let bad_version = GenerateRequest {
            version: 0,
            ..GenerateRequest::secret_random_bytes(16)
        };
        assert!(matches!(
            generate(&bad_version, &mut e, None),
            Err(GenerateError::InvalidRequest(_))
        ));
        assert!(matches!(
            generate(&GenerateRequest::secret_random_bytes(0), &mut e, None),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        let public_only = StubSigner { private: false };
        assert!(matches!(
            generate(
                &GenerateRequest::secret_random_bytes(16),
                &mut e,
                Some(&public_only)
            ),
            Err(GenerateError::SignerDenied(_))
        ));
        let private = StubSigner { private: true };
        assert!(matches!(
            generate(
                &GenerateRequest::secret_random_bytes(16),
                &mut e,
                Some(&private)
            ),
            Err(GenerateError::UnsupportedCapability(_))
        ));
    }

    #[test]
    fn public_value_is_not_secret_material() {
        let mut e = CountingEntropy::new(0x40);
        let req = GenerateRequest {
            classification: Classification::Public,
            ..GenerateRequest::secret_random_bytes(16)
        };
        let a = generate(&req, &mut e, None).unwrap();
        assert!(
            a.secret().is_none(),
            "public material must not read as secret"
        );
        assert_eq!(
            a.public().unwrap(),
            &[
                0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d,
                0x4e, 0x4f
            ]
        );
        assert_eq!(a.classification(), Classification::Public);
    }

    #[test]
    fn debug_errors_and_receipt_never_show_secret_bytes() {
        let mut e = CountingEntropy::new(0xC0);
        let mut req = GenerateRequest::secret_random_bytes(24);
        req.locator = Some("hosts/example/session".to_string());
        let a = generate(&req, &mut e, None).unwrap();
        let material = a.secret().unwrap().expose().to_vec();

        let debug = format!("{a:?}");
        assert!(debug.contains("redacted"), "{debug}");
        assert_no_material(&debug, &material);
        assert_no_material(&format!("{:?}", a.secret().unwrap()), &material);

        let receipt = a.receipt().to_string();
        assert_no_material(&receipt, &material);
        assert!(
            receipt.contains("\"classification\":\"secret\""),
            "{receipt}"
        );
        assert!(receipt.contains("\"length\":24"), "{receipt}");

        let mut sink = RecordingSink::default();
        let err = materialize(&a, &mut sink, OutputPolicy::default()).unwrap_err();
        assert_no_material(&err.to_string(), &material);
        assert_no_material(&format!("{err:?}"), &material);
        assert_eq!(sink.calls, 0);
    }

    #[test]
    fn materialize_refuses_secret_without_reveal_policy() {
        let mut e = CountingEntropy::new(1);
        let a = generate(&GenerateRequest::secret_random_bytes(16), &mut e, None).unwrap();
        let mut sink = RecordingSink::default();
        assert!(matches!(
            materialize(&a, &mut sink, OutputPolicy::default()),
            Err(GenerateError::SinkDenied(_))
        ));
        assert_eq!(
            sink.calls, 0,
            "a refused materialization must not reach the sink"
        );
        materialize(
            &a,
            &mut sink,
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        assert_eq!(sink.calls, 1);
        assert_eq!(sink.material, a.secret().unwrap().expose());
    }

    /// Oracle: the generated public/secret bytes must appear only at
    /// their respective paths, with exact Unix permission modes.
    #[cfg(unix)]
    #[test]
    fn file_pair_sink() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TestDirectory::new();
        let public_path = dir.0.join("public.bin");
        let secret_path = dir.0.join("secret.bin");

        let mut public_entropy = CountingEntropy::new(0x10);
        let public_request = GenerateRequest {
            classification: Classification::Public,
            ..GenerateRequest::secret_random_bytes(16)
        };
        let public = generate(&public_request, &mut public_entropy, None).unwrap();

        let mut secret_entropy = CountingEntropy::new(0x80);
        let secret = generate(
            &GenerateRequest::secret_random_bytes(16),
            &mut secret_entropy,
            None,
        )
        .unwrap();

        let sink = FilePairSink::new(&public_path, &secret_path);
        sink.materialize_pair(
            &public,
            &secret,
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();

        assert_eq!(fs::read(&public_path).unwrap(), public.public().unwrap());
        assert_eq!(
            fs::read(&secret_path).unwrap(),
            secret.secret().unwrap().expose()
        );
        assert_eq!(
            fs::metadata(&public_path).unwrap().permissions().mode() & 0o777,
            0o644,
            "public output mode oracle"
        );
        assert_eq!(
            fs::metadata(&secret_path).unwrap().permissions().mode() & 0o777,
            0o600,
            "secret output mode oracle"
        );
    }

    /// Oracle: a denied secret reveal creates neither output path.
    #[cfg(unix)]
    #[test]
    fn file_pair_sink_refuses_secret_without_reveal_policy() {
        let dir = TestDirectory::new();
        let public_path = dir.0.join("public.bin");
        let secret_path = dir.0.join("secret.bin");

        let mut public_entropy = CountingEntropy::new(0x10);
        let public = generate(
            &GenerateRequest {
                classification: Classification::Public,
                ..GenerateRequest::secret_random_bytes(16)
            },
            &mut public_entropy,
            None,
        )
        .unwrap();
        let mut secret_entropy = CountingEntropy::new(0x80);
        let secret = generate(
            &GenerateRequest::secret_random_bytes(16),
            &mut secret_entropy,
            None,
        )
        .unwrap();

        let sink = FilePairSink::new(&public_path, &secret_path);
        assert!(matches!(
            sink.materialize_pair(&public, &secret, OutputPolicy::default()),
            Err(GenerateError::SinkDenied(_))
        ));
        assert!(!public_path.exists(), "denied output created a public file");
        assert!(!secret_path.exists(), "denied output created a secret file");
    }

    /// Parse one ustar entry at `offset` in an archive-sink test stream,
    /// verifying the header checksum and magic against the ustar layout.
    /// Returns (name, mode, data, next_offset).
    fn parse_archive_entry(stream: &[u8], offset: usize) -> (String, u32, Vec<u8>, usize) {
        let header = &stream[offset..offset + 512];
        let name_end = header[..100].iter().position(|b| *b == 0).unwrap();
        let name = String::from_utf8(header[..name_end].to_vec()).unwrap();
        let parse_octal = |field: &[u8]| {
            let text: String = field
                .iter()
                .take_while(|b| **b != 0 && **b != b' ')
                .map(|b| *b as char)
                .collect();
            u64::from_str_radix(text.trim(), 8).unwrap()
        };
        let mode = parse_octal(&header[100..108]) as u32;
        let size = parse_octal(&header[124..136]) as usize;
        // Oracle: the stored checksum is the sum of the header bytes
        // with the checksum field itself counted as spaces.
        let stored = parse_octal(&header[148..156]);
        let computed: u64 = header
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    u64::from(b' ')
                } else {
                    u64::from(*b)
                }
            })
            .sum();
        assert_eq!(stored, computed, "ustar checksum oracle");
        assert_eq!(&header[257..263], b"ustar\0", "ustar magic oracle");
        let data = stream[offset + 512..offset + 512 + size].to_vec();
        let next = offset + 512 + size.div_ceil(512) * 512;
        (name, mode, data, next)
    }

    fn archive_test_pair() -> (GeneratedArtifact, GeneratedArtifact) {
        let mut public_entropy = CountingEntropy::new(0x10);
        let public = generate(
            &GenerateRequest {
                classification: Classification::Public,
                ..GenerateRequest::secret_random_bytes(16)
            },
            &mut public_entropy,
            None,
        )
        .unwrap();
        let mut secret_entropy = CountingEntropy::new(0x80);
        let secret = generate(
            &GenerateRequest::secret_random_bytes(24),
            &mut secret_entropy,
            None,
        )
        .unwrap();
        (public, secret)
    }

    /// Oracle: the archive holds exactly a material-free receipt entry
    /// (0644), the public material entry (0644) and the secret material
    /// entry (0600), in that order, followed by the zero end blocks;
    /// parsing the entries back recovers both materials byte-exactly.
    #[test]
    fn archive_sink_separates_public_and_secret_entries() {
        let (public, secret) = archive_test_pair();
        let mut sink = ArchiveSink::new(Vec::new());
        sink.materialize_archive(
            &public,
            &secret,
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        let stream = sink.into_inner();
        assert_eq!(stream.len() % 512, 0, "archive is block aligned");

        let (name, mode, data, next) = parse_archive_entry(&stream, 0);
        assert_eq!(name, "receipt.json");
        assert_eq!(mode, 0o644, "receipt entry mode oracle");
        let receipts: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(receipts["public"], public.receipt());
        assert_eq!(receipts["secret"], secret.receipt());
        let receipt_text = String::from_utf8(data).unwrap();
        assert_no_material(&receipt_text, secret.secret().unwrap().expose());
        assert_no_material(&receipt_text, public.public().unwrap());

        let (name, mode, data, next) = parse_archive_entry(&stream, next);
        assert_eq!(name, "public.bin");
        assert_eq!(mode, 0o644, "public entry mode oracle");
        assert_eq!(data, public.public().unwrap());

        let (name, mode, data, next) = parse_archive_entry(&stream, next);
        assert_eq!(name, "secret.bin");
        assert_eq!(mode, 0o600, "secret entry mode oracle");
        assert_eq!(data, secret.secret().unwrap().expose());

        assert_eq!(stream.len() - next, 1024, "two zero end blocks");
        assert!(stream[next..].iter().all(|b| *b == 0));
    }

    /// Oracle: a denied secret reveal — or a misclassified pair —
    /// writes no archive bytes at all.
    #[test]
    fn archive_sink_refuses_without_reveal_or_on_misclassification() {
        let (public, secret) = archive_test_pair();

        let mut denied = ArchiveSink::new(Vec::new());
        assert!(matches!(
            denied.materialize_archive(&public, &secret, OutputPolicy::default()),
            Err(GenerateError::SinkDenied(_))
        ));
        assert!(denied.into_inner().is_empty(), "denied archive wrote bytes");

        let mut swapped = ArchiveSink::new(Vec::new());
        assert!(matches!(
            swapped.materialize_archive(
                &secret,
                &public,
                OutputPolicy {
                    reveal_secret: true,
                },
            ),
            Err(GenerateError::SinkDenied(
                "public output requires public material"
            ))
        ));
        assert!(swapped.into_inner().is_empty());

        let mut wrong_secret = ArchiveSink::new(Vec::new());
        assert!(matches!(
            wrong_secret.materialize_archive(
                &public,
                &public,
                OutputPolicy {
                    reveal_secret: true,
                },
            ),
            Err(GenerateError::SinkDenied(
                "secret output requires secret material"
            ))
        ));
        assert!(wrong_secret.into_inner().is_empty());
    }

    /// Oracle: writer failures surface only the static archive reason,
    /// never the writer's own message.
    #[test]
    fn archive_sink_redacts_writer_errors() {
        struct FailingWriter;
        impl Write for FailingWriter {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("sensitive-writer-message"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (public, secret) = archive_test_pair();
        let error = ArchiveSink::new(FailingWriter)
            .materialize_archive(
                &public,
                &secret,
                OutputPolicy {
                    reveal_secret: true,
                },
            )
            .unwrap_err();
        assert_eq!(
            error,
            GenerateError::SinkFailure("unable to write archive material")
        );
        assert!(!error.to_string().contains("sensitive-writer-message"));
        assert!(!format!("{error:?}").contains("sensitive-writer-message"));
    }

    proptest! {
        // Oracle: for arbitrary material lengths — including lengths
        // crossing the 512-byte block boundary — parsing the archive
        // entries back recovers both materials byte-exactly, with the
        // secret entry at mode 0600 and the public entry at 0644.
        #[test]
        fn archive_sink_binary_round_trip(
            public_len in 16usize..600,
            secret_len in 16usize..600,
        ) {
            let mut public_entropy = CountingEntropy::new(0x10);
            let public = generate(
                &GenerateRequest {
                    classification: Classification::Public,
                    ..GenerateRequest::secret_random_bytes(public_len)
                },
                &mut public_entropy,
                None,
            )
            .unwrap();
            let mut secret_entropy = CountingEntropy::new(0x80);
            let secret = generate(
                &GenerateRequest::secret_random_bytes(secret_len),
                &mut secret_entropy,
                None,
            )
            .unwrap();
            let mut sink = ArchiveSink::new(Vec::new());
            sink.materialize_archive(
                &public,
                &secret,
                OutputPolicy {
                    reveal_secret: true,
                },
            )
            .unwrap();
            let stream = sink.into_inner();
            let (_, _, _, next) = parse_archive_entry(&stream, 0);
            let (_, mode, data, next) = parse_archive_entry(&stream, next);
            prop_assert_eq!(mode, 0o644);
            prop_assert_eq!(data, public.public().unwrap());
            let (_, mode, data, _) = parse_archive_entry(&stream, next);
            prop_assert_eq!(mode, 0o600);
            prop_assert_eq!(data, secret.secret().unwrap().expose());
        }
    }

    /// Oracle: stdout contains exactly the selected material bytes; receipts
    /// and diagnostics stay out of the material stream, and secrets require
    /// an explicit reveal policy before any bytes are written.
    #[test]
    fn stdout_sink() {
        let mut public_entropy = CountingEntropy::new(0x20);
        let public = generate(
            &GenerateRequest {
                classification: Classification::Public,
                ..GenerateRequest::secret_random_bytes(16)
            },
            &mut public_entropy,
            None,
        )
        .unwrap();
        let receipt = public.receipt().to_string();
        let mut stdout = Vec::new();
        materialize(
            &public,
            &mut StdoutSink::new(&mut stdout),
            OutputPolicy::default(),
        )
        .unwrap();
        assert_eq!(stdout, public.public().unwrap());
        assert!(!String::from_utf8_lossy(&stdout).contains(&receipt));

        let mut secret_entropy = CountingEntropy::new(0x80);
        let secret = generate(
            &GenerateRequest::secret_random_bytes(16),
            &mut secret_entropy,
            None,
        )
        .unwrap();
        let mut denied_stdout = Vec::new();
        assert!(matches!(
            materialize(
                &secret,
                &mut StdoutSink::new(&mut denied_stdout),
                OutputPolicy::default(),
            ),
            Err(GenerateError::SinkDenied(_))
        ));
        assert!(denied_stdout.is_empty());

        let secret_material = secret.secret().unwrap().expose();
        let secret_receipt = secret.receipt().to_string();
        let mut revealed_stdout = Vec::new();
        materialize(
            &secret,
            &mut StdoutSink::new(&mut revealed_stdout),
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        assert_eq!(revealed_stdout, secret_material);
        assert!(!String::from_utf8_lossy(&revealed_stdout).contains(&secret_receipt));
        assert_no_material(&secret_receipt, secret_material);
    }

    /// Oracle: JSON contains one material-free receipt plus a distinct
    /// base64 material field; secret output is empty until reveal is explicit.
    #[test]
    fn json_sink_keeps_receipt_separate_from_material() {
        let mut public_entropy = CountingEntropy::new(0x20);
        let public = generate(
            &GenerateRequest {
                classification: Classification::Public,
                ..GenerateRequest::secret_random_bytes(16)
            },
            &mut public_entropy,
            None,
        )
        .unwrap();
        let mut public_json = Vec::new();
        materialize(
            &public,
            &mut JsonSink::new(&mut public_json),
            OutputPolicy::default(),
        )
        .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&public_json).unwrap();
        assert_eq!(envelope["receipt"], public.receipt());
        assert_eq!(envelope.as_object().unwrap().len(), 2);
        assert_eq!(
            envelope["material_base64"],
            String::from_utf8(encode_base64_standard_padded(public.public().unwrap()).to_vec())
                .unwrap()
        );
        assert!(envelope["receipt"].get("material").is_none());

        let mut secret_entropy = CountingEntropy::new(0x80);
        let secret = generate(
            &GenerateRequest::secret_random_bytes(16),
            &mut secret_entropy,
            None,
        )
        .unwrap();
        let mut denied_json = Vec::new();
        assert!(matches!(
            materialize(
                &secret,
                &mut JsonSink::new(&mut denied_json),
                OutputPolicy::default(),
            ),
            Err(GenerateError::SinkDenied(_))
        ));
        assert!(denied_json.is_empty());

        let secret_receipt = secret.receipt();
        let secret_material = secret.secret().unwrap().expose();
        assert_no_material(&secret_receipt.to_string(), secret_material);
        let mut revealed_json = Vec::new();
        materialize(
            &secret,
            &mut JsonSink::new(&mut revealed_json),
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        let revealed: serde_json::Value = serde_json::from_slice(&revealed_json).unwrap();
        assert_eq!(revealed["receipt"], secret_receipt);
        assert_eq!(revealed.as_object().unwrap().len(), 2);
        assert_eq!(
            revealed["material_base64"],
            String::from_utf8(encode_base64_standard_padded(secret_material).to_vec()).unwrap()
        );
        assert!(!revealed["receipt"].to_string().contains(
            &String::from_utf8(encode_base64_standard_padded(secret_material).to_vec()).unwrap()
        ));
    }

    /// Oracle: writer-provided errors (which may contain material) never
    /// escape as diagnostics; the sink exposes only a static failure.
    #[test]
    fn json_sink_redacts_writer_errors() {
        struct FailingWriter;
        impl Write for FailingWriter {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("sensitive-writer-message"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let error = JsonSink::new(FailingWriter)
            .accept(&serde_json::json!({}), b"secret")
            .unwrap_err();
        assert!(!error.to_string().contains("sensitive-writer-message"));
        assert!(!format!("{error:?}").contains("sensitive-writer-message"));
    }

    proptest! {
        // Oracle: parsing the envelope preserves the original receipt and
        // independently decoding its Base64 field recovers arbitrary bytes.
        #[test]
        fn json_sink_binary_round_trip(material in proptest::collection::vec(any::<u8>(), 0..1024)) {
            let receipt = serde_json::json!({"classification": "public", "locator": "quote\"\\\n"});
            let mut sink = JsonSink::new(Vec::new());
            sink.accept(&receipt, &material).unwrap();
            let envelope: serde_json::Value = serde_json::from_slice(&sink.into_inner()).unwrap();
            prop_assert_eq!(&envelope["receipt"], &receipt);
            // Decode through the ID registry's canonical decoder.
            let encoded = envelope["material_base64"].as_str().unwrap();
            let decoded = decode_base64_nopad_std(encoded.trim_end_matches('=')).unwrap();
            prop_assert_eq!(decoded, material);
        }
    }

    /// Oracle: the default secret reveal policy refuses before any YAML
    /// output; explicit reveal preserves the exact receipt and material bytes.
    #[test]
    fn yaml_sink_requires_reveal_and_preserves_receipt() {
        let mut entropy = CountingEntropy::new(0x80);
        let artifact = generate(
            &GenerateRequest::secret_random_bytes(16),
            &mut entropy,
            None,
        )
        .unwrap();
        let mut denied = YamlSink::new(Vec::new());
        assert_eq!(
            materialize(&artifact, &mut denied, OutputPolicy::default()),
            Err(GenerateError::SinkDenied(
                "output policy does not allow a secret reveal"
            ))
        );
        assert!(denied.into_inner().is_empty());

        let mut allowed = YamlSink::new(Vec::new());
        materialize(
            &artifact,
            &mut allowed,
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        let output = allowed.into_inner();
        let text = std::str::from_utf8(&output).unwrap();
        let mut lines = text.lines();
        let receipt: serde_json::Value =
            serde_json::from_str(lines.next().unwrap().strip_prefix("receipt: ").unwrap()).unwrap();
        assert_eq!(receipt, artifact.receipt());
        let encoded: String = serde_json::from_str(
            lines
                .next()
                .unwrap()
                .strip_prefix("material_base64: ")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            decode_base64_nopad_std(encoded.trim_end_matches('=')).unwrap(),
            artifact.secret().unwrap().expose()
        );
        assert!(lines.next().is_none());
        assert!(text.ends_with('\n'));
    }

    /// Oracle: the specified YAML 1.2 two-field mapping has exact golden
    /// bytes, including RFC 4648 alphabet/padding and JSON locator escaping.
    #[test]
    fn yaml_sink_exact_mapping_and_escaped_locator() {
        let receipt = serde_json::json!({"locator": "quote\"\\\n\r\t\u{0}: # 雪"});
        let mut sink = YamlSink::new(Vec::new());
        sink.accept(&receipt, &[0xfb, 0xff, 0x00, 0x01]).unwrap();
        assert_eq!(
            sink.into_inner(),
            b"receipt: {\"locator\":\"quote\\\"\\\\\\n\\r\\t\\u0000: # \xe9\x9b\xaa\"}\nmaterial_base64: \"+/8AAQ==\"\n"
        );
    }

    /// Oracle: errors at each output byte boundary (including inside receipt
    /// serialization) expose only static diagnostics, never writer messages.
    #[test]
    fn yaml_sink_redacts_writer_and_serialization_failures() {
        struct FailAfter(usize);
        impl Write for FailAfter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.0 == 0 {
                    return Err(std::io::Error::other("sensitive-writer-message"));
                }
                let written = self.0.min(bytes.len());
                self.0 -= written;
                Ok(written)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let receipt = serde_json::json!({"locator": "fixture"});
        let receipt_end = b"receipt: ".len() + serde_json::to_vec(&receipt).unwrap().len();
        let mut good = YamlSink::new(Vec::new());
        good.accept(&receipt, b"synthetic-secret").unwrap();
        let output = good.into_inner();
        assert!(output.len() > receipt_end);
        for limit in 0..output.len() {
            let error = YamlSink::new(FailAfter(limit))
                .accept(&receipt, b"synthetic-secret")
                .unwrap_err();
            let reason = if (b"receipt: ".len()..receipt_end).contains(&limit) {
                "unable to serialize YAML receipt"
            } else {
                "unable to write YAML material"
            };
            assert_eq!(error, GenerateError::SinkFailure(reason));
            assert!(!error.to_string().contains("sensitive-writer-message"));
            assert!(!format!("{error:?}").contains("sensitive-writer-message"));
        }
    }

    proptest! {
        // Oracle: the two-field wire grammar preserves a JSON receipt and
        // canonical padded Base64; independent decoding recovers arbitrary bytes.
        #[test]
        fn yaml_sink_binary_round_trip(material in proptest::collection::vec(any::<u8>(), 0..1024)) {
            let receipt = serde_json::json!({"classification": "public", "locator": "quote\"\\\n"});
            let mut sink = YamlSink::new(Vec::new());
            sink.accept(&receipt, &material).unwrap();
            let output = sink.into_inner();
            let text = std::str::from_utf8(&output).unwrap();
            let mut lines = text.lines();
            let parsed: serde_json::Value = serde_json::from_str(
                lines.next().unwrap().strip_prefix("receipt: ").unwrap()
            ).unwrap();
            prop_assert_eq!(parsed, receipt);
            let encoded: String = serde_json::from_str(
                lines.next().unwrap().strip_prefix("material_base64: ").unwrap()
            ).unwrap();
            prop_assert_eq!(encoded.len(), material.len().div_ceil(3) * 4);
            let decoded = decode_base64_nopad_std(encoded.trim_end_matches('=')).unwrap();
            prop_assert_eq!(decoded, material);
            prop_assert!(lines.next().is_none());
            prop_assert!(text.ends_with('\n'));
        }
    }

    /// Oracle: when Bun is installed, its independent YAML 1.2 parser must
    /// recover the exact receipt and Buffer's Base64 decoder the golden bytes.
    #[test]
    fn yaml_sink_independent_bun_parser() {
        use std::process::{Command, Stdio};

        let receipt = serde_json::json!({"locator": "quote\"\\\n\r\t\u{0}: # 雪", "length": 4});
        let mut sink = YamlSink::new(Vec::new());
        sink.accept(&receipt, &[0xfb, 0xff, 0x00, 0x01]).unwrap();
        let output = sink.into_inner();
        let script = r#"
            const text = await Bun.stdin.text();
            const parsed = Bun.YAML.parse(text);
            const expected = JSON.parse(process.argv[1]);
            if (JSON.stringify(parsed.receipt) !== JSON.stringify(expected)) throw Error('receipt mismatch');
            if (Object.keys(parsed).sort().join(',') !== 'material_base64,receipt') throw Error('unexpected fields');
            if (parsed.material_base64 !== '+/8AAQ==') throw Error('encoding mismatch');
            if (!Buffer.from(parsed.material_base64, 'base64').equals(Buffer.from([251,255,0,1]))) throw Error('bytes mismatch');
        "#;
        let mut child = match Command::new("bun")
            .args(["-e", script, &receipt.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("Bun unavailable; core YAML wire oracles remain covered");
                return;
            }
            Err(error) => panic!("start independent YAML parser: {error}"),
        };
        child.stdin.take().unwrap().write_all(&output).unwrap();
        let parsed = child.wait_with_output().unwrap();
        assert!(
            parsed.status.success(),
            "Bun YAML oracle: {}",
            String::from_utf8_lossy(&parsed.stderr)
        );
    }

    #[test]
    fn relocate_keeps_identity_and_same_locator_does_not_alias() {
        let mut e = CountingEntropy::new(0);
        let mut req = GenerateRequest::secret_random_bytes(16);
        req.locator = Some("a".to_string());
        let mut first = generate(&req, &mut e, None).unwrap();
        let second = generate(&req, &mut e, None).unwrap();
        assert_ne!(
            first.id(),
            second.id(),
            "same locator must not alias two objects"
        );

        let id = first.id();
        first.relocate(Some("b".to_string()));
        assert_eq!(first.id(), id, "a rename must preserve identity");
        assert_eq!(first.locator(), Some("b"));
    }

    #[test]
    fn artifact_id_renders_as_opaque_hex() {
        let id = ArtifactId([0xab; ARTIFACT_ID_LEN]);
        let s = id.to_string();
        assert!(s.starts_with("gen-"));
        assert_eq!(s.len(), 4 + 2 * ARTIFACT_ID_LEN);
    }

    #[test]
    fn os_entropy_fills_a_buffer() {
        let a = generate(
            &GenerateRequest::secret_random_bytes(32),
            &mut OsEntropy,
            None,
        )
        .unwrap();
        assert_eq!(a.secret().unwrap().len(), 32);
    }

    // ---- GEN-02 (#18658): ASCII password sampler ----

    fn password_string(a: &GeneratedArtifact) -> String {
        String::from_utf8(a.secret().unwrap().expose().to_vec()).unwrap()
    }

    #[test]
    fn default_password_is_32_visible_ascii() {
        // Oracle: the issue's default — exactly 32 characters from
        // U+0021..=U+007E, classified secret.
        let a = generate_password(&PasswordPolicy::default(), &mut OsEntropy).unwrap();
        let s = password_string(&a);
        assert_eq!(s.len(), 32);
        assert!(s.chars().all(|c| ('\u{21}'..='\u{7e}').contains(&c)), "{s}");
        assert_eq!(a.classification(), Classification::Secret);
        assert_eq!(a.algorithm(), Algorithm::AsciiPassword { len: 32 });
        assert_eq!(
            PasswordPolicy::default().sample_space_count().unwrap(),
            BigUint::pow_small(94, 32).to_decimal(),
            "no requirements: the sample space is all 94^32 strings"
        );
        let bits = PasswordPolicy::default().entropy_bits().unwrap();
        assert!((bits - 32.0 * 94f64.log2()).abs() < 0.01, "{bits}");
        assert_eq!(a.effective_entropy_bits(), bits);
        assert_eq!(a.receipt()["effective_entropy_bits"].as_f64(), Some(bits));
    }

    #[test]
    fn unicode_scalar_alphabet_counts_one_grapheme_per_position() {
        // Oracle: the explicit alphabet entries are one grapheme each,
        // so the generated value contains seven selected entries even
        // though their UTF-8 byte lengths differ.
        let policy = GraphemePasswordPolicy {
            length: 7,
            alphabet: vec!["猫".into(), "🦊".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let artifact = generate_grapheme_password(&policy, &mut CountingEntropy::new(0x40))
            .expect("a valid single-grapheme Unicode alphabet is supported");
        let output = password_string(&artifact);
        assert_eq!(output.graphemes(true).count(), 7, "{output:?}");
        assert!(output.graphemes(true).all(|g| matches!(g, "猫" | "🦊")));
        assert!(output.len() > 7, "the sample covers multibyte UTF-8");
        assert_eq!(artifact.algorithm(), Algorithm::GraphemePassword { len: 7 });
        assert_eq!(artifact.effective_entropy_bits(), 7.0);
        assert_eq!(
            artifact.receipt()["effective_entropy_bits"].as_f64(),
            Some(7.0)
        );
        assert_eq!(artifact.receipt()["generation_length"], 7);
        assert_eq!(
            artifact.receipt()["generation_length_unit"],
            "extended-grapheme-clusters"
        );
    }

    #[test]
    fn grapheme_password_below_floor_refuses_before_drawing_entropy() {
        let policy = GraphemePasswordPolicy {
            length: 4,
            alphabet: vec!["猫".into(), "🦊".into()],
            locator: None,
            entropy_floor_bits: None,
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate_grapheme_password(&policy, &mut entropy),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        assert_eq!(
            entropy.draws, 0,
            "below-floor grapheme password drew entropy"
        );
    }

    #[test]
    fn alphabet_entries_may_be_multiscalar_graphemes() {
        // Oracle: each selected entry stays byte-for-byte intact and
        // the joined password has exactly the requested UAX #29 count.
        let alphabet = vec!["e\u{301}".to_string(), "👨‍👩‍👧‍👦".to_string()];
        let policy = GraphemePasswordPolicy {
            length: 12,
            alphabet: alphabet.clone(),
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let artifact =
            generate_grapheme_password(&policy, &mut CountingEntropy::new(0x10)).unwrap();
        let output = password_string(&artifact);
        let clusters: Vec<_> = output.graphemes(true).collect();
        assert_eq!(clusters.len(), policy.length, "{output:?}");
        assert!(
            clusters
                .iter()
                .all(|cluster| alphabet.iter().any(|candidate| candidate == *cluster))
        );
    }

    #[test]
    fn grapheme_policy_rejects_malformed_alphabet_before_entropy() {
        // Oracle: every explicit alphabet entry must be exactly one
        // grapheme; malformed requests consume no entropy.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["two clusters".into()],
            locator: None,
            entropy_floor_bits: None,
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate_grapheme_password(&policy, &mut entropy),
            Err(GenerateError::InvalidRequest(_))
        ));
        assert_eq!(entropy.draws, 0);
    }

    #[test]
    fn grapheme_password_bounds_rejection_when_units_join() {
        // Oracle: two regional indicators always form one flag grapheme
        // under UAX #29; after the retry bound no invalid artifact may
        // escape.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["🇺".into(), "🇸".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate_grapheme_password(&policy, &mut entropy),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        assert!(entropy.draws >= MAX_GRAPHEME_PASSWORD_ATTEMPTS);
    }

    #[test]
    fn grapheme_password_constraints_require_each_named_class() {
        // Oracle: output membership in each requested class. Constant
        // entropy makes the unconstrained sampler select only `a`, so
        // the old sampler cannot accidentally satisfy this policy.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["a".into(), "A".into(), "0".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let constraints = GraphemePasswordConstraints {
            required_classes: vec![
                GraphemeClassRequirement {
                    name: "uppercase".into(),
                    members: vec!["A".into()],
                },
                GraphemeClassRequirement {
                    name: "digits".into(),
                    members: vec!["0".into()],
                },
            ],
        };
        let artifact = generate_grapheme_password_with_constraints(
            &policy,
            &constraints,
            &mut ConstantEntropy(0),
        )
        .unwrap();
        let output = password_string(&artifact);
        assert!(output.contains('A'), "missing uppercase class: {output:?}");
        assert!(output.contains('0'), "missing digits class: {output:?}");
    }

    #[test]
    fn constrained_grapheme_fallback_is_uniform_and_records_its_use() {
        // Oracle: exact completion counts give two valid strings (A0,
        // 0A); controlled draws of 0 and 1 select each once. Both paths
        // must report log2(2) bits and the fallback receipt metadata.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["a".into(), "A".into(), "0".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let constraints = GraphemePasswordConstraints {
            required_classes: vec![
                GraphemeClassRequirement {
                    name: "uppercase".into(),
                    members: vec!["A".into()],
                },
                GraphemeClassRequirement {
                    name: "digits".into(),
                    members: vec!["0".into()],
                },
            ],
        };

        let mut outputs = Vec::new();
        for fallback_choice in [0, 1] {
            let mut entropy = FallbackEntropy {
                calls: 0,
                fallback_choice,
            };
            let artifact =
                generate_grapheme_password_with_constraints(&policy, &constraints, &mut entropy)
                    .unwrap();
            let output = password_string(&artifact);
            assert!(matches!(output.as_str(), "A0" | "0A"), "{output:?}");
            assert_eq!(artifact.effective_entropy_bits(), 1.0);
            assert_eq!(
                artifact.receipt()["required_classes"],
                serde_json::json!(["uppercase", "digits"])
            );
            assert_eq!(artifact.receipt()["constraint_fallback_used"], true);
            assert_eq!(
                artifact.receipt()["constraint_rejection_attempts"],
                MAX_GRAPHEME_CONSTRAINT_ATTEMPTS
            );
            outputs.push(output);
        }
        outputs.sort();
        assert_eq!(outputs, ["0A", "A0"]);
    }

    #[test]
    fn constrained_grapheme_rejection_accepts_without_fallback() {
        // Oracle: deterministic independent index draws select A then 0,
        // satisfying the policy on the first unconstrained candidate.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["a".into(), "A".into(), "0".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let constraints = GraphemePasswordConstraints {
            required_classes: vec![
                GraphemeClassRequirement {
                    name: "uppercase".into(),
                    members: vec!["A".into()],
                },
                GraphemeClassRequirement {
                    name: "digits".into(),
                    members: vec!["0".into()],
                },
            ],
        };
        let artifact = generate_grapheme_password_with_constraints(
            &policy,
            &constraints,
            &mut CountingEntropy::new(0),
        )
        .unwrap();
        let output = password_string(&artifact);
        assert!(output.contains('A') && output.contains('0'), "{output:?}");
        assert_eq!(artifact.receipt()["constraint_fallback_used"], false);
        assert_eq!(artifact.receipt()["constraint_rejection_attempts"], 1);
        assert_eq!(artifact.effective_entropy_bits(), 1.0);
    }

    #[test]
    fn constrained_grapheme_overlap_is_counted_once_and_invalid_classes_draw_nothing() {
        // Oracle: five of nine two-symbol strings contain uppercase A;
        // overlapping class membership does not double-count outputs.
        let policy = GraphemePasswordPolicy {
            length: 2,
            alphabet: vec!["a".into(), "A".into(), "0".into()],
            locator: None,
            entropy_floor_bits: Some(0),
        };
        let overlapping = GraphemePasswordConstraints {
            required_classes: vec![
                GraphemeClassRequirement {
                    name: "letters".into(),
                    members: vec!["a".into(), "A".into()],
                },
                GraphemeClassRequirement {
                    name: "uppercase".into(),
                    members: vec!["A".into()],
                },
            ],
        };
        let artifact = generate_grapheme_password_with_constraints(
            &policy,
            &overlapping,
            &mut CountingEntropy::new(0),
        )
        .unwrap();
        assert!((artifact.effective_entropy_bits() - 5.0f64.log2()).abs() < 0.0001);

        let unavailable = GraphemePasswordConstraints {
            required_classes: vec![GraphemeClassRequirement {
                name: "missing".into(),
                members: vec!["Z".into()],
            }],
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate_grapheme_password_with_constraints(&policy, &unavailable, &mut entropy),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        assert_eq!(entropy.draws, 0);
    }

    proptest! {
        #[test]
        fn constrained_grapheme_property_preserves_length_alphabet_and_classes(length in 2usize..=24) {
            // Invariant oracle: UnicodeSegmentation checks the requested
            // cluster count, the declared alphabet checks membership, and
            // the explicit class sets check every requirement.
            let alphabet = vec!["a".to_string(), "A".to_string(), "0".to_string(), "猫".to_string()];
            let policy = GraphemePasswordPolicy {
                length,
                alphabet: alphabet.clone(),
                locator: None,
                entropy_floor_bits: Some(0),
            };
            let constraints = GraphemePasswordConstraints {
                required_classes: vec![
                    GraphemeClassRequirement { name: "uppercase".into(), members: vec!["A".into()] },
                    GraphemeClassRequirement { name: "digits".into(), members: vec!["0".into()] },
                ],
            };
            let artifact = generate_grapheme_password_with_constraints(
                &policy,
                &constraints,
                &mut PatternEntropy { next_index: 1 },
            ).unwrap();
            let output = password_string(&artifact);
            let clusters: Vec<_> = output.graphemes(true).collect();
            prop_assert_eq!(clusters.len(), length);
            prop_assert!(clusters.iter().all(|cluster| alphabet.iter().any(|candidate| candidate == *cluster)));
            prop_assert!(clusters.contains(&"A"));
            prop_assert!(clusters.contains(&"0"));
        }
    }

    #[test]
    fn named_grapheme_profiles_use_their_default_alphabets_and_cluster_lengths() {
        // Oracle: each named policy's declared alphabet and default
        // grapheme count; UnicodeSegmentation independently checks the
        // produced length and exact alphabet membership.
        let profiles = [
            (GraphemePasswordProfile::Clear, 24usize),
            (GraphemePasswordProfile::Standard, 32usize),
            (GraphemePasswordProfile::Long, 64usize),
        ];

        for (profile, expected_length) in profiles {
            let policy = profile.default_policy();
            assert_eq!(policy.length, expected_length);
            let alphabet = policy.alphabet.clone();
            match profile {
                GraphemePasswordProfile::Clear => {
                    assert!(alphabet.iter().all(|cluster| {
                        cluster.len() == 1
                            && cluster.chars().all(|c| c.is_ascii_alphanumeric())
                            && !matches!(cluster.as_str(), "I" | "l" | "O" | "0" | "1")
                    }));
                }
                GraphemePasswordProfile::Standard | GraphemePasswordProfile::Long => {
                    let expected: Vec<String> = ('!'..='~').map(String::from).collect();
                    assert_eq!(alphabet, expected);
                }
            }

            let artifact =
                generate_grapheme_password_profile(profile, &mut CountingEntropy::new(0x51))
                    .expect("the built-in profile satisfies its default entropy floor");
            let output = password_string(&artifact);
            let clusters: Vec<_> = output.graphemes(true).collect();
            assert_eq!(clusters.len(), expected_length);
            assert!(
                clusters
                    .iter()
                    .all(|cluster| { alphabet.iter().any(|candidate| candidate == *cluster) })
            );
            assert_eq!(artifact.receipt()["password_profile"], profile.as_str());
        }
    }

    proptest! {
        #[test]
        fn grapheme_password_property_preserves_length_and_alphabet(length in 1usize..=24) {
            // Oracle: UnicodeSegmentation's UAX #29 cluster count and
            // exact membership in the supplied alphabet.
            let alphabet = vec!["猫".to_string(), "🦊".to_string(), "e\u{301}".to_string(), "👨‍👩‍👧‍👦".to_string()];
            let policy = GraphemePasswordPolicy { length, alphabet: alphabet.clone(), locator: None, entropy_floor_bits: Some(0) };
            let artifact = generate_grapheme_password(&policy, &mut CountingEntropy::new(length as u8)).unwrap();
            let output = password_string(&artifact);
            let clusters: Vec<_> = output.graphemes(true).collect();
            prop_assert_eq!(clusters.len(), length);
            prop_assert!(clusters.iter().all(|cluster| alphabet.iter().any(|candidate| candidate == *cluster)));
        }
    }

    #[test]
    fn password_invariants_hold_across_policies() {
        // Oracle: the policy itself — length, alphabet membership,
        // every required class present, no excluded character.
        let policies = vec![
            PasswordPolicy {
                length: 24,
                required: vec![
                    AsciiClass::Uppercase,
                    AsciiClass::Lowercase,
                    AsciiClass::Digits,
                    AsciiClass::Symbols,
                ],
                excluded: vec!['l', '1', 'O', '0'],
                ..Default::default()
            },
            PasswordPolicy {
                length: 4,
                alphabet: Some(vec!['a', 'b', 'A', 'B']),
                required: vec![AsciiClass::Uppercase, AsciiClass::Lowercase],
                excluded: vec![],
                locator: None,
                entropy_floor_bits: 0,
            },
            PasswordPolicy {
                length: 64,
                alphabet: Some(vec!['x', '7']),
                required: vec![AsciiClass::Digits],
                excluded: vec![],
                locator: None,
                entropy_floor_bits: 0,
            },
        ];
        for policy in &policies {
            let resolved = policy.resolve().unwrap();
            for _ in 0..100 {
                let a = generate_password(policy, &mut OsEntropy).unwrap();
                let s = password_string(&a);
                assert_eq!(s.chars().count(), policy.length, "{s}");
                assert!(
                    s.chars().all(|c| resolved.alphabet.contains(&c)),
                    "{s} uses a character outside the alphabet"
                );
                for class in &policy.required {
                    assert!(
                        s.chars().any(|c| AsciiClass::of(c) == Some(*class)),
                        "{s} misses required class {class:?}"
                    );
                }
                assert!(
                    s.chars().all(|c| !policy.excluded.contains(&c)),
                    "{s} contains an excluded character"
                );
            }
        }
    }

    #[test]
    fn password_below_floor_refuses_before_drawing_entropy() {
        let policy = PasswordPolicy {
            length: 4,
            alphabet: Some(vec!['a', 'b']),
            entropy_floor_bits: DEFAULT_PASSWORD_ENTROPY_FLOOR_BITS,
            ..Default::default()
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(matches!(
            generate_password(&policy, &mut entropy),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        assert_eq!(entropy.draws, 0, "below-floor password drew entropy");
    }

    /// Brute-force oracle: enumerate every string over a tiny
    /// alphabet and count those satisfying the required classes.
    fn brute_force_count(alphabet: &[char], len: usize, required: &[AsciiClass]) -> u64 {
        let mut count = 0u64;
        let total = (alphabet.len() as u64).pow(len as u32);
        for mut n in 0..total {
            let mut s = Vec::with_capacity(len);
            for _ in 0..len {
                s.push(alphabet[(n % alphabet.len() as u64) as usize]);
                n /= alphabet.len() as u64;
            }
            if required
                .iter()
                .all(|class| s.iter().any(|c| AsciiClass::of(*c) == Some(*class)))
            {
                count += 1;
            }
        }
        count
    }

    #[test]
    fn completion_counts_match_brute_force() {
        // Oracle: exhaustive enumeration over reduced alphabets.
        let cases: Vec<(Vec<char>, usize, Vec<AsciiClass>)> = vec![
            (vec!['a', 'A', '1'], 3, vec![AsciiClass::Lowercase]),
            (
                vec!['a', 'A', '1'],
                3,
                vec![
                    AsciiClass::Lowercase,
                    AsciiClass::Uppercase,
                    AsciiClass::Digits,
                ],
            ),
            (vec!['a', 'b', 'A'], 4, vec![AsciiClass::Uppercase]),
            (vec!['a', '!'], 2, vec![AsciiClass::Symbols]),
            (vec!['a', 'A'], 1, vec![AsciiClass::Uppercase]),
            (vec!['a', 'A'], 0, vec![]),
            (vec!['a', 'A'], 0, vec![AsciiClass::Uppercase]),
        ];
        for (alphabet, len, required) in &cases {
            let sizes: Vec<usize> = required
                .iter()
                .map(|class| {
                    alphabet
                        .iter()
                        .filter(|c| AsciiClass::of(**c) == Some(*class))
                        .count()
                })
                .collect();
            let counted = count_completions(*len, &sizes, alphabet.len());
            let brute = brute_force_count(alphabet, *len, required);
            assert_eq!(
                counted,
                BigUint::pow_small(brute, 1),
                "alphabet {alphabet:?} len {len} required {required:?}"
            );
        }
    }

    #[test]
    fn every_valid_string_has_equal_path_weight() {
        // Oracle: uniformity by construction — for every valid
        // string, the product of its per-position weights over the
        // product of the running totals must equal 1 / (valid
        // count). Checked by cross-multiplication in exact integer
        // arithmetic over the full reduced sample space.
        let alphabet = vec!['a', 'A', '1'];
        let required = vec![AsciiClass::Lowercase, AsciiClass::Digits];
        let len = 3usize;
        let sizes: Vec<usize> = required
            .iter()
            .map(|class| {
                alphabet
                    .iter()
                    .filter(|c| AsciiClass::of(**c) == Some(*class))
                    .count()
            })
            .collect();
        let valid_total = count_completions(len, &sizes, alphabet.len());
        let mut valid_seen = 0u64;
        let total_strings = (alphabet.len() as u64).pow(len as u32);
        for mut n in 0..total_strings {
            let mut s = Vec::with_capacity(len);
            for _ in 0..len {
                s.push(alphabet[(n % alphabet.len() as u64) as usize]);
                n /= alphabet.len() as u64;
            }
            if !required
                .iter()
                .all(|class| s.iter().any(|c| AsciiClass::of(*c) == Some(*class)))
            {
                continue;
            }
            valid_seen += 1;
            // Path weight of this exact string under the sampler.
            let mut missing: Vec<usize> = (0..required.len()).collect();
            let mut num = BigUint::one();
            let mut den = BigUint::one();
            for (pos, c) in s.iter().enumerate() {
                let remaining = len - pos;
                let msizes: Vec<usize> = missing.iter().map(|&i| sizes[i]).collect();
                let total = count_completions(remaining, &msizes, alphabet.len());
                let class = AsciiClass::of(*c).unwrap();
                let next: Vec<usize> = missing
                    .iter()
                    .copied()
                    .filter(|&i| required[i] != class)
                    .collect();
                let nsizes: Vec<usize> = next.iter().map(|&i| sizes[i]).collect();
                let weight = count_completions(remaining - 1, &nsizes, alphabet.len());
                num = num.mul_big(&weight);
                den = den.mul_big(&total);
                missing = next;
            }
            // num/den == 1/valid_total  <=>  num * valid_total == den
            assert_eq!(
                num.mul_big(&valid_total),
                den,
                "string {s:?} is not equiprobable"
            );
        }
        assert_eq!(valid_seen, 12, "the reduced space has 12 valid strings");
    }

    #[test]
    fn refused_password_policies_draw_no_entropy() {
        // Oracle: the counting fixture — every refused policy must
        // leave the draw count at zero.
        let cases = vec![
            PasswordPolicy {
                length: 0,
                ..Default::default()
            },
            PasswordPolicy {
                length: MAX_PASSWORD_LEN + 1,
                ..Default::default()
            },
            PasswordPolicy {
                alphabet: Some(vec!['a', 'é']),
                ..Default::default()
            },
            PasswordPolicy {
                alphabet: Some(vec!['a']),
                excluded: vec!['a'],
                ..Default::default()
            },
            PasswordPolicy {
                alphabet: Some(vec!['a', 'b']),
                required: vec![AsciiClass::Digits],
                ..Default::default()
            },
            PasswordPolicy {
                length: 1,
                required: vec![AsciiClass::Uppercase, AsciiClass::Digits],
                ..Default::default()
            },
        ];
        for policy in &cases {
            let mut e = CountingEntropy::new(0);
            let r = generate_password(policy, &mut e);
            assert!(r.is_err(), "policy should be refused: {policy:?}");
            assert_eq!(e.draws, 0, "refused policy drew entropy: {policy:?}");
        }
    }

    #[test]
    fn password_entropy_failure_returns_no_artifact() {
        let mut e = FailingEntropy { draws: 0 };
        let r = generate_password(&PasswordPolicy::default(), &mut e);
        assert!(matches!(r, Err(GenerateError::EntropyUnavailable)));
        assert!(e.draws >= 1);
    }

    #[test]
    fn password_debug_and_receipt_never_show_material() {
        let a = generate_password(&PasswordPolicy::default(), &mut OsEntropy).unwrap();
        let s = password_string(&a);
        let debug = format!("{a:?}");
        assert!(debug.contains("redacted"), "{debug}");
        assert!(!debug.contains(&s), "password leaked into Debug");
        let receipt = a.receipt().to_string();
        assert!(!receipt.contains(&s), "password leaked into receipt");
        assert!(
            receipt.contains("\"algorithm\":\"ascii-password\""),
            "{receipt}"
        );
        assert!(receipt.contains("\"length\":32"), "{receipt}");
    }

    #[test]
    fn generate_refuses_ascii_password_algorithm() {
        // The policy does not travel in a GenerateRequest, so the
        // generic entry point refuses the algorithm before entropy.
        let mut e = CountingEntropy::new(0);
        let req = GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::AsciiPassword { len: 32 },
            format: Format::Raw,
            classification: Classification::Secret,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        };
        assert!(matches!(
            generate(&req, &mut e, None),
            Err(GenerateError::UnsupportedCapability(_))
        ));
        assert_eq!(e.draws, 0);
    }

    #[test]
    fn generate_refuses_grapheme_password_without_its_alphabet() {
        // The grapheme alphabet does not travel in GenerateRequest, so
        // the generic entry point refuses it before entropy.
        let mut e = CountingEntropy::new(0);
        let req = GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::GraphemePassword { len: 8 },
            format: Format::Raw,
            classification: Classification::Secret,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        };
        assert!(matches!(
            generate(&req, &mut e, None),
            Err(GenerateError::UnsupportedCapability(_))
        ));
        assert_eq!(e.draws, 0);
    }

    #[test]
    fn generate_refuses_passphrase_algorithm_before_entropy() {
        // A passphrase policy does not travel in a GenerateRequest; words
        // are not byte length, so the generic entry point refuses it first.
        let mut e = CountingEntropy::new(0);
        let req = GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::Passphrase {
                words: DEFAULT_PASSPHRASE_WORDS,
            },
            format: Format::Raw,
            classification: Classification::Secret,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        };
        assert!(matches!(
            generate(&req, &mut e, None),
            Err(GenerateError::UnsupportedCapability(_))
        ));
        assert_eq!(e.draws, 0);
    }

    #[test]
    fn entropy_bits_derive_from_the_valid_sample_space() {
        // Oracle: brute force over a reduced alphabet — 12 valid
        // strings (27 - 8 with no lowercase - 8 with no digit + 1
        // with neither), so the entropy is exactly log2(12), not
        // 3 * log2(3) (the unconstrained figure).
        let policy = PasswordPolicy {
            length: 3,
            alphabet: Some(vec!['a', 'A', '1']),
            required: vec![AsciiClass::Lowercase, AsciiClass::Digits],
            excluded: vec![],
            locator: None,
            entropy_floor_bits: 0,
        };
        assert_eq!(policy.sample_space_count().unwrap(), "12");
        let bits = policy.entropy_bits().unwrap();
        assert!((bits - 12f64.log2()).abs() < 1e-9, "{bits}");
    }

    // ---- GEN-03 (#18849): UUIDv4 identifiers ----

    fn uuid4_text(a: &GeneratedArtifact) -> String {
        String::from_utf8(a.public().unwrap().to_vec()).unwrap()
    }

    /// Parse the canonical text back to its 16 bytes, asserting the
    /// canonical shape on the way: 36 chars, hyphens at 8/13/18/23,
    /// lowercase hex elsewhere.
    fn parse_uuid4(text: &str) -> [u8; UUID4_BYTE_LEN] {
        let chars: Vec<char> = text.chars().collect();
        assert_eq!(chars.len(), UUID4_TEXT_LEN, "{text}");
        let mut bytes = [0u8; UUID4_BYTE_LEN];
        let mut nibble = 0usize;
        for (i, c) in chars.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                assert_eq!(*c, '-', "{text}");
                continue;
            }
            assert!(
                c.is_ascii_hexdigit() && !c.is_ascii_uppercase(),
                "non-lowercase-hex {c:?} in {text}"
            );
            let v = c.to_digit(16).unwrap() as u8;
            if nibble % 2 == 0 {
                bytes[nibble / 2] = v << 4;
            } else {
                bytes[nibble / 2] |= v;
            }
            nibble += 1;
        }
        assert_eq!(nibble, 32, "{text}");
        bytes
    }

    fn assert_uuid4_shape(text: &str) {
        let bytes = parse_uuid4(text);
        assert_eq!(bytes[6] >> 4, 4, "version nibble: {text}");
        assert_eq!(bytes[8] >> 6, 0b10, "variant bits: {text}");
        assert_eq!(text.as_bytes()[14], b'4', "{text}");
        assert!(
            matches!(text.as_bytes()[19], b'8' | b'9' | b'a' | b'b'),
            "{text}"
        );
    }

    #[test]
    fn uuid4_deterministic_fake_proves_byte_placement() {
        // Oracle: RFC 9562 §5.4 applied by hand to the fixture bytes
        // 0x00..=0x0f — byte 6 becomes 0x46, byte 8 becomes 0x88.
        let mut e = CountingEntropy::new(0x00);
        let a = generate_uuid4(&mut e).unwrap();
        assert_eq!(uuid4_text(&a), "00010203-0405-4607-8809-0a0b0c0d0e0f");
        assert_eq!(e.draws, 2, "one draw for the UUID, one for the ID");
        assert_eq!(
            a.id().as_bytes(),
            &[
                0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
                0x1e, 0x1f
            ],
            "the artifact ID is the second draw"
        );
        assert_eq!(a.classification(), Classification::Public);
        assert!(a.secret().is_none(), "a UUID is not secret material");
        assert_eq!(a.algorithm(), Algorithm::Uuid4);
        assert_eq!(a.effective_entropy_bits(), 122.0);
        assert_eq!(a.receipt()["effective_entropy_bits"].as_f64(), Some(122.0));
        let receipt = a.receipt().to_string();
        assert!(receipt.contains("\"algorithm\":\"uuid4\""), "{receipt}");
        assert!(
            receipt.contains("\"classification\":\"public\""),
            "{receipt}"
        );
        assert!(receipt.contains("\"length\":36"), "{receipt}");
    }

    #[test]
    fn uuid4_shape_holds_across_sources() {
        // Property check over deterministic seeds and the OS source:
        // every output parses, is canonical, and carries the version
        // and variant bits.
        for start in [0x00u8, 0x37, 0x80, 0xf0, 0xff] {
            let mut e = CountingEntropy::new(start);
            for _ in 0..64 {
                let a = generate_uuid4(&mut e).unwrap();
                assert_uuid4_shape(&uuid4_text(&a));
            }
        }
        for _ in 0..64 {
            let a = generate_uuid4(&mut OsEntropy).unwrap();
            assert_uuid4_shape(&uuid4_text(&a));
        }
    }

    #[test]
    fn uuid4_entropy_failure_returns_no_artifact() {
        let mut failing = FailingEntropy { draws: 0 };
        assert!(matches!(
            generate_uuid4(&mut failing),
            Err(GenerateError::EntropyUnavailable)
        ));
        assert_eq!(failing.draws, 1);

        // Failure on the artifact-ID draw is equally fatal: the UUID
        // was formed but no artifact escapes.
        let mut second = FailSecondDraw { draws: 0 };
        assert!(matches!(
            generate_uuid4(&mut second),
            Err(GenerateError::EntropyUnavailable)
        ));
        assert_eq!(second.draws, 2);
    }

    #[test]
    fn uuid4_generate_refuses_before_drawing() {
        let mut e = CountingEntropy::new(0);
        let req = GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::Uuid4,
            format: Format::Raw,
            classification: Classification::Public,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        };
        assert!(matches!(
            generate(&req, &mut e, None),
            Err(GenerateError::UnsupportedCapability(_))
        ));
        assert_eq!(e.draws, 0, "a refused request draws no entropy");
    }

    fn token_text(a: &GeneratedArtifact) -> String {
        String::from_utf8(a.secret().expect("token is secret").expose().to_vec()).unwrap()
    }

    /// An independent `base64url-nopad` decoder for the round-trip
    /// oracle: written from RFC 4648 §5 directly, sharing no code
    /// with the encoder under test.
    fn decode_base64url_nopad(text: &str) -> Vec<u8> {
        let value = |c: u8| -> u32 {
            match c {
                b'A'..=b'Z' => u32::from(c - b'A'),
                b'a'..=b'z' => u32::from(c - b'a') + 26,
                b'0'..=b'9' => u32::from(c - b'0') + 52,
                b'-' => 62,
                b'_' => 63,
                _ => panic!("byte outside the base64url alphabet: {c}"),
            }
        };
        let mut out = Vec::new();
        for chunk in text.as_bytes().chunks(4) {
            let mut n = 0u32;
            for (i, c) in chunk.iter().enumerate() {
                n |= value(*c) << (18 - 6 * i);
            }
            out.push((n >> 16) as u8);
            if chunk.len() > 2 {
                out.push((n >> 8) as u8);
            }
            if chunk.len() > 3 {
                out.push(n as u8);
            }
        }
        out
    }

    /// Independent RFC 4648 §4 decoder used only as the acceptance
    /// oracle. It enforces the standard alphabet, final `=` padding,
    /// whole four-byte quanta, and zero unused bits in padded quanta.
    fn decode_base64_standard_padded(text: &[u8]) -> Result<Vec<u8>, &'static str> {
        fn value(c: u8) -> Result<u32, &'static str> {
            match c {
                b'A'..=b'Z' => Ok(u32::from(c - b'A')),
                b'a'..=b'z' => Ok(u32::from(c - b'a') + 26),
                b'0'..=b'9' => Ok(u32::from(c - b'0') + 52),
                b'+' => Ok(62),
                b'/' => Ok(63),
                _ => Err("byte outside the standard Base64 alphabet"),
            }
        }

        if text.len() % 4 != 0 {
            return Err("encoded length is not a multiple of four");
        }
        let mut out = Vec::with_capacity(text.len() / 4 * 3);
        for (chunk_index, chunk) in text.chunks_exact(4).enumerate() {
            let final_chunk = chunk_index + 1 == text.len() / 4;
            let padding = match chunk {
                [_, _, b'=', b'='] if final_chunk => 2,
                [_, _, _, b'='] if final_chunk => 1,
                [_, _, b'=', _] | [_, _, _, b'='] if !final_chunk => {
                    return Err("padding appears before the final quantum");
                }
                [_, _, b'=', _] => return Err("padding must occupy the final two positions"),
                _ => 0,
            };
            let data_len = 4 - padding;
            let a = value(chunk[0])?;
            let b = value(chunk[1])?;
            let c = if data_len > 2 { value(chunk[2])? } else { 0 };
            let d = if data_len > 3 { value(chunk[3])? } else { 0 };
            if padding == 2 && b & 0x0f != 0 {
                return Err("nonzero unused bits before double padding");
            }
            if padding == 1 && c & 0x03 != 0 {
                return Err("nonzero unused bits before padding");
            }
            let bits = (a << 18) | (b << 12) | (c << 6) | d;
            out.push((bits >> 16) as u8);
            if padding < 2 {
                out.push((bits >> 8) as u8);
            }
            if padding == 0 {
                out.push(bits as u8);
            }
        }
        Ok(out)
    }

    #[test]
    fn token_urlsafe_fixed_fixture_matches_the_rfc4648_oracle() {
        // Oracle: RFC 4648 §5 applied by hand to the fixture bytes
        // 0x00..=0x1f — the canonical unpadded base64url of that
        // sequence, computed independently of this module.
        let mut e = CountingEntropy::new(0x00);
        let a = generate_token_urlsafe(&mut e).unwrap();
        assert_eq!(
            token_text(&a),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        assert_eq!(e.draws, 2, "one draw for the token, one for the ID");
        assert_eq!(
            a.effective_entropy_bits(),
            TOKEN_URLSAFE_ENTROPY_BITS as f64
        );
        assert_eq!(
            a.receipt()["effective_entropy_bits"].as_f64(),
            Some(TOKEN_URLSAFE_ENTROPY_BITS as f64)
        );
        assert_eq!(
            a.id().as_bytes(),
            &[
                0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d,
                0x2e, 0x2f
            ],
            "the artifact ID is the second draw"
        );
        // The fixture bytes that force the URL-safe-only characters:
        // 0xfb 0xff 0xfe encodes to -__- under §5 (never +//).
        assert_eq!(encode_base64url_nopad(&[0xfb, 0xff, 0xfe]), "-__-");
    }

    #[test]
    fn token_urlsafe_round_trip_recovers_the_exact_source_bytes() {
        // Oracle: the independent decoder above, applied to the
        // generated text, returns the exact bytes the deterministic
        // source drew.
        for start in [0x00u8, 0x37, 0x80, 0xf0] {
            let mut e = CountingEntropy::new(start);
            let a = generate_token_urlsafe(&mut e).unwrap();
            let expected: Vec<u8> = (0..TOKEN_URLSAFE_BYTE_LEN)
                .map(|i| start.wrapping_add(i as u8))
                .collect();
            assert_eq!(decode_base64url_nopad(&token_text(&a)), expected);
        }
        let a = generate_token_urlsafe(&mut OsEntropy).unwrap();
        assert_eq!(
            decode_base64url_nopad(&token_text(&a)).len(),
            TOKEN_URLSAFE_BYTE_LEN
        );
    }

    #[test]
    fn token_urlsafe_shape_and_secret_classification_hold() {
        // Property check over deterministic seeds and the OS source:
        // every output is 43 characters of the URL-safe alphabet,
        // classified secret, with no public material, and neither
        // the Debug form nor the receipt reveals the token.
        for start in [0x00u8, 0x37, 0x80, 0xf0, 0xff] {
            let mut e = CountingEntropy::new(start);
            for _ in 0..64 {
                let a = generate_token_urlsafe(&mut e).unwrap();
                let text = token_text(&a);
                assert_eq!(text.len(), TOKEN_URLSAFE_TEXT_LEN, "{text}");
                assert!(
                    text.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
                    "{text}"
                );
                assert_eq!(a.classification(), Classification::Secret);
                assert!(a.public().is_none(), "a token has no public material");
                assert_eq!(a.algorithm(), Algorithm::TokenUrlsafe);
                assert_eq!(a.format(), Format::Base64UrlNoPad);
                let debug = format!("{a:?}");
                assert!(!debug.contains(&text), "Debug must not reveal the token");
                let receipt = a.receipt().to_string();
                assert!(
                    !receipt.contains(&text),
                    "receipt must not reveal the token"
                );
                assert!(
                    receipt.contains("\"algorithm\":\"token-urlsafe\""),
                    "{receipt}"
                );
                assert!(
                    receipt.contains("\"format\":\"base64url-nopad\""),
                    "{receipt}"
                );
                assert!(
                    receipt.contains("\"classification\":\"secret\""),
                    "{receipt}"
                );
                assert!(receipt.contains("\"length\":43"), "{receipt}");
            }
        }
        // The entropy count is the source bytes' 256 bits, reported
        // as a constant of the construction — never 43 characters
        // times anything.
        assert_eq!(TOKEN_URLSAFE_ENTROPY_BITS, 256);
        assert_eq!(TOKEN_URLSAFE_BYTE_LEN * 8, 256);
    }

    #[test]
    fn token_urlsafe_entropy_failure_returns_no_artifact() {
        let mut failing = FailingEntropy { draws: 0 };
        assert!(matches!(
            generate_token_urlsafe(&mut failing),
            Err(GenerateError::EntropyUnavailable)
        ));
        assert_eq!(failing.draws, 1);

        // Failure on the artifact-ID draw is equally fatal: the
        // token was formed but no artifact — and no partial token —
        // escapes.
        let mut second = FailSecondDraw { draws: 0 };
        assert!(matches!(
            generate_token_urlsafe(&mut second),
            Err(GenerateError::EntropyUnavailable)
        ));
        assert_eq!(second.draws, 2);
    }

    #[test]
    fn token_urlsafe_generate_refuses_before_drawing() {
        let mut e = CountingEntropy::new(0);
        let req = GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::TokenUrlsafe,
            format: Format::Base64UrlNoPad,
            classification: Classification::Secret,
            locator: None,
            entropy_floor_bits: DEFAULT_ENTROPY_FLOOR_BITS,
        };
        assert!(matches!(
            generate(&req, &mut e, None),
            Err(GenerateError::UnsupportedCapability(_))
        ));
        assert_eq!(e.draws, 0, "a refused request draws no entropy");
    }

    #[test]
    fn id_encoding_registry_has_stable_base16_vector() {
        assert_eq!(ID_ENCODING_REGISTRY_VERSION, 1);
        assert_eq!(
            id_encodings(),
            &[
                IdEncoding::Base16Lower,
                IdEncoding::Base36Lower,
                IdEncoding::Base58Btc,
                IdEncoding::Base64UrlNoPad,
                IdEncoding::Base32Lower,
                IdEncoding::Base64NoPad,
                IdEncoding::Base32HexLower,
            ]
        );
        let encoding = id_encodings()[0];
        assert_eq!(encoding.as_str(), "base16-lower");
        assert_eq!(encoding.encode(&[0x00, 0x0f, 0x10, 0xff]), "000f10ff");
        assert_eq!(
            encoding.decode("000f10ff").unwrap(),
            [0x00, 0x0f, 0x10, 0xff]
        );
    }

    #[test]
    fn id_encoding_rejects_noncanonical_base16() {
        assert_eq!(
            IdEncoding::Base16Lower.decode("AB"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base16Lower.decode("abc"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base16Lower.decode("0g"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    #[test]
    fn id_encoding_base58_has_stable_vector_and_preserves_zeroes() {
        let encoding = id_encodings()
            .iter()
            .copied()
            .find(|encoding| encoding.as_str() == "base58-btc")
            .expect("Base58 must be in the ID encoding registry");
        assert_eq!(encoding.encode(&[0x00, 0x00, 0x01, 0x02]), "115T");
        assert_eq!(encoding.decode("115T").unwrap(), [0x00, 0x00, 0x01, 0x02]);
        assert_eq!(encoding.decode("0"), Err(IdEncodingError::InvalidDigit));
    }

    proptest! {
        #[test]
        fn id_encoding_base16_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..128)) {
            let encoded = IdEncoding::Base16Lower.encode(&bytes);
            let decoded = IdEncoding::Base16Lower.decode(&encoded);
            prop_assert_eq!(decoded, Ok(bytes));
        }

        // Oracle: decoding the canonical encoding must preserve every source byte.
        #[test]
        fn id_encoding_base36_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..128)) {
            let encoded = IdEncoding::Base36Lower.encode(&bytes);
            let decoded = IdEncoding::Base36Lower.decode(&encoded);
            prop_assert_eq!(decoded, Ok(bytes));
        }

        #[test]
        fn id_encoding_base58_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..128)) {
            let encoding = id_encodings()
                .iter()
                .copied()
                .find(|encoding| encoding.as_str() == "base58-btc")
                .expect("Base58 must be in the ID encoding registry");
            let encoded = encoding.encode(&bytes);
            let decoded = encoding.decode(&encoded);
            prop_assert_eq!(decoded, Ok(bytes));
        }

        // Oracle: decoding the canonical encoding must preserve every source
        // byte, including leading zero bytes.
        #[test]
        fn id_encoding_base64url_round_trips(bytes in proptest::collection::vec(any::<u8>(), 0..128)) {
            let encoding = IdEncoding::Base64UrlNoPad;
            let encoded = encoding.encode(&bytes);
            let decoded = encoding.decode(&encoded);
            prop_assert_eq!(decoded, Ok(bytes));
        }
    }

    /// Oracle: the RFC 4648 §5 vectors in unpadded form, plus leading-zero
    /// prefixes, must match the base64url alphabet.
    #[test]
    fn id_encoding_base64url_preserves_leading_zero_bytes() {
        assert_eq!(IdEncoding::Base64UrlNoPad.as_str(), "base64url-nopad");
        // RFC 4648 §10 vectors, unpadded.
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(
                IdEncoding::Base64UrlNoPad.encode(plain.as_bytes()),
                encoded,
                "encoding {plain:?}"
            );
            assert_eq!(
                IdEncoding::Base64UrlNoPad.decode(encoded),
                Ok(plain.as_bytes().to_vec()),
                "decoding {encoded:?}"
            );
        }
        assert_eq!(IdEncoding::Base64UrlNoPad.encode(&[0x00]), "AA");
        assert_eq!(IdEncoding::Base64UrlNoPad.decode("AA"), Ok(vec![0x00]));
        assert_eq!(
            IdEncoding::Base64UrlNoPad.encode(&[0x00, 0x00, 0x01]),
            "AAAB"
        );
        assert_eq!(
            IdEncoding::Base64UrlNoPad.decode("AAAB"),
            Ok(vec![0x00, 0x00, 0x01])
        );
    }

    /// Oracle: only the unique unpadded canonical form decodes; padding,
    /// an out-of-alphabet byte, an impossible length, and non-zero trailing
    /// bits are each rejected.
    #[test]
    fn id_encoding_base64url_rejects_noncanonical_and_invalid() {
        assert_eq!(
            IdEncoding::Base64UrlNoPad.decode("Zg=="),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64UrlNoPad.decode("Zh"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64UrlNoPad.decode("A"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64UrlNoPad.decode("Zg!"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    /// Oracle: RFC 4648 §6 vectors in lowercase unpadded form, plus
    /// leading-zero prefixes, must match the base32 alphabet.
    #[test]
    fn id_encoding_base32_preserves_leading_zero_bytes() {
        assert_eq!(IdEncoding::Base32Lower.as_str(), "base32-lower");
        for (plain, encoded) in [
            ("", ""),
            ("f", "my"),
            ("fo", "mzxq"),
            ("foo", "mzxw6"),
            ("foob", "mzxw6yq"),
            ("fooba", "mzxw6ytb"),
            ("foobar", "mzxw6ytboi"),
        ] {
            assert_eq!(
                IdEncoding::Base32Lower.encode(plain.as_bytes()),
                encoded,
                "encoding {plain:?}"
            );
            assert_eq!(
                IdEncoding::Base32Lower.decode(encoded),
                Ok(plain.as_bytes().to_vec()),
                "decoding {encoded:?}"
            );
        }
        assert_eq!(IdEncoding::Base32Lower.encode(&[0x00]), "aa");
        assert_eq!(IdEncoding::Base32Lower.decode("aa"), Ok(vec![0x00]));
        assert_eq!(IdEncoding::Base32Lower.encode(&[0x00, 0x00, 0x01]), "aaaac");
        assert_eq!(
            IdEncoding::Base32Lower.decode("aaaac"),
            Ok(vec![0x00, 0x00, 0x01])
        );
    }

    /// Oracle: base32 accepts only its lowercase alphabet; padding,
    /// uppercase, an out-of-alphabet byte, impossible lengths, and
    /// non-zero trailing bits are each rejected.
    #[test]
    fn id_encoding_base32_rejects_noncanonical_and_invalid() {
        assert_eq!(
            IdEncoding::Base32Lower.decode("MY======"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("MY"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("m"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("mz"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("mza"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("MZ"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32Lower.decode("mzxw6yt!"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    /// Oracle: RFC 4648 §10 base32hex vectors in lowercase unpadded
    /// form, plus leading-zero prefixes, must match the extended hex
    /// alphabet.
    #[test]
    fn id_encoding_base32hex_preserves_leading_zero_bytes() {
        assert_eq!(IdEncoding::Base32HexLower.as_str(), "base32hex-lower");
        for (plain, encoded) in [
            ("", ""),
            ("f", "co"),
            ("fo", "cpng"),
            ("foo", "cpnmu"),
            ("foob", "cpnmuog"),
            ("fooba", "cpnmuoj1"),
            ("foobar", "cpnmuoj1e8"),
        ] {
            assert_eq!(
                IdEncoding::Base32HexLower.encode(plain.as_bytes()),
                encoded,
                "encoding {plain:?}"
            );
            assert_eq!(
                IdEncoding::Base32HexLower.decode(encoded),
                Ok(plain.as_bytes().to_vec()),
                "decoding {encoded:?}"
            );
        }
        assert_eq!(IdEncoding::Base32HexLower.encode(&[0x00]), "00");
        assert_eq!(IdEncoding::Base32HexLower.decode("00"), Ok(vec![0x00]));
        assert_eq!(
            IdEncoding::Base32HexLower.encode(&[0x00, 0x00, 0x01]),
            "00002"
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("00002"),
            Ok(vec![0x00, 0x00, 0x01])
        );
    }

    /// Oracle: base32hex accepts only its lowercase extended-hex
    /// alphabet; padding, uppercase, an out-of-alphabet byte,
    /// impossible lengths, and non-zero trailing bits are each
    /// rejected.
    #[test]
    fn id_encoding_base32hex_rejects_noncanonical_and_invalid() {
        assert_eq!(
            IdEncoding::Base32HexLower.decode("CO======"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("CO"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("c"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("cp"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("cpn"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("CPNMU"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("cpnmuoj!"),
            Err(IdEncodingError::InvalidDigit)
        );
        assert_eq!(
            IdEncoding::Base32HexLower.decode("cpnmuojw"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    /// Oracle: RFC 4648 §4 vectors in unpadded form, plus leading-zero
    /// prefixes, must match the standard base64 alphabet.
    #[test]
    fn id_encoding_base64_preserves_leading_zero_bytes() {
        assert_eq!(IdEncoding::Base64NoPad.as_str(), "base64-nopad");
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(
                IdEncoding::Base64NoPad.encode(plain.as_bytes()),
                encoded,
                "encoding {plain:?}"
            );
            assert_eq!(
                IdEncoding::Base64NoPad.decode(encoded),
                Ok(plain.as_bytes().to_vec()),
                "decoding {encoded:?}"
            );
        }
        assert_eq!(IdEncoding::Base64NoPad.encode(&[0x00]), "AA");
        assert_eq!(IdEncoding::Base64NoPad.decode("AA"), Ok(vec![0x00]));
        assert_eq!(IdEncoding::Base64NoPad.encode(&[0x00, 0x00, 0x01]), "AAAB");
        assert_eq!(
            IdEncoding::Base64NoPad.decode("AAAB"),
            Ok(vec![0x00, 0x00, 0x01])
        );
        // The URL-safe `_` and `-` characters are outside this alphabet,
        // while `/` and `+` are in it.
        assert_eq!(IdEncoding::Base64NoPad.encode(&[0xfb, 0xff, 0xfe]), "+//+");
        assert_eq!(
            IdEncoding::Base64NoPad.decode("+//+"),
            Ok(vec![0xfb, 0xff, 0xfe])
        );
        assert_eq!(
            IdEncoding::Base64NoPad.decode("-_"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    /// Oracle: only the unique unpadded canonical form decodes; padding,
    /// an out-of-alphabet byte, an impossible length, and non-zero
    /// trailing bits are each rejected.
    #[test]
    fn id_encoding_base64_rejects_noncanonical_and_invalid() {
        assert_eq!(
            IdEncoding::Base64NoPad.decode("Zg=="),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64NoPad.decode("Zh"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64NoPad.decode("A"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base64NoPad.decode("Zg!"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    /// Oracle: every registered encoding encodes and decodes the same
    /// byte sample exactly once, and rejects a byte outside its alphabet.
    #[test]
    fn every_registered_id_encoding_round_trips_and_rejects_invalid() {
        let sample = [0x00, 0x00, 0x01, 0x02, 0xfe, 0xff];
        for &encoding in id_encodings() {
            let text = encoding.encode(&sample);
            assert_eq!(
                encoding.decode(&text),
                Ok(sample.to_vec()),
                "{} round trip",
                encoding.as_str()
            );
            assert_eq!(
                encoding.decode("!!"),
                Err(IdEncodingError::InvalidDigit),
                "{} must reject a byte outside its alphabet",
                encoding.as_str()
            );
        }
    }

    /// Oracle: fixed Base36 values and leading-zero prefixes must match the base-36 alphabet.
    #[test]
    fn id_encoding_base36_preserves_leading_zero_bytes() {
        assert_eq!(IdEncoding::Base36Lower.as_str(), "base36-lower");
        assert_eq!(IdEncoding::Base36Lower.encode(&[0x00, 0x00, 0x01]), "001");
        assert_eq!(
            IdEncoding::Base36Lower.decode("001"),
            Ok(vec![0x00, 0x00, 0x01])
        );
        assert_eq!(IdEncoding::Base36Lower.encode(&[0x00, 0x23]), "0z");
        assert_eq!(IdEncoding::Base36Lower.decode("0z"), Ok(vec![0x00, 0x23]));
        assert_eq!(IdEncoding::Base36Lower.encode(&[0xff]), "73");
        assert_eq!(IdEncoding::Base36Lower.decode("73"), Ok(vec![0xff]));
    }

    /// Oracle: Base36 accepts only lowercase alphabet digits and rejects other bytes.
    #[test]
    fn id_encoding_base36_rejects_noncanonical_digits() {
        assert_eq!(
            IdEncoding::Base36Lower.decode("0A"),
            Err(IdEncodingError::NonCanonical)
        );
        assert_eq!(
            IdEncoding::Base36Lower.decode("0_"),
            Err(IdEncodingError::InvalidDigit)
        );
    }

    #[test]
    fn pinned_eff_wordlist_matches_its_pin() {
        // Oracle: the EFF large wordlist's published shape — 7,776
        // words in dice order, opening on "abacus", closing on
        // "zoom" — plus the module's SHA-256 pin, both re-verified
        // by eff_large_wordlist() itself.
        let words = eff_large_wordlist().expect("the vendored wordlist matches its pin");
        assert_eq!(words.len(), EFF_LARGE_WORDLIST_WORD_COUNT);
        assert_eq!(words.first(), Some(&"abacus"));
        assert_eq!(words.last(), Some(&"zoom"));
        assert_eq!(EFF_LARGE_WORDLIST_SHA256.len(), 64);
    }

    #[test]
    fn passphrase_draws_each_word_uniformly_from_the_pinned_list() {
        // Oracle: an all-zero entropy stream draws index 0 for every
        // word, so the default policy must render the first wordlist
        // word ("abacus") six times, joined by the default separator,
        // with entropy exactly 6 * log2(7776).
        let artifact = generate_passphrase(&PassphrasePolicy::default(), &mut ConstantEntropy(0))
            .expect("the default policy satisfies its default entropy floor");
        assert_eq!(
            password_string(&artifact),
            "abacus-abacus-abacus-abacus-abacus-abacus"
        );
        assert_eq!(artifact.algorithm(), Algorithm::Passphrase { words: 6 });
        assert_eq!(artifact.classification(), Classification::Secret);
        let expected_entropy = 6.0 * (EFF_LARGE_WORDLIST_WORD_COUNT as f64).log2();
        assert!((artifact.effective_entropy_bits() - expected_entropy).abs() < 1e-9);
        let receipt = artifact.receipt();
        assert_eq!(receipt["algorithm"], "passphrase");
        assert_eq!(receipt["passphrase_word_count"], 6);
        assert_eq!(receipt["passphrase_separator"], "-");
        assert_eq!(receipt["wordlist"], EFF_LARGE_WORDLIST_NAME);
        assert_eq!(receipt["wordlist_word_count"], 7776);
        assert_eq!(receipt["wordlist_sha256"], EFF_LARGE_WORDLIST_SHA256);
    }

    #[test]
    fn passphrase_refusals_draw_no_entropy() {
        // Oracle: CountingEntropy's draw count — every refusal below
        // (no words, too many words, a control-character separator,
        // and five words at ~64.6 bits against the 70-bit default
        // floor) happens before the first draw.
        let policies = [
            PassphrasePolicy {
                words: 0,
                ..PassphrasePolicy::default()
            },
            PassphrasePolicy {
                words: MAX_PASSPHRASE_WORDS + 1,
                ..PassphrasePolicy::default()
            },
            PassphrasePolicy {
                separator: "\n".to_string(),
                ..PassphrasePolicy::default()
            },
            PassphrasePolicy {
                words: 5,
                ..PassphrasePolicy::default()
            },
        ];
        for policy in policies {
            let mut entropy = CountingEntropy::new(0x2a);
            assert!(generate_passphrase(&policy, &mut entropy).is_err());
            assert_eq!(entropy.draws, 0);
        }
    }

    #[test]
    fn passphrase_entropy_failure_returns_no_artifact() {
        // Oracle: FailingEntropy always fails, so generation must
        // surface EntropyUnavailable rather than a partial artifact.
        let mut entropy = FailingEntropy { draws: 0 };
        let result = generate_passphrase(&PassphrasePolicy::default(), &mut entropy);
        assert_eq!(result.unwrap_err(), GenerateError::EntropyUnavailable);
    }
}

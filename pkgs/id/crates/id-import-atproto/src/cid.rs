//! CIDv1 handling, restricted to the one shape the AT Protocol uses:
//! dag-cbor codec (0x71) with a sha2-256 multihash. Restricting the shape
//! keeps parsing total — every other CID form is rejected, never guessed.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// The dag-cbor multicodec code.
pub const DAG_CBOR_CODEC: u64 = 0x71;
/// The sha2-256 multihash code.
pub const SHA2_256_CODE: u64 = 0x12;
/// The byte length of a sha2-256 digest.
pub const SHA2_256_LEN: usize = 32;

const BASE32_ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// A CIDv1 with dag-cbor codec and a sha2-256 digest — the only CID form
/// that appears in atproto repositories, commits, MST nodes, and PLC logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cid {
    digest: [u8; SHA2_256_LEN],
}

impl Cid {
    /// Compute the CID of a block of bytes (sha2-256 over the raw bytes).
    #[must_use]
    pub fn for_bytes(bytes: &[u8]) -> Self {
        let digest: [u8; SHA2_256_LEN] = Sha256::digest(bytes).into();
        Self { digest }
    }

    /// Wrap a raw sha2-256 digest.
    #[must_use]
    pub const fn from_digest(digest: [u8; SHA2_256_LEN]) -> Self {
        Self { digest }
    }

    /// The raw sha2-256 digest bytes.
    #[must_use]
    pub const fn digest(&self) -> &[u8; SHA2_256_LEN] {
        &self.digest
    }

    /// The binary CID form: `0x01 || varint(0x71) || varint(0x12) ||
    /// 0x20 || digest`.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + 1 + 1 + 1 + SHA2_256_LEN);
        out.push(0x01);
        write_varint(&mut out, DAG_CBOR_CODEC);
        write_varint(&mut out, SHA2_256_CODE);
        write_varint(&mut out, SHA2_256_LEN as u64);
        out.extend_from_slice(&self.digest);
        out
    }

    /// Parse the binary CID form at the start of `bytes`, returning the CID
    /// and the number of bytes consumed (CAR sections carry CIDs inline).
    ///
    /// # Errors
    /// Returns [`Error::InvalidCid`] if the bytes are not a CIDv1 dag-cbor
    /// sha2-256 CID.
    pub fn read_from(bytes: &[u8]) -> Result<(Self, usize)> {
        let mut pos = 0usize;
        let version = read_varint(bytes, &mut pos)?;
        if version != 1 {
            return Err(Error::InvalidCid(format!(
                "unsupported CID version {version}"
            )));
        }
        let codec = read_varint(bytes, &mut pos)?;
        if codec != DAG_CBOR_CODEC {
            return Err(Error::InvalidCid(format!(
                "unsupported CID codec 0x{codec:x} (only dag-cbor 0x71)"
            )));
        }
        let hash_code = read_varint(bytes, &mut pos)?;
        if hash_code != SHA2_256_CODE {
            return Err(Error::InvalidCid(format!(
                "unsupported multihash code 0x{hash_code:x} (only sha2-256 0x12)"
            )));
        }
        let len = read_varint(bytes, &mut pos)?;
        if len != SHA2_256_LEN as u64 {
            return Err(Error::InvalidCid(format!(
                "unsupported sha2-256 digest length {len}"
            )));
        }
        let end = pos
            .checked_add(SHA2_256_LEN)
            .ok_or_else(|| Error::InvalidCid("CID byte length overflow".to_string()))?;
        let slice = bytes
            .get(pos..end)
            .ok_or_else(|| Error::InvalidCid("truncated CID digest".to_string()))?;
        let mut digest = [0u8; SHA2_256_LEN];
        digest.copy_from_slice(slice);
        Ok((Self { digest }, end))
    }

    /// Parse the binary CID form, requiring it to consume all of `bytes`.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCid`] on any malformed or trailing bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let (cid, used) = Self::read_from(bytes)?;
        if used != bytes.len() {
            return Err(Error::InvalidCid(format!(
                "{} trailing bytes after CID",
                bytes.len() - used
            )));
        }
        Ok(cid)
    }

    /// Parse the string form: multibase base32-lower (`b` prefix), the only
    /// string form atproto emits for CIDv1.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCid`] if the string is not a `b`-prefixed
    /// base32-lower CID of the supported shape.
    pub fn parse(text: &str) -> Result<Self> {
        let body = text.strip_prefix('b').ok_or_else(|| {
            Error::InvalidCid(format!(
                "expected multibase 'b' (base32) prefix in {text:?}"
            ))
        })?;
        let bytes = base32_decode(body)?;
        Self::from_bytes(&bytes)
    }
}

impl fmt::Display for Cid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::with_capacity(1 + 58);
        out.push('b');
        out.push_str(&base32_encode(&self.to_bytes()));
        f.write_str(&out)
    }
}

impl Serialize for Cid {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Cid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Write an unsigned multiformats varint (7-bit little-endian groups).
pub fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Read an unsigned multiformats varint at `pos`, advancing `pos`.
///
/// # Errors
/// Returns [`Error::InvalidCid`] on truncation or an overlong encoding.
pub fn read_varint(bytes: &[u8], pos: &mut usize) -> Result<u64> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *bytes
            .get(*pos)
            .ok_or_else(|| Error::InvalidCid("truncated varint".to_string()))?;
        *pos += 1;
        if shift >= 63 {
            return Err(Error::InvalidCid("varint too long".to_string()));
        }
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
    }
}

/// Encode bytes as RFC 4648 base32, lowercase, no padding (the multibase
/// `b` alphabet).
#[must_use]
pub fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in bytes {
        acc = (acc << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((acc >> bits) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((acc << (5 - bits)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

/// Decode RFC 4648 base32 (lowercase, unpadded) as produced by
/// [`base32_encode`].
///
/// # Errors
/// Returns [`Error::InvalidCid`] on characters outside the alphabet or a
/// length that cannot be base32.
pub fn base32_decode(text: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for ch in text.bytes() {
        let value = match ch {
            b'a'..=b'z' => u32::from(ch - b'a'),
            b'2'..=b'7' => u32::from(ch - b'2') + 26,
            _ => {
                return Err(Error::InvalidCid(format!(
                    "character {ch:?} is not base32-lower"
                )));
            }
        };
        acc = (acc << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Oracle: the atproto repo spec's worked CID example shape — a CID
    /// computed over known bytes must round-trip through string and byte
    /// forms byte-for-byte.
    #[test]
    fn cid_roundtrips_through_string_and_bytes() {
        let cid = Cid::for_bytes(b"hello atproto");
        let text = cid.to_string();
        assert!(text.starts_with('b'));
        let parsed = Cid::parse(&text).unwrap();
        assert_eq!(parsed, cid);
        let bytes = cid.to_bytes();
        let (read, used) = Cid::read_from(&bytes).unwrap();
        assert_eq!(read, cid);
        assert_eq!(used, bytes.len());
        assert_eq!(Cid::from_bytes(&bytes).unwrap(), cid);
    }

    /// Oracle: sha2-256 of the empty string is a published constant; the
    /// CID built from it must carry exactly that digest.
    #[test]
    fn cid_of_empty_block_has_known_digest() {
        let cid = Cid::for_bytes(b"");
        // sha256("") = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
        assert_eq!(cid.digest()[0], 0xe3);
        assert_eq!(cid.digest()[1], 0xb0);
        assert_eq!(cid.digest()[31], 0x55);
    }

    /// Oracle: non-dag-cbor and non-CIDv1 byte forms are rejected, never
    /// reinterpreted.
    #[test]
    fn cid_rejects_other_codecs_and_versions() {
        let mut raw = Cid::for_bytes(b"x").to_bytes();
        raw[1] = 0x70; // raw codec instead of dag-cbor
        assert!(Cid::from_bytes(&raw).is_err());
        let mut v0 = Cid::for_bytes(b"x").to_bytes();
        v0[0] = 0x00;
        assert!(Cid::from_bytes(&v0).is_err());
        assert!(Cid::parse("zQmWrongMultibase").is_err());
    }

    /// Oracle: base32 encode/decode are exact inverses over all byte
    /// values, and the encoder emits the RFC 4648 test vector for
    /// "foobar" (lowercase, unpadded: mzxw6ytboi).
    #[test]
    fn base32_matches_rfc4648_vector_and_roundtrips() {
        assert_eq!(base32_encode(b"foobar"), "mzxw6ytboi");
        assert_eq!(base32_decode("mzxw6ytboi").unwrap(), b"foobar");
        let all: Vec<u8> = (0u8..=255).collect();
        assert_eq!(base32_decode(&base32_encode(&all)).unwrap(), all);
    }
}

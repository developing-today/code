//! CIDv1 handling, restricted to the shapes the AT Protocol uses:
//! dag-cbor codec (0x71) for repository blocks (commits, MST nodes,
//! records) and raw codec (0x55) for blob references — the AT Protocol
//! blob specification mandates CIDv1 / raw / sha2-256 for blobs. Both
//! carry a sha2-256 multihash. The codec is part of the CID's identity:
//! it is preserved through parsing, equality, ordering, and both
//! serializations, so a raw blob CID never silently becomes a dag-cbor
//! CID. Repository boundaries that must only see dag-cbor CIDs use
//! [`Cid::read_from_repo`] / check the codec explicitly. Every other CID
//! form is rejected, never guessed.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

/// The dag-cbor multicodec code.
pub const DAG_CBOR_CODEC: u64 = 0x71;
/// The raw multicodec code (the AT Protocol blob CID codec).
pub const RAW_CODEC: u64 = 0x55;
/// The sha2-256 multihash code.
pub const SHA2_256_CODE: u64 = 0x12;
/// The byte length of a sha2-256 digest.
pub const SHA2_256_LEN: usize = 32;

const BASE32_ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// A CIDv1 with a sha2-256 digest and one of the two supported codecs:
/// dag-cbor (repository blocks, commits, MST nodes, PLC logs) or raw
/// (blob references). Codec-distinct CIDs over the same digest are
/// different CIDs and never alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cid {
    codec: u64,
    digest: [u8; SHA2_256_LEN],
}

impl Cid {
    /// Compute the dag-cbor CID of a repository block (sha2-256 over the
    /// raw bytes) — the form commits, MST nodes, and records carry.
    #[must_use]
    pub fn for_bytes(bytes: &[u8]) -> Self {
        Self::for_bytes_as(DAG_CBOR_CODEC, bytes)
    }

    /// Compute the raw CID of blob bytes — the form the AT Protocol blob
    /// specification mandates for blob references.
    #[must_use]
    pub fn for_blob_bytes(bytes: &[u8]) -> Self {
        Self::for_bytes_as(RAW_CODEC, bytes)
    }

    /// Compute the CID of `bytes` under an explicit supported codec.
    /// Callers pass either [`DAG_CBOR_CODEC`] / [`RAW_CODEC`] directly or
    /// a parsed CID's own [`Cid::codec`] (see [`Cid::verify_bytes`]);
    /// parsing rejects any other codec, so a CID obtained by parsing can
    /// only ever carry a supported one.
    #[must_use]
    pub fn for_bytes_as(codec: u64, bytes: &[u8]) -> Self {
        let digest: [u8; SHA2_256_LEN] = Sha256::digest(bytes).into();
        Self { codec, digest }
    }

    /// Wrap a raw sha2-256 digest as a dag-cbor CID.
    #[must_use]
    pub const fn from_digest(digest: [u8; SHA2_256_LEN]) -> Self {
        Self {
            codec: DAG_CBOR_CODEC,
            digest,
        }
    }

    /// The multicodec code: [`DAG_CBOR_CODEC`] or [`RAW_CODEC`].
    #[must_use]
    pub const fn codec(&self) -> u64 {
        self.codec
    }

    /// True when this CID uses the dag-cbor codec (repository blocks).
    #[must_use]
    pub const fn is_dag_cbor(&self) -> bool {
        self.codec == DAG_CBOR_CODEC
    }

    /// True when this CID uses the raw codec (blob references).
    #[must_use]
    pub const fn is_raw(&self) -> bool {
        self.codec == RAW_CODEC
    }

    /// Human-readable multicodec label (`"dag-cbor"`, `"raw"`, or `"unknown"`).
    #[must_use]
    pub const fn codec_name(&self) -> &'static str {
        match self.codec {
            DAG_CBOR_CODEC => "dag-cbor",
            RAW_CODEC => "raw",
            _ => "unknown",
        }
    }

    /// True when these bytes hash to this CID under this CID's own
    /// codec — the blob verification rule: a raw blob CID is checked
    /// against the raw hash of the served bytes, never reinterpreted as
    /// dag-cbor.
    #[must_use]
    pub fn verify_bytes(&self, bytes: &[u8]) -> bool {
        Self::for_bytes_as(self.codec, bytes) == *self
    }

    /// The raw sha2-256 digest bytes.
    #[must_use]
    pub const fn digest(&self) -> &[u8; SHA2_256_LEN] {
        &self.digest
    }

    /// The binary CID form: `0x01 || varint(codec) || varint(0x12) ||
    /// 0x20 || digest`, with this CID's own codec.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + 1 + 1 + 1 + SHA2_256_LEN);
        out.push(0x01);
        write_varint(&mut out, self.codec);
        write_varint(&mut out, SHA2_256_CODE);
        write_varint(&mut out, SHA2_256_LEN as u64);
        out.extend_from_slice(&self.digest);
        out
    }

    /// Parse the binary CID form at the start of `bytes`, returning the CID
    /// and the number of bytes consumed (CAR sections carry CIDs inline).
    /// Accepts both supported codecs (dag-cbor 0x71, raw 0x55) and
    /// preserves the codec in the returned CID.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCid`] if the bytes are not a CIDv1
    /// dag-cbor or raw sha2-256 CID.
    pub fn read_from(bytes: &[u8]) -> Result<(Self, usize)> {
        let mut pos = 0usize;
        let version = read_varint(bytes, &mut pos)?;
        if version != 1 {
            return Err(Error::InvalidCid(format!(
                "unsupported CID version {version}"
            )));
        }
        let codec = read_varint(bytes, &mut pos)?;
        if codec != DAG_CBOR_CODEC && codec != RAW_CODEC {
            return Err(Error::InvalidCid(format!(
                "unsupported CID codec 0x{codec:x} (only dag-cbor 0x71 or raw 0x55)"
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
        Ok((Self { codec, digest }, end))
    }

    /// Parse like [`Cid::read_from`], but for a repository boundary:
    /// only a dag-cbor CID is accepted. Repository blocks (CAR sections,
    /// commits, MST nodes) are always dag-cbor; a raw blob CID appearing
    /// at one of these boundaries is an error, never a block address.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCid`] on any malformed CID, and on a
    /// well-formed CID whose codec is not dag-cbor.
    pub fn read_from_repo(bytes: &[u8]) -> Result<(Self, usize)> {
        let (cid, used) = Self::read_from(bytes)?;
        if cid.codec != DAG_CBOR_CODEC {
            return Err(Error::InvalidCid(format!(
                "repository CID must be dag-cbor 0x71, got codec 0x{:x}",
                cid.codec
            )));
        }
        Ok((cid, used))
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
        // Both supported AT Protocol codecs (0x71 dag-cbor, 0x55 raw) fit
        // in a single varint byte, producing a fixed 36-byte binary CID
        // that encodes into 59 ASCII bytes (`b` + 58 base32 chars) on the
        // stack with zero heap allocations.
        if let Ok(codec_byte) = u8::try_from(self.codec) {
            if codec_byte < 0x80 {
                let mut raw = [0u8; 4 + SHA2_256_LEN];
                raw[0] = 0x01;
                raw[1] = codec_byte;
                raw[2] = 0x12;
                raw[3] = 0x20;
                raw[4..].copy_from_slice(&self.digest);

                let mut buf = [0u8; 1 + 58];
                buf[0] = b'b';
                let mut pos = 1usize;
                let mut acc: u32 = 0;
                let mut bits: u32 = 0;
                for byte in raw {
                    acc = (acc << 8) | u32::from(byte);
                    bits += 8;
                    while bits >= 5 {
                        bits -= 5;
                        let idx = ((acc >> bits) & 0x1f) as usize;
                        buf[pos] = BASE32_ALPHABET[idx];
                        pos += 1;
                    }
                }
                if bits > 0 {
                    let idx = ((acc << (5 - bits)) & 0x1f) as usize;
                    buf[pos] = BASE32_ALPHABET[idx];
                    pos += 1;
                }
                if let Ok(text) = std::str::from_utf8(&buf[..pos]) {
                    return f.write_str(text);
                }
            }
        }
        f.write_str("b")?;
        f.write_str(&base32_encode(&self.to_bytes()))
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
    // Canonical unpadded base32: the residual bit count left after the
    // last whole byte must be one an encoder can produce (0..=4). A
    // residual of 5..=7 means the length itself cannot encode whole
    // bytes (e.g. a symbol appended to a complete encoding), and any
    // residual bits an encoder did leave are zero padding — nonzero
    // residual bits are a distinct malformed spelling of the same bytes
    // and are rejected, never normalized away.
    if bits >= 5 {
        return Err(Error::InvalidCid(format!(
            "base32 length leaves {bits} residual bits, which cannot encode whole bytes"
        )));
    }
    if bits > 0 && (acc & ((1 << bits) - 1)) != 0 {
        return Err(Error::InvalidCid(
            "base32 has nonzero unused tail bits (noncanonical encoding)".to_string(),
        ));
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

    /// Oracle: unsupported codecs and non-CIDv1 byte forms are rejected,
    /// never reinterpreted.
    #[test]
    fn cid_rejects_other_codecs_and_versions() {
        let mut dag_pb = Cid::for_bytes(b"x").to_bytes();
        dag_pb[1] = 0x70; // dag-pb codec: not a supported atproto form
        assert!(Cid::from_bytes(&dag_pb).is_err());
        let mut v0 = Cid::for_bytes(b"x").to_bytes();
        v0[0] = 0x00;
        assert!(Cid::from_bytes(&v0).is_err());
        assert!(Cid::parse("zQmWrongMultibase").is_err());
    }

    /// Oracle: the official AT Protocol blob specification
    /// (https://atproto.com/specs/blob) — blob references are CIDv1 /
    /// raw (0x55) / sha2-256, and its worked example CID must parse,
    /// keep the raw codec, and round-trip byte-for-byte in both forms.
    #[test]
    fn spec_example_raw_blob_cid_parses_and_roundtrips() {
        let cid =
            Cid::parse("bafkreibjfgx2gprinfvicegelk5kosd6y2frmqpqzwqkg7usac74l3t2v4").unwrap();
        assert_eq!(cid.codec(), RAW_CODEC);
        assert_eq!(
            cid.to_string(),
            "bafkreibjfgx2gprinfvicegelk5kosd6y2frmqpqzwqkg7usac74l3t2v4"
        );
        let bytes = cid.to_bytes();
        assert_eq!(&bytes[..4], &[0x01, 0x55, 0x12, 0x20]);
        assert_eq!(Cid::from_bytes(&bytes).unwrap(), cid);
    }

    /// Oracle: the AT Protocol blob specification — the codec is part of
    /// a CID's identity. Invariant: for any bytes, the dag-cbor and raw
    /// CIDs over them are distinct and never alias, each round-trips
    /// through string and binary forms with codec and digest intact,
    /// and each verifies exactly its own bytes.
    #[test]
    fn codec_is_identity_and_roundtrips_for_both_codecs() {
        for sample in [&b""[..], b"hello atproto", b"blob bytes \x00\xff"] {
            let repo = Cid::for_bytes(sample);
            let blob = Cid::for_blob_bytes(sample);
            assert_eq!(repo.codec(), DAG_CBOR_CODEC);
            assert_eq!(blob.codec(), RAW_CODEC);
            assert_eq!(repo.digest(), blob.digest());
            assert_ne!(repo, blob);
            for cid in [repo, blob] {
                assert_eq!(Cid::parse(&cid.to_string()).unwrap(), cid);
                assert_eq!(Cid::from_bytes(&cid.to_bytes()).unwrap(), cid);
                assert!(cid.verify_bytes(sample));
                assert!(!cid.verify_bytes(b"different bytes"));
            }
        }
    }

    /// Oracle: repository boundaries stay dag-cbor-only — the raw blob
    /// form is rejected by the repo reader even though the general
    /// parser accepts it, and malformed raw forms are rejected by both.
    #[test]
    fn repo_reader_rejects_raw_and_malformed_cids() {
        let blob = Cid::for_blob_bytes(b"blob");
        assert!(Cid::read_from_repo(&blob.to_bytes()).is_err());
        let repo = Cid::for_bytes(b"block");
        let (read, used) = Cid::read_from_repo(&repo.to_bytes()).unwrap();
        assert_eq!(read, repo);
        assert_eq!(used, repo.to_bytes().len());
        let truncated = &blob.to_bytes()[..10];
        assert!(Cid::from_bytes(truncated).is_err());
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

    /// Oracle: issue #25419 — canonical base32 (RFC 4648 §3.5: pad bits
    /// MUST be zero and are checked) — a spelling whose length leaves
    /// residual bits that cannot encode whole bytes, or whose unused
    /// tail bits are nonzero, is malformed even when it would decode to
    /// the same bytes as a canonical CID.
    #[test]
    fn base32_rejects_noncanonical_tails() {
        // Lengths that leave 5..=7 residual bits cannot encode bytes.
        assert!(base32_decode("m").is_err());
        assert!(base32_decode("mzx").is_err());
        assert!(base32_decode("mzxw6y").is_err());
        // "my" is the canonical encoding of b"f"; "mz" sets an unused
        // tail bit while decoding to the same byte.
        assert_eq!(base32_decode("my").unwrap(), b"f");
        assert!(base32_decode("mz").is_err());
        // The spec example CID with an appended symbol, and with its
        // last symbol's unused tail bits set, are both rejected; the
        // canonical spelling still parses and round-trips.
        // The multibase `b` prefix is added by each probe below.
        let canonical = "afkreibjfgx2gprinfvicegelk5kosd6y2frmqpqzwqkg7usac74l3t2v4";
        assert!(Cid::parse(&format!("b{canonical}a")).is_err());
        let mut nonzero_tail = canonical.to_string();
        nonzero_tail.replace_range(nonzero_tail.len() - 1.., "7");
        assert!(Cid::parse(&format!("b{nonzero_tail}")).is_err());
        let cid = Cid::parse(&format!("b{canonical}")).unwrap();
        assert_eq!(cid.to_string(), format!("b{canonical}"));
    }

    /// Oracle: codec predicates classify dag-cbor, raw, and unknown codecs
    /// accurately, and stack-encoded Display matches `base32_encode(to_bytes)`
    /// byte-for-byte for both single-byte and multi-byte varint codecs.
    #[test]
    fn cid_codec_predicates_and_stack_display_parity() {
        let repo = Cid::for_bytes(b"repo block");
        let blob = Cid::for_blob_bytes(b"blob payload");
        let custom = Cid::for_bytes_as(0x0100, b"multi-byte codec");

        assert!(repo.is_dag_cbor());
        assert!(!repo.is_raw());
        assert_eq!(repo.codec_name(), "dag-cbor");

        assert!(blob.is_raw());
        assert!(!blob.is_dag_cbor());
        assert_eq!(blob.codec_name(), "raw");

        assert!(!custom.is_dag_cbor());
        assert!(!custom.is_raw());
        assert_eq!(custom.codec_name(), "unknown");

        for cid in [repo, blob, custom] {
            let expected = format!("b{}", base32_encode(&cid.to_bytes()));
            assert_eq!(cid.to_string(), expected);
        }
    }

    /// Oracle: `read_varint` rejects empty slices, unterminated continuations,
    /// and overlong (>63-bit shift) encodings.
    #[test]
    fn read_varint_rejects_truncation_and_overflow() {
        let mut pos = 0;
        assert!(read_varint(&[], &mut pos).is_err());

        let mut pos = 0;
        assert!(read_varint(&[0x80], &mut pos).is_err());

        let mut pos = 0;
        let overlong = [0x80u8; 10];
        assert!(read_varint(&overlong, &mut pos).is_err());
    }
}

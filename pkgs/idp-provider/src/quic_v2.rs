//! RFC 9369 QUIC version 2 protocol vectors (issue #24934).
//! Oracles: RFC 9369 §3.1 — the long-header Version field is
//! 0x6b3343cf, the first four bytes of the SHA-256 of "QUICv2
//! version number". RFC 9369 §3.2 — every version 2 long-header
//! packet type differs from version 1: Initial 0b01, 0-RTT 0b10,
//! Handshake 0b11, Retry 0b00 (version 1: Initial 0b00, 0-RTT 0b01,
//! Handshake 0b10, Retry 0b11). RFC 9369 §3.3.1 — the Initial salt
//! is 0x0dede3def700a6db819381be6e269dcbf9bd2ed9, the first 20 bytes
//! of the SHA-256 of "QUICv2 salt". RFC 9369 §3.3.2 — the HKDF
//! labels of [QUIC-TLS] change from "quic key"/"quic iv"/"quic hp"/
//! "quic ku" to "quicv2 key"/"quicv2 iv"/"quicv2 hp"/"quicv2 ku";
//! the "client in"/"server in" labels are unchanged. RFC 9369
//! §3.3.3 — the Retry Integrity Tag secret is the SHA-256 of
//! "QUICv2 retry secret", and its key/nonce are derived from that
//! secret with the "quicv2 key"/"quicv2 iv" labels. RFC 9369
//! Appendix A.1 — the worked key schedule for the 8-byte client
//! Destination Connection ID 0x8394c8f03e515708.
//!
//! This module is the executable form of those vectors: the version
//! constants, the long-header type shuffle, the HKDF-Expand-Label
//! encodings, and the full Initial key derivation. It is
//! deliberately transport-free (no sockets, no packet I/O) so the
//! vectors can be tested in the crate's normal test path.

use sha2::{Digest, Sha256};

/// Long-header Version field for QUIC version 2 (RFC 9369 §3.1).
pub const VERSION_V2: u32 = 0x6b33_43cf;

/// Long-header Version field for QUIC version 1 (RFC 9000 §17.2),
/// kept for the contrast checks: a version 2 endpoint must never
/// emit it outside version negotiation.
pub const VERSION_V1: u32 = 0x0000_0001;

/// Initial salt for version 2 (RFC 9369 §3.3.1): the first 20 bytes
/// of SHA-256("QUICv2 salt").
pub const INITIAL_SALT_V2: [u8; 20] = [
    0x0d, 0xed, 0xe3, 0xde, 0xf7, 0x00, 0xa6, 0xdb, 0x81, 0x93, 0x81, 0xbe, 0x6e, 0x26, 0x9d, 0xcb,
    0xf9, 0xbd, 0x2e, 0xd9,
];

/// Initial salt for version 1 (RFC 9001 §5.2), for contrast checks.
pub const INITIAL_SALT_V1: [u8; 20] = [
    0x38, 0x76, 0x2c, 0xf7, 0xf5, 0x59, 0x34, 0xb3, 0x4d, 0x17, 0x9a, 0xe6, 0xa4, 0xc8, 0x0c, 0xad,
    0xcc, 0xbb, 0x7f, 0x0a,
];

/// HKDF labels for packet protection keys in version 2
/// (RFC 9369 §3.3.2).
pub const LABEL_KEY_V2: &str = "quicv2 key";
/// HKDF label for packet protection IVs in version 2.
pub const LABEL_IV_V2: &str = "quicv2 iv";
/// HKDF label for header protection keys in version 2.
pub const LABEL_HP_V2: &str = "quicv2 hp";
/// HKDF label for key-update secrets in version 2.
pub const LABEL_KU_V2: &str = "quicv2 ku";

/// Retry Integrity Tag secret for version 2 (RFC 9369 §3.3.3):
/// SHA-256("QUICv2 retry secret").
pub const RETRY_SECRET_V2: [u8; 32] = [
    0xc4, 0xdd, 0x24, 0x84, 0xd6, 0x81, 0xae, 0xfa, 0x4f, 0xf4, 0xd6, 0x9c, 0x2c, 0x20, 0x29, 0x99,
    0x84, 0xa7, 0x65, 0xa5, 0xd3, 0xc3, 0x19, 0x82, 0xf3, 0x8f, 0xc7, 0x41, 0x62, 0x15, 0x5e, 0x9f,
];

/// Retry Integrity Tag AEAD key for version 2 (RFC 9369 §3.3.3),
/// derived from [`RETRY_SECRET_V2`] with [`LABEL_KEY_V2`].
pub const RETRY_KEY_V2: [u8; 16] = [
    0x8f, 0xb4, 0xb0, 0x1b, 0x56, 0xac, 0x48, 0xe2, 0x60, 0xfb, 0xcb, 0xce, 0xad, 0x7c, 0xcc, 0x92,
];

/// Retry Integrity Tag nonce for version 2 (RFC 9369 §3.3.3),
/// derived from [`RETRY_SECRET_V2`] with [`LABEL_IV_V2`].
pub const RETRY_NONCE_V2: [u8; 12] = [
    0xd8, 0x69, 0x69, 0xbc, 0x2d, 0x7c, 0x6d, 0x99, 0x90, 0xef, 0xb0, 0x4a,
];

/// A QUIC long-header packet kind. The two-bit type encoding is
/// version-specific (RFC 9369 §3.2 shuffles every value relative
/// to version 1), so the version is part of the mapping, never an
/// assumption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LongHeaderKind {
    Initial,
    ZeroRtt,
    Handshake,
    Retry,
}

impl LongHeaderKind {
    /// The two type bits this kind carries in a version 2 long
    /// header (RFC 9369 §3.2).
    pub fn type_bits_v2(self) -> u8 {
        match self {
            LongHeaderKind::Initial => 0b01,
            LongHeaderKind::ZeroRtt => 0b10,
            LongHeaderKind::Handshake => 0b11,
            LongHeaderKind::Retry => 0b00,
        }
    }

    /// The two type bits this kind carries in a version 1 long
    /// header (RFC 9000 §17.2), for contrast checks.
    pub fn type_bits_v1(self) -> u8 {
        match self {
            LongHeaderKind::Initial => 0b00,
            LongHeaderKind::ZeroRtt => 0b01,
            LongHeaderKind::Handshake => 0b10,
            LongHeaderKind::Retry => 0b11,
        }
    }

    /// Decode the type bits of a version 2 long header.
    pub fn from_type_bits_v2(bits: u8) -> Option<Self> {
        match bits & 0b11 {
            0b01 => Some(LongHeaderKind::Initial),
            0b10 => Some(LongHeaderKind::ZeroRtt),
            0b11 => Some(LongHeaderKind::Handshake),
            _ => Some(LongHeaderKind::Retry),
        }
    }
}

/// Build the first byte of a version 2 long header for `kind` with
/// a packet number encoded on `pn_len` bytes (1..=4). Layout
/// (RFC 9000 §17.2 as shuffled by RFC 9369 §3.2): header form (1),
/// fixed bit (1), the two type bits, two reserved bits (0), and
/// the packet-number length minus one. Retry packets have no
/// packet number; their low four bits are the unused field, set to
/// 0b1111 here to match the RFC 9369 Appendix A.4 sample.
pub fn long_header_first_byte_v2(kind: LongHeaderKind, pn_len: usize) -> u8 {
    if kind == LongHeaderKind::Retry {
        return 0b1100_0000 | (kind.type_bits_v2() << 4) | 0b1111;
    }
    assert!((1..=4).contains(&pn_len), "packet number length 1..=4");
    0b1100_0000 | (kind.type_bits_v2() << 4) | ((pn_len - 1) as u8)
}

/// The kind carried by the first byte of a version 2 long header,
/// or `None` if the header-form or fixed bit is unset.
pub fn parse_long_header_kind_v2(first_byte: u8) -> Option<LongHeaderKind> {
    if first_byte & 0b1100_0000 != 0b1100_0000 {
        return None;
    }
    LongHeaderKind::from_type_bits_v2((first_byte >> 4) & 0b11)
}

/// HMAC-SHA-256 (RFC 2104) over `msg` with `key`, built on the
/// crate's SHA-256. Keys longer than the 64-byte block are hashed
/// first; shorter keys are zero-padded.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.iter().map(|b| b ^ 0x36).collect::<Vec<u8>>());
    inner.update(msg);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(block.iter().map(|b| b ^ 0x5c).collect::<Vec<u8>>());
    outer.update(inner_hash);
    outer.finalize().into()
}

/// HKDF-Extract (RFC 5869 §2.2) with SHA-256: PRK = HMAC(salt, IKM).
/// An absent salt is the string of HashLen zeros; QUIC always
/// passes its version salt explicitly.
pub fn hkdf_extract(salt: &[u8], ikm: &[u8]) -> [u8; 32] {
    hmac_sha256(salt, ikm)
}

/// HKDF-Expand (RFC 5869 §2.3) with SHA-256.
pub fn hkdf_expand(prk: &[u8; 32], info: &[u8], len: usize) -> Vec<u8> {
    assert!(len <= 255 * 32, "HKDF-Expand length bound (RFC 5869)");
    let mut out = Vec::with_capacity(len);
    let mut t: Vec<u8> = Vec::new();
    let mut counter = 1u8;
    while out.len() < len {
        let mut msg = t.clone();
        msg.extend_from_slice(info);
        msg.push(counter);
        t = hmac_sha256(prk, &msg).to_vec();
        out.extend_from_slice(&t);
        counter += 1;
    }
    out.truncate(len);
    out
}

/// The HkdfLabel structure of RFC 8446 §7.1 as used by
/// HKDF-Expand-Label in [QUIC-TLS] §5.1: uint16 length, the label
/// prefixed with "tls13 " as a length-prefixed string, and an
/// empty context. RFC 9369 Appendix A.1 prints these encodings for
/// the version 2 labels; the tests pin them byte-for-byte.
pub fn hkdf_label_encode(label: &str, length: usize) -> Vec<u8> {
    let full_label = format!("tls13 {label}");
    let mut out = Vec::with_capacity(2 + 1 + full_label.len() + 1);
    out.extend_from_slice(&(length as u16).to_be_bytes());
    out.push(full_label.len() as u8);
    out.extend_from_slice(full_label.as_bytes());
    out.push(0); // zero-length context
    out
}

/// HKDF-Expand-Label (RFC 8446 §7.1): HKDF-Expand over the encoded
/// HkdfLabel.
pub fn hkdf_expand_label(secret: &[u8; 32], label: &str, length: usize) -> Vec<u8> {
    hkdf_expand(secret, &hkdf_label_encode(label, length), length)
}

/// Derive the common Initial secret for a connection:
/// HKDF-Extract(initial_salt, dcid) with the version 2 salt
/// (RFC 9369 §3.3.1, [QUIC-TLS] §5.2).
pub fn initial_secret_v2(dcid: &[u8]) -> [u8; 32] {
    hkdf_extract(&INITIAL_SALT_V2, dcid)
}

/// Packet-protection material for one endpoint at Initial level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialKeys {
    pub key: [u8; 16],
    pub iv: [u8; 12],
    pub hp: [u8; 16],
}

/// Derive one endpoint's Initial secret and keys. `role_label` is
/// "client in" or "server in" (unchanged from version 1); the key,
/// IV and header-protection derivations use the version 2 labels
/// (RFC 9369 §3.3.2).
pub fn derive_initial_keys(initial_secret: &[u8; 32], role_label: &str) -> (Vec<u8>, InitialKeys) {
    let endpoint_secret = hkdf_expand_label(initial_secret, role_label, 32);
    let mut secret = [0u8; 32];
    secret.copy_from_slice(&endpoint_secret);
    let mut key = [0u8; 16];
    key.copy_from_slice(&hkdf_expand_label(&secret, LABEL_KEY_V2, 16));
    let mut iv = [0u8; 12];
    iv.copy_from_slice(&hkdf_expand_label(&secret, LABEL_IV_V2, 12));
    let mut hp = [0u8; 16];
    hp.copy_from_slice(&hkdf_expand_label(&secret, LABEL_HP_V2, 16));
    (endpoint_secret, InitialKeys { key, iv, hp })
}

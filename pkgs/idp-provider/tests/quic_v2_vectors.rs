//! Protocol-vector tests for QUIC version 2 (issue #24934).
//! Oracles: RFC 9369 Appendix A.1 (worked key schedule for DCID
//! 0x8394c8f03e515708), Appendix A.2/A.3/A.4 (sample long headers),
//! and §3.1/§3.3.1/§3.3.3 (the version, salt and Retry secret are
//! SHA-256 derivations over fixed strings).

use idp_provider::quic_v2::*;
use sha2::{Digest, Sha256};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

const DCID: [u8; 8] = [0x83, 0x94, 0xc8, 0xf0, 0x3e, 0x51, 0x57, 0x08];

#[test]
fn version_field_is_sha256_derived_and_distinct() {
    // RFC 9369 §3.1: version = first 4 bytes of
    // SHA-256("QUICv2 version number").
    let digest = Sha256::digest(b"QUICv2 version number");
    assert_eq!(&digest[..4], &VERSION_V2.to_be_bytes());
    assert_eq!(VERSION_V2, 0x6b33_43cf);
    assert_ne!(VERSION_V2, VERSION_V1);
}

#[test]
fn initial_salt_is_sha256_derived_and_distinct() {
    // RFC 9369 §3.3.1: salt = first 20 bytes of
    // SHA-256("QUICv2 salt").
    let digest = Sha256::digest(b"QUICv2 salt");
    assert_eq!(&digest[..20], &INITIAL_SALT_V2);
    assert_eq!(
        hex(&INITIAL_SALT_V2),
        "0dede3def700a6db819381be6e269dcbf9bd2ed9"
    );
    assert_ne!(INITIAL_SALT_V2, INITIAL_SALT_V1);
}

#[test]
fn packet_types_are_shuffled_relative_to_v1() {
    // RFC 9369 §3.2: every version 2 type differs from version 1.
    for kind in [
        LongHeaderKind::Initial,
        LongHeaderKind::ZeroRtt,
        LongHeaderKind::Handshake,
        LongHeaderKind::Retry,
    ] {
        assert_ne!(kind.type_bits_v2(), kind.type_bits_v1(), "{kind:?}");
    }
    assert_eq!(LongHeaderKind::Initial.type_bits_v2(), 0b01);
    assert_eq!(LongHeaderKind::ZeroRtt.type_bits_v2(), 0b10);
    assert_eq!(LongHeaderKind::Handshake.type_bits_v2(), 0b11);
    assert_eq!(LongHeaderKind::Retry.type_bits_v2(), 0b00);
}

#[test]
fn sample_long_header_first_bytes_match_appendix() {
    // RFC 9369 A.2: client Initial, 4-byte packet number -> 0xd3.
    assert_eq!(long_header_first_byte_v2(LongHeaderKind::Initial, 4), 0xd3);
    // RFC 9369 A.3: server Initial, 2-byte packet number -> 0xd1.
    assert_eq!(long_header_first_byte_v2(LongHeaderKind::Initial, 2), 0xd1);
    // RFC 9369 A.4: Retry -> 0xcf.
    assert_eq!(long_header_first_byte_v2(LongHeaderKind::Retry, 1), 0xcf);
    // Round-trip through the parser.
    assert_eq!(
        parse_long_header_kind_v2(0xd3),
        Some(LongHeaderKind::Initial)
    );
    assert_eq!(parse_long_header_kind_v2(0xcf), Some(LongHeaderKind::Retry));
    // A short header (form bit clear) is not a long header.
    assert_eq!(parse_long_header_kind_v2(0x40), None);
}

#[test]
fn hkdf_label_encodings_match_appendix_a1() {
    // RFC 9369 A.1 prints the HkdfLabel encodings byte-for-byte.
    assert_eq!(
        hex(&hkdf_label_encode("client in", 32)),
        "00200f746c73313320636c69656e7420696e00"
    );
    assert_eq!(
        hex(&hkdf_label_encode("server in", 32)),
        "00200f746c7331332073657276657220696e00"
    );
    assert_eq!(
        hex(&hkdf_label_encode(LABEL_KEY_V2, 16)),
        "001010746c73313320717569637632206b657900"
    );
    assert_eq!(
        hex(&hkdf_label_encode(LABEL_IV_V2, 12)),
        "000c0f746c7331332071756963763220697600"
    );
    assert_eq!(
        hex(&hkdf_label_encode(LABEL_HP_V2, 16)),
        "00100f746c7331332071756963763220687000"
    );
}

#[test]
fn initial_secret_matches_appendix_a1() {
    // RFC 9369 A.1: HKDF-Extract(v2 salt, DCID).
    assert_eq!(
        hex(&initial_secret_v2(&DCID)),
        "2062e8b3cd8d52092614b8071d0aa1fb7c2e3ac193f78b280e72d8f5751f6aba"
    );
}

#[test]
fn client_initial_keys_match_appendix_a1() {
    let secret = initial_secret_v2(&DCID);
    let (endpoint_secret, keys) = derive_initial_keys(&secret, "client in");
    assert_eq!(
        hex(&endpoint_secret),
        "14ec9d6eb9fd7af83bf5a668bc17a7e283766aade7ecd0891f70f9ff7f4bf47b"
    );
    assert_eq!(hex(&keys.key), "8b1a0bc121284290a29e0971b5cd045d");
    assert_eq!(hex(&keys.iv), "91f73e2351d8fa91660e909f");
    assert_eq!(hex(&keys.hp), "45b95e15235d6f45a6b19cbcb0294ba9");
}

#[test]
fn server_initial_keys_match_appendix_a1() {
    let secret = initial_secret_v2(&DCID);
    let (endpoint_secret, keys) = derive_initial_keys(&secret, "server in");
    assert_eq!(
        hex(&endpoint_secret),
        "0263db1782731bf4588e7e4d93b7463907cb8cd8200b5da55a8bd488eafc37c1"
    );
    assert_eq!(hex(&keys.key), "82db637861d55e1d011f19ea71d5d2a7");
    assert_eq!(hex(&keys.iv), "dd13c276499c0249d3310652");
    assert_eq!(hex(&keys.hp), "edf6d05c83121201b436e16877593c3a");
}

#[test]
fn retry_material_matches_section_3_3_3() {
    // RFC 9369 §3.3.3: secret = SHA-256("QUICv2 retry secret");
    // key/nonce derive from it with the quicv2 key/iv labels.
    assert_eq!(
        &Sha256::digest(b"QUICv2 retry secret")[..],
        &RETRY_SECRET_V2
    );
    assert_eq!(
        hkdf_expand_label(&RETRY_SECRET_V2, LABEL_KEY_V2, 16),
        RETRY_KEY_V2
    );
    assert_eq!(
        hkdf_expand_label(&RETRY_SECRET_V2, LABEL_IV_V2, 12),
        RETRY_NONCE_V2
    );
}

use fleet_secrets::reconcile::journal::{
    FRAME_HEADER_LEN, FRAME_MAGIC, FRAME_VERSION, GENESIS_DIGEST, MAX_FRAME_CIPHERTEXT,
    MAX_REF_LEN, MAX_SAFE_INTEGER, OWNING_STEP, is_opaque_ref,
};

#[test]
fn journal_framing_and_chain_constants_are_pinned() {
    assert_eq!(OWNING_STEP, 5);
    assert_eq!(FRAME_MAGIC, *b"FRJ1");
    assert_eq!(FRAME_VERSION, 1);
    assert_eq!(FRAME_HEADER_LEN, 33);
    assert_eq!(MAX_FRAME_CIPHERTEXT, 1 << 20);
    assert_eq!(GENESIS_DIGEST.len(), 64);
    assert!(GENESIS_DIGEST.bytes().all(|b| b == b'0'));
    assert_eq!(MAX_SAFE_INTEGER, (1u64 << 53) - 1);
    assert_eq!(MAX_REF_LEN, 128);
}

#[test]
fn is_opaque_ref_enforces_strict_identifier_charset_and_bound() {
    assert!(is_opaque_ref("evt-001"));
    assert!(is_opaque_ref("run_2026:12.09"));
    assert!(!is_opaque_ref(""));
    assert!(!is_opaque_ref("-leading-dash"));
    assert!(!is_opaque_ref(".leading-dot"));
    assert!(!is_opaque_ref("has space"));
    assert!(!is_opaque_ref("bad/slash"));
    let max_ok = "a".repeat(MAX_REF_LEN);
    let too_long = "a".repeat(MAX_REF_LEN + 1);
    assert!(is_opaque_ref(&max_ok));
    assert!(!is_opaque_ref(&too_long));
}

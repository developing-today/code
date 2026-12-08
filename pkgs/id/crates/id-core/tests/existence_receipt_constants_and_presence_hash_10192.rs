#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::existence_receipt::{
    ASSERTION_VERIFIED_PRESENT, PRESENCE_DOMAIN, RECEIPT_DOMAIN, TAG_ACCEPTED, TAG_RETAINED_UNTIL,
    TAG_VERIFIED_PRESENT, presence_response, subject_digest,
};

#[test]
fn b19_constants_and_tags_are_stable() {
    assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
    assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");
    assert_eq!(TAG_ACCEPTED, 1);
    assert_eq!(TAG_RETAINED_UNTIL, 2);
    assert_eq!(TAG_VERIFIED_PRESENT, 3);
    assert_eq!(ASSERTION_VERIFIED_PRESENT, "verified_present");
}

#[test]
fn presence_response_binds_both_challenge_and_content() {
    let c1 = [0x11; 32];
    let c2 = [0x22; 32];
    let d1 = subject_digest(b"hello");
    let d2 = subject_digest(b"world");
    assert_ne!(d1, d2);
    assert_eq!(d1, subject_digest(b"hello"));

    let r1 = presence_response(&c1, b"hello");
    assert_eq!(r1, presence_response(&c1, b"hello"));
    assert_ne!(r1, presence_response(&c2, b"hello"));
    assert_ne!(r1, presence_response(&c1, b"world"));
    assert_ne!(r1, d1);
}

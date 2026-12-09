#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::transport_advertisement::{
    AdError, MAX_TTL_SECONDS, TransportAdvertisement, TransportEntry, TransportKind,
};

fn make_ad(subject: String, issued_at: u64, expires_at: u64) -> TransportAdvertisement {
    TransportAdvertisement {
        subject,
        transports: vec![TransportEntry {
            kind: TransportKind::Tcp,
            endpoint: "203.0.113.1:443".to_string(),
            priority: 10,
            broker: None,
        }],
        issued_at,
        expires_at,
        sequence: 1,
    }
}

#[test]
fn verify_returns_specific_errors_for_all_invalid_inputs() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let other = SigningKey::from_bytes(&[12u8; 32]);
    let subject = TransportAdvertisement::subject_for(&key.verifying_key());
    let other_subject = TransportAdvertisement::subject_for(&other.verifying_key());

    let signed = make_ad(subject.clone(), 1000, 4600).sign(&key);
    assert_eq!(signed.verify(&other_subject), Err(AdError::SubjectMismatch));

    let bad_subj_ad = make_ad("not-hex".to_string(), 1000, 4600).sign(&key);
    assert_eq!(bad_subj_ad.verify("not-hex"), Err(AdError::BadSubjectKey));

    let mut bad_sig = signed.clone();
    bad_sig.signature = "zz".to_string();
    assert_eq!(bad_sig.verify(&subject), Err(AdError::BadSignatureEncoding));

    let mut tampered = signed;
    tampered.advertisement.sequence = 2;
    assert_eq!(tampered.verify(&subject), Err(AdError::SignatureInvalid));

    let zero_ttl = make_ad(subject.clone(), 1000, 1000).sign(&key);
    assert_eq!(zero_ttl.verify(&subject), Err(AdError::TtlInvalid));

    let over_ttl = make_ad(subject.clone(), 1000, 1000 + MAX_TTL_SECONDS + 1).sign(&key);
    assert_eq!(over_ttl.verify(&subject), Err(AdError::TtlInvalid));
}

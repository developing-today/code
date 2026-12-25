#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{ChunkRecord, NamespaceId, StreamDescriptor, StreamError};

#[test]
fn tampering_signed_chunk_fields_fails_signature_verification() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([2u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        20,
    )
    .unwrap();
    let payload = PayloadId::of(HashProfile::RawBlake3_256, b"hello").unwrap();

    let signed = ChunkRecord::unsigned(
        desc.stream_id,
        b"tenant-1".to_vec(),
        0,
        None,
        &payload,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();

    let mut bad_seq = signed.clone();
    bad_seq.sequence = 1;
    assert_eq!(bad_seq.verify_signature(), Err(StreamError::BadSignature));

    let mut bad_scope = signed.clone();
    bad_scope.tenant_scope = b"tenant-2".to_vec();
    assert_eq!(bad_scope.verify_signature(), Err(StreamError::BadSignature));

    let mut bad_sig = signed;
    bad_sig.signature[0] ^= 0xFF;
    assert_eq!(bad_sig.verify_signature(), Err(StreamError::BadSignature));
}

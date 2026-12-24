#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{ChunkRecord, NamespaceId, StreamDescriptor};

#[test]
fn chunk_record_signs_verifies_and_roundtrips_canonical_cbor() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([1u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        10,
    )
    .unwrap();
    let payload = PayloadId::of(HashProfile::RawBlake3_256, b"chunk-0").unwrap();

    let chunk = ChunkRecord::unsigned(
        desc.stream_id,
        b"tenant-a".to_vec(),
        0,
        None,
        &payload,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();

    chunk.verify_signature().unwrap();
    let bytes = chunk.canonical_bytes().unwrap();
    let decoded = ChunkRecord::decode(&bytes).unwrap();
    assert_eq!(decoded, chunk);
    assert_eq!(decoded.record_id().unwrap(), chunk.record_id().unwrap());
}

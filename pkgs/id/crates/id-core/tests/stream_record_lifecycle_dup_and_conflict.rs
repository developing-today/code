#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    AppendOutcome, ChunkRecord, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
};

#[test]
fn identical_redelivery_is_duplicate_and_differing_record_is_sequence_conflict() {
    let key = SigningKey::from_bytes(&[15u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([5u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        50,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"t1".to_vec(), None).unwrap();

    let p0 = PayloadId::of(HashProfile::RawBlake3_256, b"orig").unwrap();
    let c0 = ChunkRecord::unsigned(
        sid,
        b"t1".to_vec(),
        0,
        None,
        &p0,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();
    assert_eq!(lc.append_chunk(&c0).unwrap(), AppendOutcome::Appended);
    assert_eq!(lc.append_chunk(&c0).unwrap(), AppendOutcome::Duplicate);
    assert_eq!(lc.descriptor().current_seq, 1);

    let p_alt = PayloadId::of(HashProfile::RawBlake3_256, b"equivocation").unwrap();
    let c0_alt = ChunkRecord::unsigned(
        sid,
        b"t1".to_vec(),
        0,
        None,
        &p_alt,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();
    assert_eq!(
        lc.append_chunk(&c0_alt),
        Err(StreamError::SequenceConflict { sequence: 0 })
    );
}

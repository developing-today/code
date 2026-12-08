#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    ChunkRecord, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
};

#[test]
fn sequence_gap_and_missing_prev_record_id_are_rejected() {
    let key = SigningKey::from_bytes(&[16u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([6u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        60,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"t1".to_vec(), None).unwrap();

    let p = PayloadId::of(HashProfile::RawBlake3_256, b"data").unwrap();
    let gap = ChunkRecord::unsigned(sid, b"t1".to_vec(), 2, None, &p, "application/octet-stream")
        .unwrap()
        .sign(&key)
        .unwrap();
    assert_eq!(
        lc.append_chunk(&gap),
        Err(StreamError::SequenceGap {
            expected: 0,
            found: 2,
        })
    );

    let c0 = ChunkRecord::unsigned(sid, b"t1".to_vec(), 0, None, &p, "application/octet-stream")
        .unwrap()
        .sign(&key)
        .unwrap();
    lc.append_chunk(&c0).unwrap();

    // Sequence 1 with prev_record_id == None breaks the chain.
    let broken =
        ChunkRecord::unsigned(sid, b"t1".to_vec(), 1, None, &p, "application/octet-stream")
            .unwrap()
            .sign(&key)
            .unwrap();
    assert_eq!(lc.append_chunk(&broken), Err(StreamError::ChainBreak));
}

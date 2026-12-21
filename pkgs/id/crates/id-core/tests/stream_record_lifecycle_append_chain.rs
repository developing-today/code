#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    AppendOutcome, ChunkRecord, NamespaceId, Resolution, StreamDescriptor, StreamLifecycle,
    StreamState,
};

#[test]
fn lifecycle_appends_chained_chunks_and_tracks_head() {
    let key = SigningKey::from_bytes(&[14u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([4u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        40,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"t1".to_vec(), None).unwrap();

    assert_eq!(lc.last_record_id(), None);
    assert_eq!(
        lc.resolve(),
        Resolution::Live {
            state: StreamState::Open
        }
    );

    let p0 = PayloadId::of(HashProfile::RawBlake3_256, b"c0").unwrap();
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
    let id0 = c0.record_id().unwrap();
    assert_eq!(lc.append_chunk(&c0).unwrap(), AppendOutcome::Appended);
    assert_eq!(lc.descriptor().current_seq, 1);
    assert_eq!(lc.last_record_id(), Some(id0));

    let p1 = PayloadId::of(HashProfile::RawBlake3_256, b"c1").unwrap();
    let c1 = ChunkRecord::unsigned(
        sid,
        b"t1".to_vec(),
        1,
        Some(id0),
        &p1,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();
    let id1 = c1.record_id().unwrap();
    assert_eq!(lc.append_chunk(&c1).unwrap(), AppendOutcome::Appended);
    assert_eq!(lc.chain(), &[id0, id1]);
    assert_eq!(lc.descriptor().current_seq, 2);
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    AppendOutcome, ChunkRecord, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
    StreamState,
};

#[test]
fn pause_blocks_appends_and_finalize_until_resumed() {
    let key = SigningKey::from_bytes(&[22u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([9u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        90,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"t1".to_vec(), None).unwrap();

    lc.pause().unwrap();
    assert_eq!(lc.state(), StreamState::Paused);
    assert_eq!(lc.descriptor().generation, 1);

    let p = PayloadId::of(HashProfile::RawBlake3_256, b"c").unwrap();
    let c0 = ChunkRecord::unsigned(sid, b"t1".to_vec(), 0, None, &p, "application/octet-stream")
        .unwrap()
        .sign(&key)
        .unwrap();
    assert_eq!(
        lc.append_chunk(&c0),
        Err(StreamError::NotOpen {
            state: StreamState::Paused
        })
    );
    assert_eq!(
        lc.begin_finalize(),
        Err(StreamError::BadTransition {
            from: StreamState::Paused,
            action: "finalize",
        })
    );

    lc.resume().unwrap();
    assert_eq!(lc.state(), StreamState::Open);
    assert_eq!(lc.descriptor().generation, 2);
    assert_eq!(lc.append_chunk(&c0).unwrap(), AppendOutcome::Appended);
}

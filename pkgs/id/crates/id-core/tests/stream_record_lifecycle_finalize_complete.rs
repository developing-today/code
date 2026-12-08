#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    ChunkRecord, NamespaceId, Resolution, StreamDescriptor, StreamError, StreamLifecycle,
    StreamState, TerminalKind, TerminalRecord,
};

#[test]
fn finalize_and_complete_closes_stream_and_resolves_final_ref() {
    let key = SigningKey::from_bytes(&[23u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([10u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        100,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"t1".to_vec(), None).unwrap();

    let final_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"assembled").unwrap();
    let comp = TerminalRecord::unsigned(TerminalKind::Completed, sid, Some(final_id))
        .unwrap()
        .sign(&key)
        .unwrap();

    // Cannot complete directly from Open.
    assert_eq!(
        lc.complete(comp.clone()),
        Err(StreamError::BadTransition {
            from: StreamState::Open,
            action: "completed",
        })
    );

    lc.begin_finalize().unwrap();
    assert_eq!(lc.state(), StreamState::Finalizing);
    lc.complete(comp.clone()).unwrap();
    assert_eq!(lc.state(), StreamState::Completed);
    assert_eq!(lc.terminal_record(), Some(&comp));
    assert_eq!(lc.resolve(), Resolution::Completed { final_id });

    // Terminal stream rejects further chunks and transitions.
    let p = PayloadId::of(HashProfile::RawBlake3_256, b"late").unwrap();
    let late = ChunkRecord::unsigned(sid, b"t1".to_vec(), 0, None, &p, "application/octet-stream")
        .unwrap()
        .sign(&key)
        .unwrap();
    assert_eq!(lc.append_chunk(&late), Err(StreamError::Terminal));
    assert_eq!(lc.pause(), Err(StreamError::Terminal));
}

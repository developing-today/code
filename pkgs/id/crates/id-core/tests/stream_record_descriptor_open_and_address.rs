#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::stream_record::{NamespaceId, StreamDescriptor, StreamId, StreamState};

#[test]
fn descriptor_open_derives_deterministic_id_and_rejects_empty_media_type() {
    let ns = NamespaceId::new([7u8; 32]);
    let creator = [3u8; 32];

    assert!(StreamDescriptor::open(ns, "", creator, 100).is_err());

    let d1 = StreamDescriptor::open(ns, "application/octet-stream", creator, 100).unwrap();
    let d2 = StreamDescriptor::open(ns, "application/octet-stream", creator, 100).unwrap();
    let d3 = StreamDescriptor::open(ns, "application/octet-stream", creator, 101).unwrap();

    assert_eq!(d1.stream_id, d2.stream_id);
    assert_ne!(d1.stream_id, d3.stream_id);
    assert_eq!(
        d1.stream_id,
        StreamId::derive(&ns, "application/octet-stream", &creator, 100).unwrap()
    );
    assert_eq!(d1.state, StreamState::Open);
    assert_eq!(d1.current_seq, 0);
    assert_eq!(d1.generation, 0);
    assert!(d1.final_ref.is_none());
    assert_eq!(d1.address(), d2.address());
    assert_ne!(d1.address(), d3.address());
}

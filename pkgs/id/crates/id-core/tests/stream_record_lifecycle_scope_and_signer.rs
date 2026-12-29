#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    ChunkRecord, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
};

#[test]
fn wrong_stream_wrong_scope_and_unauthorized_signer_are_rejected() {
    let creator = SigningKey::from_bytes(&[17u8; 32]);
    let stranger = SigningKey::from_bytes(&[18u8; 32]);
    let ns = NamespaceId::new([7u8; 32]);
    let desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        creator.verifying_key().to_bytes(),
        70,
    )
    .unwrap();
    let other_desc = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        creator.verifying_key().to_bytes(),
        71,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(desc, b"tenant-ok".to_vec(), None).unwrap();
    let p = PayloadId::of(HashProfile::RawBlake3_256, b"d").unwrap();

    let wrong_stream = ChunkRecord::unsigned(
        other_desc.stream_id,
        b"tenant-ok".to_vec(),
        0,
        None,
        &p,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&creator)
    .unwrap();
    assert_eq!(
        lc.append_chunk(&wrong_stream),
        Err(StreamError::StreamMismatch)
    );

    let wrong_scope = ChunkRecord::unsigned(
        sid,
        b"tenant-bad".to_vec(),
        0,
        None,
        &p,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&creator)
    .unwrap();
    assert_eq!(
        lc.append_chunk(&wrong_scope),
        Err(StreamError::ScopeMismatch)
    );

    let unauth = ChunkRecord::unsigned(
        sid,
        b"tenant-ok".to_vec(),
        0,
        None,
        &p,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&stranger)
    .unwrap();
    assert_eq!(
        lc.append_chunk(&unauth),
        Err(StreamError::UnauthorizedSigner)
    );
}

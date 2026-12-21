#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    AppendOutcome, ChunkRecord, NamespaceId, StreamDescriptor, StreamError, StreamLifecycle,
};

#[test]
fn configured_sequencer_authority_can_sign_chunks_while_third_party_cannot() {
    let creator = SigningKey::from_bytes(&[19u8; 32]);
    let seq_key = SigningKey::from_bytes(&[20u8; 32]);
    let outsider = SigningKey::from_bytes(&[21u8; 32]);

    let desc = StreamDescriptor::open(
        NamespaceId::new([8u8; 32]),
        "application/octet-stream",
        creator.verifying_key().to_bytes(),
        80,
    )
    .unwrap();
    let sid = desc.stream_id;
    let mut lc = StreamLifecycle::new(
        desc,
        b"t-mw".to_vec(),
        Some(seq_key.verifying_key().to_bytes()),
    )
    .unwrap();
    let p = PayloadId::of(HashProfile::RawBlake3_256, b"seq-chunk").unwrap();

    let by_seq = ChunkRecord::unsigned(
        sid,
        b"t-mw".to_vec(),
        0,
        None,
        &p,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&seq_key)
    .unwrap();
    let id0 = by_seq.record_id().unwrap();
    assert_eq!(lc.append_chunk(&by_seq).unwrap(), AppendOutcome::Appended);

    let by_outsider = ChunkRecord::unsigned(
        sid,
        b"t-mw".to_vec(),
        1,
        Some(id0),
        &p,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&outsider)
    .unwrap();
    assert_eq!(
        lc.append_chunk(&by_outsider),
        Err(StreamError::UnauthorizedSigner)
    );
}

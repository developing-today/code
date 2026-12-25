#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::stream_record::{NamespaceId, StreamDescriptor, TerminalKind, TerminalRecord};

#[test]
fn terminal_record_enforces_final_ref_rules_and_roundtrips() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let desc = StreamDescriptor::open(
        NamespaceId::new([3u8; 32]),
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        30,
    )
    .unwrap();
    let final_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"manifest").unwrap();

    assert!(TerminalRecord::unsigned(TerminalKind::Completed, desc.stream_id, None).is_err());
    assert!(
        TerminalRecord::unsigned(TerminalKind::Aborted, desc.stream_id, Some(final_id)).is_err()
    );
    assert!(
        TerminalRecord::unsigned(TerminalKind::Expired, desc.stream_id, Some(final_id)).is_err()
    );

    let comp = TerminalRecord::unsigned(TerminalKind::Completed, desc.stream_id, Some(final_id))
        .unwrap()
        .sign(&key)
        .unwrap();
    comp.verify_signature().unwrap();
    let bytes = comp.canonical_bytes().unwrap();
    assert_eq!(TerminalRecord::decode(&bytes).unwrap(), comp);
}

// ABI scope: host-side Rust integration test for `id_core::stream_record`;
// defines no C/WASM FFI exports or Roc platform shims. Guest-to-host ABI
// contracts live in `pkgs/id/examples/roc-world/ABI.md`,
// `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::PayloadId;
use id_core::stream_record::{
    ChunkRecord, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState, TerminalKind,
    TerminalRecord,
};

#[test]
fn stream_descriptor_and_lifecycle_complete_signed_chunk_chain() {
    let key = SigningKey::from_bytes(&[0x77u8; 32]);
    let creator = key.verifying_key().to_bytes();
    let ns = NamespaceId::new([0x11u8; 32]);

    let desc =
        StreamDescriptor::open(ns, "application/octet-stream", creator, 1_700_000_000).unwrap();
    let wire = desc.canonical_bytes().unwrap();
    let decoded = StreamDescriptor::decode(&wire).unwrap();
    assert_eq!(decoded, desc);
    assert_eq!(
        StreamState::from_token(StreamState::Open.token()),
        Some(StreamState::Open)
    );
    assert!(!StreamState::Open.is_terminal());
    assert!(StreamState::Completed.is_terminal());

    let tenant = b"tenant-79".to_vec();
    let mut lifecycle = StreamLifecycle::new(desc.clone(), tenant.clone(), None).unwrap();

    let payload = PayloadId::of(HashProfile::RawBlake3_256, b"chunk-0-bytes").unwrap();
    let chunk0 = ChunkRecord::unsigned(
        desc.stream_id.clone(),
        tenant,
        0,
        None,
        &payload,
        "application/octet-stream",
    )
    .unwrap()
    .sign(&key)
    .unwrap();
    chunk0.verify_signature().unwrap();
    let chunk_wire = chunk0.canonical_bytes().unwrap();
    assert_eq!(ChunkRecord::decode(&chunk_wire).unwrap(), chunk0);

    lifecycle.append_chunk(&chunk0).unwrap();
    lifecycle.pause().unwrap();
    lifecycle.resume().unwrap();
    lifecycle.begin_finalize().unwrap();

    let term = TerminalRecord::unsigned(
        TerminalKind::Completed,
        desc.stream_id,
        Some(payload.content_id().clone()),
    )
    .unwrap()
    .sign(&key)
    .unwrap();
    assert_eq!(TerminalKind::Completed.lands_in(), StreamState::Completed);
    lifecycle.complete(term).unwrap();
    let _res = lifecycle.resolve();
}

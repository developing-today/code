#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::stream_record::{
    NamespaceId, Resolution, StreamDescriptor, StreamError, StreamLifecycle, StreamState,
    TerminalKind, TerminalRecord,
};

#[test]
fn abort_from_finalizing_and_expire_from_paused_land_without_final_ref() {
    let key = SigningKey::from_bytes(&[24u8; 32]);
    let ns = NamespaceId::new([11u8; 32]);

    let d1 = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        110,
    )
    .unwrap();
    let sid1 = d1.stream_id;
    let mut lc1 = StreamLifecycle::new(d1, b"t1".to_vec(), None).unwrap();
    lc1.begin_finalize().unwrap();

    // Expire is disallowed from Finalizing.
    let exp_rec = TerminalRecord::unsigned(TerminalKind::Expired, sid1, None)
        .unwrap()
        .sign(&key)
        .unwrap();
    assert_eq!(
        lc1.expire(exp_rec),
        Err(StreamError::BadTransition {
            from: StreamState::Finalizing,
            action: "expired",
        })
    );

    // Abort from Finalizing succeeds.
    let ab_rec = TerminalRecord::unsigned(TerminalKind::Aborted, sid1, None)
        .unwrap()
        .sign(&key)
        .unwrap();
    lc1.abort(ab_rec).unwrap();
    assert_eq!(
        lc1.resolve(),
        Resolution::Live {
            state: StreamState::Aborted
        }
    );
    assert!(lc1.descriptor().final_ref.is_none());

    // Expire from Paused succeeds.
    let d2 = StreamDescriptor::open(
        ns,
        "application/octet-stream",
        key.verifying_key().to_bytes(),
        111,
    )
    .unwrap();
    let sid2 = d2.stream_id;
    let mut lc2 = StreamLifecycle::new(d2, b"t1".to_vec(), None).unwrap();
    lc2.pause().unwrap();
    let exp2 = TerminalRecord::unsigned(TerminalKind::Expired, sid2, None)
        .unwrap()
        .sign(&key)
        .unwrap();
    lc2.expire(exp2).unwrap();
    assert_eq!(
        lc2.resolve(),
        Resolution::Live {
            state: StreamState::Expired
        }
    );
    assert!(lc2.descriptor().final_ref.is_none());
}

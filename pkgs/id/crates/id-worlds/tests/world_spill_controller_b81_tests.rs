#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator, SpillController,
    SpillDispatchRefusal, sign_cursor_proof,
};

#[test]
fn signed_cursor_authenticator_accepts_valid_proof_and_rejects_forgery() {
    assert!(!SPILL_CURSOR_DOMAIN.is_empty());

    let key = SigningKey::from_bytes(&[81_u8; 32]);
    let other = SigningKey::from_bytes(&[82_u8; 32]);
    let auth = SignedCursorAuthenticator::new().with_pinned("spill-1", key.verifying_key());
    let ctrl = SpillController::new(&auth);

    let proof = sign_cursor_proof(&key, "spill-1", 3, 42);
    let cursor = ctrl.authenticate("spill-1", 3, 42, &proof).unwrap();
    assert_eq!(cursor.holder(), "spill-1");
    assert_eq!(cursor.epoch(), 3);
    assert_eq!(cursor.replayed_position(), 42);

    let bad_proof = sign_cursor_proof(&other, "spill-1", 3, 42);
    let err =
        AuthenticatedReplayCursor::authenticate(&auth, "spill-1", 3, 42, &bad_proof).unwrap_err();
    assert!(matches!(
        err,
        SpillDispatchRefusal::UnauthenticatedCursor { .. }
    ));
}

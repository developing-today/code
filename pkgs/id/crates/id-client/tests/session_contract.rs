#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_client::{ClientIdentity, SessionError, TestWorld};

#[test]
fn client_identity_signs_and_test_world_verifies_challenge() {
    let world = TestWorld::new();
    let client = ClientIdentity::generate();
    let other = ClientIdentity::generate();

    let sig = client.sign_challenge(world.challenge()).unwrap();
    assert!(world.verify_session(&client.verifying_key(), &sig).is_ok());

    let wrong_key = world.verify_session(&other.verifying_key(), &sig);
    assert!(matches!(wrong_key, Err(SessionError::BadSignature)));

    let short = client.sign_challenge(b"too-short");
    assert!(matches!(short, Err(SessionError::BadChallenge)));
}

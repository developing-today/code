#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::login_binding::AuthAccount;
use id_core::opaque_login::{
    ClientUpload, OFFLINE_GUESSING_DISCLOSURE, OpaqueAccountRecord, OpaqueError, OpaqueServer,
    client_login_start, client_registration_start,
};

fn register_user(
    server: &OpaqueServer,
    account: &AuthAccount,
    password: &[u8],
    id_key: &SigningKey,
) -> OpaqueAccountRecord {
    let (reg_req, pending_client) = client_registration_start(password).unwrap();
    let reg_resp = server.registration_response(account, &reg_req).unwrap();
    let upload = pending_client.finish(password, &reg_resp, id_key).unwrap();
    server.finish_registration(&upload).unwrap()
}

#[test]
fn offline_guessing_disclosure_and_error_display_are_non_empty_and_clear() {
    assert!(OFFLINE_GUESSING_DISCLOSURE.contains("encrypted form"));
    assert!(OFFLINE_GUESSING_DISCLOSURE.contains("resetting it never recovers"));
    assert_eq!(OpaqueError::Protocol.to_string(), "password login failed");
    assert_eq!(
        OpaqueError::Decode("registration upload").to_string(),
        "could not decode registration upload"
    );
    assert_eq!(
        OpaqueError::Envelope.to_string(),
        "wrapped ID key could not be processed"
    );
}

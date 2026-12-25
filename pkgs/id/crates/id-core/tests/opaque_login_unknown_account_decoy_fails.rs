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
fn unknown_account_uses_decoy_and_fails_with_same_protocol_error() {
    let server = OpaqueServer::generate();
    let ghost = AuthAccount::opaque("ghost-user").unwrap();
    let password = b"any-password";

    let (login_req, pending_client) = client_login_start(password).unwrap();
    let (login_resp, _pending_server) = server.login_response(&ghost, None, &login_req).unwrap();
    assert_ne!(login_resp, [] as [u8; 0]);

    let err = pending_client.finish(password, &login_resp).unwrap_err();
    assert_eq!(err, OpaqueError::Protocol);
}

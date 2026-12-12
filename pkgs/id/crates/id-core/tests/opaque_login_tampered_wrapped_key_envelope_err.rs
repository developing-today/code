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
fn tampered_wrapped_id_key_fails_unwrap_with_envelope_error() {
    let server = OpaqueServer::generate();
    let account = AuthAccount::opaque("dave-tamper").unwrap();
    let password = b"tamper-check-password";
    let id_key = SigningKey::from_bytes(&[0x33; 32]);
    let mut record = register_user(&server, &account, password, &id_key);

    let (login_req, pending_client) = client_login_start(password).unwrap();
    let (login_resp, pending_server) = server
        .login_response(&account, Some(&record), &login_req)
        .unwrap();
    let (finalization, unwrapper) = pending_client.finish(password, &login_resp).unwrap();
    pending_server.finish(&finalization).unwrap();

    let last = record.wrapped_id_key.len() - 1;
    record.wrapped_id_key[last] ^= 0xff;
    assert_eq!(
        unwrapper.unwrap_id_key(&record.wrapped_id_key).unwrap_err(),
        OpaqueError::Envelope
    );
}

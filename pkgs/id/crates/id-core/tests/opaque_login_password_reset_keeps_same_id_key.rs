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
fn password_reset_replaces_record_while_preserving_same_id_key() {
    let server = OpaqueServer::generate();
    let account = AuthAccount::opaque("frank-reset").unwrap();
    let id_key = SigningKey::from_bytes(&[0x55; 32]);

    let old_record = register_user(&server, &account, b"old-password", &id_key);
    let new_record = register_user(&server, &account, b"new-password", &id_key);
    assert_ne!(old_record.password_file, new_record.password_file);
    assert_ne!(old_record.wrapped_id_key, new_record.wrapped_id_key);

    let (login_req, pending_client) = client_login_start(b"new-password").unwrap();
    let (login_resp, pending_server) = server
        .login_response(&account, Some(&new_record), &login_req)
        .unwrap();
    let (finalization, unwrapper) = pending_client.finish(b"new-password", &login_resp).unwrap();
    pending_server.finish(&finalization).unwrap();

    let recovered = unwrapper.unwrap_id_key(&new_record.wrapped_id_key).unwrap();
    assert_eq!(recovered.to_bytes(), id_key.to_bytes());
    assert_eq!(
        unwrapper
            .unwrap_id_key(&old_record.wrapped_id_key)
            .unwrap_err(),
        OpaqueError::Envelope
    );
}

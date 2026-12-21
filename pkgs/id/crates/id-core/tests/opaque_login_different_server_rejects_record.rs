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
fn different_server_instance_rejects_other_servers_record() {
    let server_a = OpaqueServer::generate();
    let server_b = OpaqueServer::generate();
    let account = AuthAccount::opaque("heidi-cross-server").unwrap();
    let password = b"cross-server-password";
    let id_key = SigningKey::from_bytes(&[0x77; 32]);

    let record_a = register_user(&server_a, &account, password, &id_key);
    let (login_req, pending_client) = client_login_start(password).unwrap();
    let (login_resp, _pending_server) = server_b
        .login_response(&account, Some(&record_a), &login_req)
        .unwrap();
    assert_eq!(
        pending_client.finish(password, &login_resp).unwrap_err(),
        OpaqueError::Protocol
    );
}

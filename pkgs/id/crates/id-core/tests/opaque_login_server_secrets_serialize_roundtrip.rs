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
fn server_secrets_round_trip_and_reject_malformed_bytes() {
    assert_eq!(
        OpaqueServer::from_secret_bytes(b"too-short").unwrap_err(),
        OpaqueError::Decode("server secrets")
    );

    let server = OpaqueServer::generate();
    let secret_bytes = server.to_secret_bytes();
    let restored = OpaqueServer::from_secret_bytes(&secret_bytes).unwrap();

    let account = AuthAccount::opaque("bob-restore").unwrap();
    let password = b"long-unique-passphrase";
    let id_key = SigningKey::from_bytes(&[0x11; 32]);
    let record = register_user(&server, &account, password, &id_key);

    let (login_req, pending_client) = client_login_start(password).unwrap();
    let (login_resp, pending_server) = restored
        .login_response(&account, Some(&record), &login_req)
        .unwrap();
    let (finalization, unwrapper) = pending_client.finish(password, &login_resp).unwrap();
    let auth = pending_server.finish(&finalization).unwrap();
    assert_eq!(auth.account(), &account);
    assert_eq!(
        unwrapper
            .unwrap_id_key(&record.wrapped_id_key)
            .unwrap()
            .to_bytes(),
        id_key.to_bytes()
    );
}

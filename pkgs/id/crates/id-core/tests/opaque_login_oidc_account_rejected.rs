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
fn oidc_account_is_rejected_by_opaque_server() {
    let server = OpaqueServer::generate();
    let oidc_acct = AuthAccount::oidc("https://idp.example", "sub-99").unwrap();

    let (reg_req, _) = client_registration_start(b"pw").unwrap();
    assert!(matches!(
        server.registration_response(&oidc_acct, &reg_req),
        Err(OpaqueError::Account(_))
    ));

    let (login_req, _) = client_login_start(b"pw").unwrap();
    assert!(matches!(
        server.login_response(&oidc_acct, None, &login_req),
        Err(OpaqueError::Account(_))
    ));
}

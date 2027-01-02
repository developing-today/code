// ABI.md drift audit (2027-01-02T14:14:33Z, base 0126da795ae2): pure-Rust integration
// test for id_core::opaque_login (OpaqueServer, client_registration_start,
// client_login_start, AuthAccount). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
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
fn opaque_register_login_and_unwrap_recovers_exact_signing_key() {
    let server = OpaqueServer::generate();
    let account = AuthAccount::opaque("alice-opaque").unwrap();
    let password = b"correct-horse-battery-staple";
    let id_key = SigningKey::from_bytes(&[0x42; 32]);

    let record = register_user(&server, &account, password, &id_key);

    let (login_req, pending_client) = client_login_start(password).unwrap();
    let (login_resp, pending_server) = server
        .login_response(&account, Some(&record), &login_req)
        .unwrap();
    let (finalization, unwrapper) = pending_client.finish(password, &login_resp).unwrap();
    let authenticated = pending_server.finish(&finalization).unwrap();
    assert_eq!(authenticated.account(), &account);

    let recovered = unwrapper.unwrap_id_key(&record.wrapped_id_key).unwrap();
    assert_eq!(recovered.to_bytes(), id_key.to_bytes());
}

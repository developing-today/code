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
fn debug_formatting_redacts_all_secret_bearing_opaque_types() {
    let server = OpaqueServer::generate();
    assert_eq!(format!("{server:?}"), "OpaqueServer { .. }");

    let account = AuthAccount::opaque("grace-debug").unwrap();
    let password = b"secret-debug-password";
    let id_key = SigningKey::from_bytes(&[0x66; 32]);

    let (reg_req, pending_reg) = client_registration_start(password).unwrap();
    assert_eq!(
        format!("{pending_reg:?}"),
        "PendingClientRegistration { .. }"
    );
    let reg_resp = server.registration_response(&account, &reg_req).unwrap();
    let upload = pending_reg.finish(password, &reg_resp, &id_key).unwrap();
    let record = server.finish_registration(&upload).unwrap();

    let (login_req, pending_client) = client_login_start(password).unwrap();
    assert_eq!(format!("{pending_client:?}"), "PendingClientLogin { .. }");
    let (login_resp, pending_server) = server
        .login_response(&account, Some(&record), &login_req)
        .unwrap();
    assert!(format!("{pending_server:?}").contains("PendingServerLogin"));
    let (finalization, unwrapper) = pending_client.finish(password, &login_resp).unwrap();
    assert_eq!(format!("{unwrapper:?}"), "IdKeyUnwrapper { .. }");
    pending_server.finish(&finalization).unwrap();
}

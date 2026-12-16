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
fn malformed_messages_return_decode_errors() {
    let server = OpaqueServer::generate();
    let account = AuthAccount::opaque("eve-decode").unwrap();
    let id_key = SigningKey::from_bytes(&[0x44; 32]);

    assert_eq!(
        server.registration_response(&account, b"bad").unwrap_err(),
        OpaqueError::Decode("registration request")
    );
    let bad_upload = ClientUpload {
        registration: b"bad".to_vec(),
        wrapped_id_key: vec![],
    };
    assert_eq!(
        server.finish_registration(&bad_upload).unwrap_err(),
        OpaqueError::Decode("registration upload")
    );
    let (_, pending_reg) = client_registration_start(b"pw").unwrap();
    assert_eq!(
        pending_reg.finish(b"pw", b"bad", &id_key).unwrap_err(),
        OpaqueError::Decode("registration response")
    );
    assert_eq!(
        server.login_response(&account, None, b"bad").unwrap_err(),
        OpaqueError::Decode("credential request")
    );
    let (_, pending_login) = client_login_start(b"pw").unwrap();
    assert_eq!(
        pending_login.finish(b"pw", b"bad").unwrap_err(),
        OpaqueError::Decode("credential response")
    );
}

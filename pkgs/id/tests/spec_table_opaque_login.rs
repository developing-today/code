#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::opaque_login`.
//!
//! Covers `OFFLINE_GUESSING_DISCLOSURE`, `OpaqueServer` key roundtrip,
//! client/server registration and login flows, `IdKeyUnwrapper::unwrap_id_key`,
//! and indistinguishable `OpaqueError::Protocol` failures.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::login_binding::AuthAccount;
use id_core::opaque_login::{
    OFFLINE_GUESSING_DISCLOSURE, OpaqueError, OpaqueServer, client_login_start,
    client_registration_start,
};

const PASSWORD: &[u8] = b"correct horse battery staple";

fn account(name: &str) -> AuthAccount {
    AuthAccount::opaque(name).expect("valid opaque account")
}

#[test]
fn disclosure_and_server_secret_bytes_roundtrip() {
    assert!(!OFFLINE_GUESSING_DISCLOSURE.is_empty());

    let server = OpaqueServer::generate();
    let secret = server.to_secret_bytes();
    assert!(!secret.is_empty());

    let restored = OpaqueServer::from_secret_bytes(&secret).expect("restore server");
    assert_eq!(*restored.to_secret_bytes(), *secret);

    assert!(matches!(
        OpaqueServer::from_secret_bytes(&[]),
        Err(OpaqueError::Decode(_))
    ));
}

#[test]
fn register_login_and_unwrap_id_key_roundtrip() {
    let server = OpaqueServer::generate();
    let alice = account("alice");
    let id_key = SigningKey::from_bytes(&[11u8; 32]);

    // Registration.
    let (reg_req, pending_reg) = client_registration_start(PASSWORD).expect("reg start");
    let reg_resp = server
        .registration_response(&alice, &reg_req)
        .expect("reg resp");
    let upload = pending_reg
        .finish(PASSWORD, &reg_resp, &id_key)
        .expect("client reg finish");
    let record = server
        .finish_registration(&upload)
        .expect("server reg finish");

    // Successful login and ID key unwrap.
    let (login_req, pending_client) = client_login_start(PASSWORD).expect("login start");
    let (login_resp, pending_server) = server
        .login_response(&alice, Some(&record), &login_req)
        .expect("login resp");
    let (finalization, unwrapper) = pending_client
        .finish(PASSWORD, &login_resp)
        .expect("client login finish");
    let session = pending_server
        .finish(&finalization)
        .expect("server login finish");
    assert_eq!(session.account(), &alice);

    let unwrapped = unwrapper
        .unwrap_id_key(&record.wrapped_id_key)
        .expect("unwrap id key");
    assert_eq!(unwrapped.to_bytes(), id_key.to_bytes());

    // Tampered wrapped key fails with Envelope error.
    let mut bad_wrapped = record.wrapped_id_key.clone();
    bad_wrapped[0] ^= 0xff;
    assert_eq!(
        unwrapper.unwrap_id_key(&bad_wrapped).unwrap_err(),
        OpaqueError::Envelope
    );
}

#[test]
fn wrong_password_and_unknown_account_both_fail_with_protocol_error() {
    let server = OpaqueServer::generate();
    let alice = account("alice");
    let bob = account("bob");
    let id_key = SigningKey::from_bytes(&[22u8; 32]);

    let (reg_req, pending_reg) = client_registration_start(PASSWORD).expect("reg start");
    let reg_resp = server
        .registration_response(&alice, &reg_req)
        .expect("reg resp");
    let upload = pending_reg
        .finish(PASSWORD, &reg_resp, &id_key)
        .expect("client reg finish");
    let record = server
        .finish_registration(&upload)
        .expect("server reg finish");

    // Wrong password for existing account.
    let (req_bad_pw, client_bad_pw) = client_login_start(b"wrong password").expect("start");
    let (resp_bad_pw, _) = server
        .login_response(&alice, Some(&record), &req_bad_pw)
        .expect("server resp");
    assert_eq!(
        client_bad_pw
            .finish(b"wrong password", &resp_bad_pw)
            .unwrap_err(),
        OpaqueError::Protocol
    );

    // Unknown account (record = None) fails with the same Protocol error.
    let (req_unknown, client_unknown) = client_login_start(PASSWORD).expect("start");
    let (resp_unknown, _) = server
        .login_response(&bob, None, &req_unknown)
        .expect("fake server resp");
    assert_eq!(
        client_unknown.finish(PASSWORD, &resp_unknown).unwrap_err(),
        OpaqueError::Protocol
    );
}

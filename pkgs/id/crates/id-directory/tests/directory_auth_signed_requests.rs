#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory_auth::{
    Caller, ReplayGuard, SIGNED_WINDOW_MS, sign_request, signed_message, verify_signed,
};

#[test]
fn sign_and_verify_signed_request_lifecycle() {
    let key = SigningKey::from_bytes(&[90u8; 32]);
    let expected_hex = hex_encode(&key.verifying_key().to_bytes());
    let at = 1_000_000;
    let body = br#"{"op":"ping"}"#;

    let msg = signed_message("POST", "/v1/dir", at, "req-01", body);
    assert!(msg.contains("POST"));
    assert!(msg.contains("/v1/dir"));

    let signed = sign_request(&key, "POST", "/v1/dir", body, at, "req-01").unwrap();
    let mut replays = ReplayGuard::default();

    // Tampered body fails without consuming? Check valid verify first on a fresh guard.
    let mut replays_bad = ReplayGuard::default();
    assert!(verify_signed(&mut replays_bad, &signed, "POST", "/v1/dir", b"other", at).is_err());
    assert!(
        verify_signed(
            &mut replays_bad,
            &signed,
            "POST",
            "/v1/dir",
            body,
            at + SIGNED_WINDOW_MS + 1,
        )
        .is_err()
    );

    let verified = verify_signed(&mut replays, &signed, "POST", "/v1/dir", body, at + 100).unwrap();
    assert_eq!(verified, expected_hex);

    // Replay of the exact same signed request is rejected.
    assert!(verify_signed(&mut replays, &signed, "POST", "/v1/dir", body, at + 101).is_err());
}

#[test]
fn sign_request_rejects_bad_nonce_and_caller_from_secret() {
    let key = SigningKey::from_bytes(&[91u8; 32]);
    assert!(sign_request(&key, "GET", "/", b"", 10, "").is_err());
    assert!(sign_request(&key, "GET", "/", b"", 10, "bad space").is_err());

    let caller = Caller::from_secret("my-cred");
    assert!(!caller.admin);
    assert_eq!(caller.credential.as_deref(), Some("my-cred"));
}

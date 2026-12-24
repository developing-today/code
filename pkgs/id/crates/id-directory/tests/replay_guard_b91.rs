#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_directory::directory_auth::{
    ReplayGuard, SIGNED_WINDOW_MS, sign_request, signed_message, verify_signed,
};

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn replay_guard_enforces_boot_quiet_window_and_rejects_replays() {
    let mut guard = ReplayGuard::after_boot(1_000, Duration::from_secs(5));
    assert!(guard.accept("k1", "n1", 2_000, 2_000).is_err());
    assert!(guard.accept("k1", "n1", 6_000, 6_000).is_ok());
    assert!(guard.accept("k1", "n1", 6_000, 6_001).is_err());
    assert!(guard.accept("k1", "n2", 6_000, 6_001).is_ok());
}

#[test]
fn sign_request_and_verify_signed_succeed_once_then_refuse_replay() {
    let key = test_key(7);
    let now = 10_000_000_u64;
    let body = br#"{"hello":"world"}"#;
    let signed = sign_request(&key, "POST", "/api/v1/test", body, now, "nonce-1").expect("sign");
    let mut guard = ReplayGuard::default();

    let verified_key = verify_signed(&mut guard, &signed, "POST", "/api/v1/test", body, now + 100)
        .expect("first verify succeeds");
    assert_eq!(verified_key, signed.key);

    assert!(verify_signed(&mut guard, &signed, "POST", "/api/v1/test", body, now + 200).is_err());
}

#[test]
fn verify_signed_rejects_expired_window_and_body_tampering() {
    let key = test_key(9);
    let now = 20_000_000_u64;
    let signed =
        sign_request(&key, "GET", "/items", b"orig", now, "nonce-2").expect("sign request");
    let mut guard = ReplayGuard::default();

    assert!(
        verify_signed(
            &mut guard,
            &signed,
            "GET",
            "/items",
            b"orig",
            now + SIGNED_WINDOW_MS + 1
        )
        .is_err()
    );
    assert!(verify_signed(&mut guard, &signed, "GET", "/items", b"tampered", now).is_err());

    let msg_a = signed_message("GET", "/items", now, "n", b"a");
    let msg_b = signed_message("GET", "/items", now, "n", b"b");
    assert_ne!(msg_a, msg_b);
}

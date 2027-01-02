//! Contract tests for `id_android_remote::file_read` (Refs #32203).
//!
//! Exercises `path_names` traversal, absolute, backslash, NUL, and depth
//! validation, plus the `FileReadProvider` state machine across not-granted,
//! allowed, busy, deadline expiry, size-cap refusal, refusal-code
//! normalization, and revocation/cancel transitions without unwrap/expect/panic.

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use serde_json::{Value, json};

fn make_request(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": {"path": path},
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_dot_and_empty_segments_and_rejects_unsafe_paths() {
    assert_eq!(
        path_names("docs/./notes//readme.md"),
        Ok(vec![
            "docs".to_owned(),
            "notes".to_owned(),
            "readme.md".to_owned()
        ])
    );

    for bad in ["", "/", "/etc/passwd", "a/../b", "..", ".", "a\\b", "a\0b"] {
        assert_eq!(
            path_names(bad),
            Err(REFUSAL_INVALID_PATH),
            "expected reject for {bad:?}"
        );
    }

    let max_ok = vec!["seg"; MAX_PATH_NAMES].join("/");
    assert_eq!(path_names(&max_ok).map(|v| v.len()), Ok(MAX_PATH_NAMES));

    let too_deep = vec!["seg"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn provider_enforces_grant_revoke_malformed_and_zero_deadline_gates() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider or empty nonce is refused before grant check.
    let bad_provider = json!({
        "type": "provider_request",
        "nonce": "n1",
        "provider": "client.other",
        "args": {"path": "a.txt"},
        "deadline_ms": 1000,
    });
    assert_eq!(
        provider.request(&bad_provider, 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n1",
            "ok": false,
            "error": REFUSAL_MALFORMED
        }))
    );

    // Zero deadline fails as expired immediately.
    assert_eq!(
        provider.request(&make_request("n2", "a.txt", 0), 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n2",
            "ok": false,
            "error": REFUSAL_EXPIRED
        }))
    );

    // Before first grant, refusal code is provider_not_granted.
    assert_eq!(
        provider.request(&make_request("n3", "a.txt", 5000), 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n3",
            "ok": false,
            "error": REFUSAL_NOT_GRANTED
        }))
    );

    // After granting then revoking, refusal code switches to provider_revoked.
    provider.set_allowed(true);
    assert!(provider.allowed());
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(
        provider.request(&make_request("n4", "a.txt", 5000), 200),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n4",
            "ok": false,
            "error": REFUSAL_REVOKED
        }))
    );
}

#[test]
fn provider_handles_busy_hex_completion_size_cap_refusal_normalization_and_expiry()
-> Result<(), String> {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Open a read and verify FileReadAsk::path() plus busy refusal on concurrent request.
    let step = provider.request(&make_request("r1", "dir/hello.bin", 1000), 500);
    match step {
        FileReadStep::Read(ask) => {
            assert_eq!(ask.nonce, "r1");
            assert_eq!(ask.path(), "dir/hello.bin");
        }
        FileReadStep::Reply(r) => return Err(format!("expected Read, got Reply: {r}")),
    }

    assert_eq!(
        provider.request(&make_request("r2", "dir/other.bin", 1000), 600),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "r2",
            "ok": false,
            "error": REFUSAL_BUSY
        }))
    );

    // Wrong nonce completes nothing; right nonce hex-encodes bytes.
    assert_eq!(provider.complete("wrong", Ok(vec![0xde, 0xad]), 700), None);
    assert_eq!(
        provider.complete("r1", Ok(vec![0x0a, 0xff]), 700),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r1",
            "ok": true,
            "result_hex": "0aff"
        }))
    );

    // Oversize completion is refused with REFUSAL_TOO_LARGE.
    let _ = provider.request(&make_request("r3", "big.bin", 1000), 800);
    assert_eq!(
        provider.complete("r3", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 900),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r3",
            "ok": false,
            "error": REFUSAL_TOO_LARGE
        }))
    );

    // Known app refusal passes through; unknown app refusal normalizes to REFUSAL_IO.
    let _ = provider.request(&make_request("r4", "missing.txt", 1000), 1000);
    assert_eq!(
        provider.complete("r4", Err(REFUSAL_NOT_FOUND.to_owned()), 1100),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r4",
            "ok": false,
            "error": REFUSAL_NOT_FOUND
        }))
    );

    let _ = provider.request(&make_request("r5", "dir", 1000), 1200);
    assert_eq!(
        provider.complete("r5", Err(REFUSAL_NOT_A_FILE.to_owned()), 1300),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r5",
            "ok": false,
            "error": REFUSAL_NOT_A_FILE
        }))
    );

    let _ = provider.request(&make_request("r6", "weird.txt", 1000), 1400);
    assert_eq!(
        provider.complete("r6", Err("custom_unmapped_error".to_owned()), 1500),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r6",
            "ok": false,
            "error": REFUSAL_IO
        }))
    );

    // Expiry triggers strictly after deadline_at_ms; cancel_open emits REFUSAL_REVOKED.
    let _ = provider.request(&make_request("r7", "slow.txt", 500), 2000);
    assert_eq!(provider.expire(2500), None);
    assert_eq!(
        provider.expire(2501),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r7",
            "ok": false,
            "error": REFUSAL_EXPIRED
        }))
    );

    let _ = provider.request(&make_request("r8", "cancel.txt", 500), 3000);
    assert_eq!(
        provider.cancel_open(),
        Some(json!({
            "type": "provider_reply",
            "nonce": "r8",
            "ok": false,
            "error": REFUSAL_REVOKED
        }))
    );
    Ok(())
}

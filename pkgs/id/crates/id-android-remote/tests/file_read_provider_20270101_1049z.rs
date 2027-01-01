//! Additive integration tests for `id_android_remote::file_read` (#32203),
//! Refs #1831.

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use serde_json::{Value, json};

fn req(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "deadline_ms": deadline_ms,
        "args": { "path": path },
    })
}

#[test]
fn path_names_enforces_sandbox_and_depth_bounds() {
    assert_eq!(
        path_names("notes/./daily//today.md"),
        Ok(vec![
            "notes".to_owned(),
            "daily".to_owned(),
            "today.md".to_owned()
        ])
    );

    let max_depth = vec!["d"; MAX_PATH_NAMES].join("/");
    assert_eq!(path_names(&max_depth).map(|v| v.len()), Ok(MAX_PATH_NAMES));

    let over_depth = vec!["d"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&over_depth), Err(REFUSAL_INVALID_PATH));

    for bad in [
        "",
        ".",
        "./.",
        "/",
        "/etc/passwd",
        "../secret",
        "a/../b",
        "a\\b",
        "a\0b",
    ] {
        assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH));
    }
}

#[test]
fn file_read_provider_enforces_grant_busy_expiry_and_payload_limits() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed / wrong provider / zero deadline fail before grant checks.
    assert_eq!(
        provider.request(
            &json!({"nonce": "", "provider": CLIENT_FILE_READ, "deadline_ms": 500}),
            100
        ),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "", "ok": false, "error": REFUSAL_MALFORMED})
        )
    );
    assert_eq!(
        provider.request(&req("n-zero", "a.txt", 0), 100),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "n-zero", "ok": false, "error": REFUSAL_EXPIRED})
        )
    );

    // Before grant -> REFUSAL_NOT_GRANTED.
    assert_eq!(
        provider.request(&req("n1", "a.txt", 500), 100),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "n1", "ok": false, "error": REFUSAL_NOT_GRANTED})
        )
    );

    provider.set_allowed(true);
    assert!(provider.allowed());

    // Invalid path stays refused without occupying the open slot.
    assert_eq!(
        provider.request(&req("n-bad", "../escape", 500), 100),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "n-bad", "ok": false, "error": REFUSAL_INVALID_PATH})
        )
    );

    // Valid read opens the single slot; concurrent request gets REFUSAL_BUSY.
    match provider.request(&req("n2", "docs/readme.md", 500), 100) {
        FileReadStep::Read(ask) => {
            assert_eq!(ask.nonce, "n2");
            assert_eq!(ask.path(), "docs/readme.md");
        }
        FileReadStep::Reply(other) => {
            assert_eq!(other, json!("expected Read step"));
        }
    }
    assert_eq!(
        provider.request(&req("n3", "other.txt", 500), 150),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "n3", "ok": false, "error": REFUSAL_BUSY})
        )
    );

    // Complete with valid bytes hex-encodes reply.
    let ok_reply = provider.complete("n2", Ok(vec![0x0A, 0xFF]), 200);
    assert_eq!(
        ok_reply,
        Some(json!({"type": "provider_reply", "nonce": "n2", "ok": true, "result_hex": "0aff"}))
    );

    // Oversized file is refused with REFUSAL_TOO_LARGE.
    let _ = provider.request(&req("n4", "big.bin", 500), 300);
    let too_large = provider.complete("n4", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 350);
    assert_eq!(
        too_large,
        Some(
            json!({"type": "provider_reply", "nonce": "n4", "ok": false, "error": REFUSAL_TOO_LARGE})
        )
    );

    // Known app refusal passes through; unknown refusal normalizes to REFUSAL_IO.
    let _ = provider.request(&req("n5", "missing.txt", 500), 400);
    assert_eq!(
        provider.complete("n5", Err(REFUSAL_NOT_FOUND.to_owned()), 410),
        Some(
            json!({"type": "provider_reply", "nonce": "n5", "ok": false, "error": REFUSAL_NOT_FOUND})
        )
    );
    let _ = provider.request(&req("n6", "dir", 500), 420);
    assert_eq!(
        provider.complete("n6", Err(REFUSAL_NOT_A_FILE.to_owned()), 430),
        Some(
            json!({"type": "provider_reply", "nonce": "n6", "ok": false, "error": REFUSAL_NOT_A_FILE})
        )
    );
    let _ = provider.request(&req("n7", "weird", 500), 440);
    assert_eq!(
        provider.complete("n7", Err("unexpected_error".to_owned()), 450),
        Some(json!({"type": "provider_reply", "nonce": "n7", "ok": false, "error": REFUSAL_IO}))
    );

    // Expiry reply fires strictly after deadline_at_ms.
    let _ = provider.request(&req("n8", "slow.txt", 100), 500);
    assert_eq!(provider.expire(600), None);
    assert_eq!(
        provider.expire(601),
        Some(
            json!({"type": "provider_reply", "nonce": "n8", "ok": false, "error": REFUSAL_EXPIRED})
        )
    );

    // Revoking cancels open read and turns subsequent requests into REFUSAL_REVOKED.
    let _ = provider.request(&req("n9", "open.txt", 500), 700);
    provider.set_allowed(false);
    assert_eq!(provider.complete("n9", Ok(vec![1]), 710), None);
    assert_eq!(
        provider.cancel_open(),
        Some(
            json!({"type": "provider_reply", "nonce": "n9", "ok": false, "error": REFUSAL_REVOKED})
        )
    );
    assert_eq!(
        provider.request(&req("n10", "after.txt", 500), 720),
        FileReadStep::Reply(
            json!({"type": "provider_reply", "nonce": "n10", "ok": false, "error": REFUSAL_REVOKED})
        )
    );
}

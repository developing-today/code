//! Integration tests for `id_android_remote::file_read` (#32203).

use serde_json::{Value, json};

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES,
    MAX_PATH_NAMES, REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO,
    REFUSAL_MALFORMED, REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED,
    REFUSAL_TOO_LARGE, path_names,
};

fn req(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": {"path": path},
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_relative_segments_and_blocks_escapes() {
    assert_eq!(MAX_PATH_NAMES, 32);
    assert_eq!(
        path_names("./sub//./notes/today.md"),
        Ok(vec![
            "sub".to_owned(),
            "notes".to_owned(),
            "today.md".to_owned(),
        ])
    );

    let max_depth = vec!["d"; MAX_PATH_NAMES].join("/");
    assert_eq!(path_names(&max_depth).map(|v| v.len()), Ok(MAX_PATH_NAMES));

    let too_deep = vec!["d"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));

    for bad in [
        "",
        ".",
        "./",
        "/",
        "/abs/file",
        "..",
        "a/../b",
        "a\\b",
        "a\0b",
    ] {
        assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH));
    }
}

#[test]
fn provider_grant_revoke_cancel_and_regrant_lifecycle() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());
    assert_eq!(provider.cancel_open(), None);

    // Ungranted refuses with REFUSAL_NOT_GRANTED.
    assert_eq!(
        provider.request(&req("n1", "a.txt", 1_000), 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n1",
            "ok": false,
            "error": REFUSAL_NOT_GRANTED,
        }))
    );

    // Granting allows one open read; revoking + cancel_open emits REFUSAL_REVOKED.
    provider.set_allowed(true);
    assert!(provider.allowed());
    assert_eq!(
        provider.request(&req("n2", "docs/spec.md", 1_000), 100),
        FileReadStep::Read(FileReadAsk {
            nonce: "n2".to_owned(),
            names: vec!["docs".to_owned(), "spec.md".to_owned()],
        })
    );

    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(
        provider.cancel_open(),
        Some(json!({
            "type": "provider_reply",
            "nonce": "n2",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );
    assert_eq!(
        provider.request(&req("n3", "a.txt", 1_000), 200),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n3",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );

    // Re-granting clears revoked state and accepts a fresh read.
    provider.set_allowed(true);
    assert_eq!(
        provider.request(&req("n4", "ok.txt", 1_000), 300),
        FileReadStep::Read(FileReadAsk {
            nonce: "n4".to_owned(),
            names: vec!["ok.txt".to_owned()],
        })
    );
}

#[test]
fn provider_complete_deadline_size_cap_and_refusal_code_normalization() {
    assert_eq!(MAX_FILE_READ_BYTES, 32_768);
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Wrong provider name -> REFUSAL_MALFORMED.
    let wrong_provider = json!({
        "type": "provider_request",
        "nonce": "m1",
        "provider": "client.notify",
        "args": {"path": "a.txt"},
        "deadline_ms": 500,
    });
    assert_eq!(
        provider.request(&wrong_provider, 0),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "m1",
            "ok": false,
            "error": REFUSAL_MALFORMED,
        }))
    );

    // Exact deadline_at_ms succeeds; mismatched nonce returns None without dropping open read.
    assert!(matches!(
        provider.request(&req("d1", "exact.bin", 500), 1_000),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.request(&req("busy", "other.bin", 500), 1_000),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "busy",
            "ok": false,
            "error": REFUSAL_BUSY,
        }))
    );
    assert_eq!(
        provider.complete("wrong-nonce", Ok(vec![0xAB]), 1_200),
        None
    );
    assert_eq!(provider.expire(1_500), None);
    assert_eq!(
        provider.complete("d1", Ok(vec![0x00, 0x0A, 0xFF]), 1_500),
        Some(json!({
            "type": "provider_reply",
            "nonce": "d1",
            "ok": true,
            "result_hex": "000aff",
        }))
    );

    // Exact MAX_FILE_READ_BYTES succeeds; MAX_FILE_READ_BYTES + 1 returns REFUSAL_TOO_LARGE.
    assert!(matches!(
        provider.request(&req("sz1", "max.bin", 500), 2_000),
        FileReadStep::Read(_)
    ));
    let exact_reply = provider.complete("sz1", Ok(vec![0x5A; MAX_FILE_READ_BYTES]), 2_100);
    assert!(exact_reply.is_some());
    if let Some(reply) = exact_reply {
        assert_eq!(reply["ok"], true);
        assert_eq!(
            reply["result_hex"].as_str().map(str::len),
            Some(MAX_FILE_READ_BYTES * 2)
        );
    }

    assert!(matches!(
        provider.request(&req("sz2", "over.bin", 500), 3_000),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("sz2", Ok(vec![0x5A; MAX_FILE_READ_BYTES + 1]), 3_100),
        Some(json!({
            "type": "provider_reply",
            "nonce": "sz2",
            "ok": false,
            "error": REFUSAL_TOO_LARGE,
        }))
    );

    // Late completion past deadline returns REFUSAL_EXPIRED.
    assert!(matches!(
        provider.request(&req("late", "slow.bin", 100), 4_000),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("late", Ok(b"ok".to_vec()), 4_101),
        Some(json!({
            "type": "provider_reply",
            "nonce": "late",
            "ok": false,
            "error": REFUSAL_EXPIRED,
        }))
    );

    // Known app refusal codes pass through; unknown app errors map to REFUSAL_IO.
    for code in [
        REFUSAL_NOT_FOUND,
        REFUSAL_NOT_A_FILE,
        REFUSAL_IO,
        REFUSAL_TOO_LARGE,
    ] {
        assert!(matches!(
            provider.request(&req(code, "x", 500), 5_000),
            FileReadStep::Read(_)
        ));
        assert_eq!(
            provider.complete(code, Err(code.to_owned()), 5_010),
            Some(json!({
                "type": "provider_reply",
                "nonce": code,
                "ok": false,
                "error": code,
            }))
        );
    }

    assert!(matches!(
        provider.request(&req("unk", "x", 500), 6_000),
        FileReadStep::Read(_)
    ));
    assert_eq!(
        provider.complete("unk", Err("unexpected_saf_exception".to_owned()), 6_010),
        Some(json!({
            "type": "provider_reply",
            "nonce": "unk",
            "ok": false,
            "error": REFUSAL_IO,
        }))
    );
}

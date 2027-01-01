//! Additive contract tests for `id_android_remote::file_read` (Refs #32203).

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES,
    MAX_PATH_NAMES, REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO,
    REFUSAL_MALFORMED, REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED,
    REFUSAL_TOO_LARGE, path_names,
};
use serde_json::{Value, json};

fn make_req(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": {"path": path},
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_valid_paths_and_rejects_escapes() {
    assert_eq!(
        path_names("docs/./sub//readme.md"),
        Ok(vec![
            "docs".to_owned(),
            "sub".to_owned(),
            "readme.md".to_owned()
        ])
    );

    for bad in [
        "",
        ".",
        "/",
        "/etc/hosts",
        "../secret",
        "a/../b",
        "a\\b",
        "a\0b",
    ] {
        assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH));
    }

    let exact_depth = vec!["dir"; MAX_PATH_NAMES].join("/");
    assert_eq!(
        path_names(&exact_depth).map(|v| v.len()),
        Ok(MAX_PATH_NAMES)
    );

    let too_deep = vec!["dir"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn provider_enforces_grant_revoke_busy_and_malformed_guards() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider name or missing nonce fails before grant check.
    let bad_provider = json!({
        "type": "provider_request",
        "nonce": "n0",
        "provider": "client.other",
        "args": {"path": "a.txt"},
        "deadline_ms": 1000,
    });
    assert_eq!(
        provider.request(&bad_provider, 0),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n0",
            "ok": false,
            "error": REFUSAL_MALFORMED,
        }))
    );

    // Zero deadline is immediately expired.
    assert_eq!(
        provider.request(&make_req("n-zero", "a.txt", 0), 0),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n-zero",
            "ok": false,
            "error": REFUSAL_EXPIRED,
        }))
    );

    // Ungranted session refuses with REFUSAL_NOT_GRANTED.
    assert_eq!(
        provider.request(&make_req("n1", "a.txt", 5000), 10),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n1",
            "ok": false,
            "error": REFUSAL_NOT_GRANTED,
        }))
    );

    // Granting allows one open read; second concurrent read is refused as busy.
    provider.set_allowed(true);
    assert!(provider.allowed());
    assert_eq!(
        provider.request(&make_req("n2", "sub/a.txt", 5000), 100),
        FileReadStep::Read(FileReadAsk {
            nonce: "n2".to_owned(),
            names: vec!["sub".to_owned(), "a.txt".to_owned()],
        })
    );
    assert_eq!(
        provider.request(&make_req("n3", "b.txt", 5000), 150),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n3",
            "ok": false,
            "error": REFUSAL_BUSY,
        }))
    );

    // Revoking via cancel_open + set_allowed(false) refuses future requests as revoked.
    assert_eq!(
        provider.cancel_open(),
        Some(json!({
            "type": "provider_reply",
            "nonce": "n2",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );
    provider.set_allowed(false);
    assert_eq!(
        provider.request(&make_req("n4", "a.txt", 5000), 200),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n4",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );
}

#[test]
fn provider_complete_hex_encodes_bounds_bytes_maps_errors_and_expires() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Successful read returns lowercase hex.
    let step = provider.request(&make_req("ok1", "note.txt", 1000), 0);
    assert!(matches!(step, FileReadStep::Read(ask) if ask.path() == "note.txt"));
    assert_eq!(
        provider.complete("ok1", Ok(b"\x00\xab\xff".to_vec()), 500),
        Some(json!({
            "type": "provider_reply",
            "nonce": "ok1",
            "ok": true,
            "result_hex": "00abff",
        }))
    );

    // Oversize payload is refused whole with REFUSAL_TOO_LARGE.
    let _ = provider.request(&make_req("big", "big.bin", 1000), 600);
    assert_eq!(
        provider.complete("big", Ok(vec![0u8; MAX_FILE_READ_BYTES + 1]), 700),
        Some(json!({
            "type": "provider_reply",
            "nonce": "big",
            "ok": false,
            "error": REFUSAL_TOO_LARGE,
        }))
    );

    // Known app refusal codes pass through; unknown app errors collapse to REFUSAL_IO.
    for (app_err, expected) in [
        (REFUSAL_NOT_FOUND, REFUSAL_NOT_FOUND),
        (REFUSAL_NOT_A_FILE, REFUSAL_NOT_A_FILE),
        ("unexpected_android_exception", REFUSAL_IO),
    ] {
        let _ = provider.request(&make_req("err-n", "x.txt", 1000), 1000);
        assert_eq!(
            provider.complete("err-n", Err(app_err.to_owned()), 1100),
            Some(json!({
                "type": "provider_reply",
                "nonce": "err-n",
                "ok": false,
                "error": expected,
            }))
        );
    }

    // Expire emits timeout only once past deadline_at_ms.
    let _ = provider.request(&make_req("slow", "slow.txt", 500), 2000);
    assert_eq!(provider.expire(2500), None);
    assert_eq!(
        provider.expire(2501),
        Some(json!({
            "type": "provider_reply",
            "nonce": "slow",
            "ok": false,
            "error": REFUSAL_EXPIRED,
        }))
    );
    assert_eq!(provider.expire(2600), None);
}

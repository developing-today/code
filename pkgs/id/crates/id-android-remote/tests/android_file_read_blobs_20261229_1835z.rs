//! Contract tests for Android remote `client.file.read` provider
//! (`file_read`) and private world blob uploads (`blobs`)
//! (`#32203`, `#32029`, `#1831`).

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES,
    MAX_PATH_NAMES, REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO,
    REFUSAL_MALFORMED, REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED,
    REFUSAL_REVOKED, REFUSAL_TOO_LARGE, path_names,
};
use serde_json::{Value, json};

fn file_request(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": { "path": path },
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_relative_segments_and_rejects_escapes() -> Result<(), String> {
    let normalized = path_names("./docs//sub/./readme.md")
        .map_err(|code| format!("valid relative path rejected: {code}"))?;
    assert_eq!(normalized, vec!["docs", "sub", "readme.md"]);

    let exact_depth = vec!["d"; MAX_PATH_NAMES].join("/");
    let parsed_depth = path_names(&exact_depth)
        .map_err(|code| format!("exact MAX_PATH_NAMES rejected: {code}"))?;
    assert_eq!(parsed_depth.len(), MAX_PATH_NAMES);

    let too_deep = vec!["d"; MAX_PATH_NAMES + 1].join("/");
    for bad in [
        "",
        ".",
        "./.",
        "/",
        "/abs/path",
        "../escape",
        "a/../b",
        "dir\\file",
        "null\0byte",
        too_deep.as_str(),
    ] {
        assert_eq!(
            path_names(bad),
            Err(REFUSAL_INVALID_PATH),
            "expected REFUSAL_INVALID_PATH for {bad:?}"
        );
    }
    Ok(())
}

#[test]
fn file_read_provider_enforces_grant_revoke_cancel_and_concurrency() -> Result<(), String> {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());
    assert_eq!(provider.cancel_open(), None);

    // Before grant -> REFUSAL_NOT_GRANTED.
    assert_eq!(
        provider.request(&file_request("n1", "notes/a.txt", 2_000), 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n1",
            "ok": false,
            "error": REFUSAL_NOT_GRANTED,
        }))
    );

    // Wrong provider name -> REFUSAL_MALFORMED.
    let wrong_provider = json!({
        "type": "provider_request",
        "nonce": "n-bad",
        "provider": "client.notify",
        "args": { "path": "a.txt" },
        "deadline_ms": 2_000,
    });
    assert_eq!(
        provider.request(&wrong_provider, 100),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n-bad",
            "ok": false,
            "error": REFUSAL_MALFORMED,
        }))
    );

    // Grant access and open one read.
    provider.set_allowed(true);
    assert!(provider.allowed());
    let step = provider.request(&file_request("n2", "notes/a.txt", 2_000), 100);
    assert_eq!(
        step,
        FileReadStep::Read(FileReadAsk {
            nonce: "n2".to_owned(),
            names: vec!["notes".to_owned(), "a.txt".to_owned()],
        })
    );
    if let FileReadStep::Read(ask) = step {
        assert_eq!(ask.path(), "notes/a.txt");
    }

    // Second concurrent read -> REFUSAL_BUSY.
    assert_eq!(
        provider.request(&file_request("n3", "notes/b.txt", 2_000), 150),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n3",
            "ok": false,
            "error": REFUSAL_BUSY,
        }))
    );

    // Cancel open read emits REFUSAL_REVOKED and frees slot.
    assert_eq!(
        provider.cancel_open(),
        Some(json!({
            "type": "provider_reply",
            "nonce": "n2",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );

    // Revoking makes future requests return REFUSAL_REVOKED.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(
        provider.request(&file_request("n4", "notes/a.txt", 2_000), 200),
        FileReadStep::Reply(json!({
            "type": "provider_reply",
            "nonce": "n4",
            "ok": false,
            "error": REFUSAL_REVOKED,
        }))
    );
    Ok(())
}

#[test]
fn file_read_provider_enforces_deadline_size_cap_and_app_refusal_whitelist() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Exact MAX_FILE_READ_BYTES succeeds; +1 byte returns REFUSAL_TOO_LARGE.
    let _ = provider.request(&file_request("ok-cap", "cap.bin", 1_000), 0);
    let exact_reply = provider.complete("ok-cap", Ok(vec![0xAB; MAX_FILE_READ_BYTES]), 1_000);
    assert!(exact_reply.as_ref().is_some_and(|v| v["ok"] == true));

    let _ = provider.request(&file_request("over-cap", "big.bin", 1_000), 0);
    assert_eq!(
        provider.complete("over-cap", Ok(vec![0xAB; MAX_FILE_READ_BYTES + 1]), 500),
        Some(json!({
            "type": "provider_reply",
            "nonce": "over-cap",
            "ok": false,
            "error": REFUSAL_TOO_LARGE,
        }))
    );

    // Completing after deadline returns REFUSAL_EXPIRED.
    let _ = provider.request(&file_request("late", "slow.bin", 500), 100);
    assert_eq!(
        provider.complete("late", Ok(b"late".to_vec()), 601),
        Some(json!({
            "type": "provider_reply",
            "nonce": "late",
            "ok": false,
            "error": REFUSAL_EXPIRED,
        }))
    );

    // Known app refusal passes through; unknown error string maps to REFUSAL_IO.
    for (err_code, expected) in [
        (REFUSAL_NOT_FOUND, REFUSAL_NOT_FOUND),
        (REFUSAL_NOT_A_FILE, REFUSAL_NOT_A_FILE),
        ("unlisted_error", REFUSAL_IO),
    ] {
        let _ = provider.request(&file_request("err-case", "x.txt", 1_000), 0);
        assert_eq!(
            provider.complete("err-case", Err(err_code.to_owned()), 10),
            Some(json!({
                "type": "provider_reply",
                "nonce": "err-case",
                "ok": false,
                "error": expected,
            }))
        );
    }
}

#[test]
fn blobs_put_frame_and_receipt_enforce_size_bounds_and_hash_stability() -> Result<(), String> {
    assert_eq!(MAX_BLOB_BYTES, 4096);
    assert_eq!(blob_hash(b"roc"), blob_hash(b"roc"));
    assert_ne!(blob_hash(b"roc"), blob_hash(b"id"));
    assert_eq!(blob_hash(b"roc").len(), 64);

    let frame = blob_put_frame(b"roc")
        .map_err(|err| format!("valid blob_put_frame failed: {err}"))?;
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], blob_hash(b"roc"));
    assert_eq!(frame["data_base64"], "cm9j");

    assert!(blob_put_frame(b"").is_err());
    assert!(blob_put_frame(&vec![0x55; MAX_BLOB_BYTES]).is_ok());
    assert!(blob_put_frame(&vec![0x55; MAX_BLOB_BYTES + 1]).is_err());

    let receipt = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": blob_hash(b"roc"),
        "size": 3_u64,
    }))
    .map_err(|err| format!("valid blob_receipt failed: {err}"))?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(b"roc"),
            size: 3,
        }
    );
    assert!(blob_receipt(&json!({ "type": "blob_stored", "hash": "ab" })).is_err());
    assert!(blob_receipt(&json!({ "type": "blob_stored", "size": 3 })).is_err());
    assert!(blob_receipt(&json!({ "type": "view", "hash": "ab", "size": 3 })).is_err());
    Ok(())
}

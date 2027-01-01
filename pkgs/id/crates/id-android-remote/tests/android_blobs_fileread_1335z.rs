//! Integration tests for `id-android-remote` `blobs` and `file_read`
//! shell-contract bounds and refusal state transitions (`Refs #1831`, `Refs #32029`).

use std::error::Error;

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_MALFORMED, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED,
    path_names,
};
use serde_json::json;

#[test]
fn blob_put_frame_and_receipt_enforce_size_and_schema_bounds() -> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_BLOB_BYTES, 4096);
    assert!(blob_put_frame(b"").is_err());
    assert!(blob_put_frame(&[0x55_u8; MAX_BLOB_BYTES + 1]).is_err());

    let exact_cap = vec![0x2a_u8; MAX_BLOB_BYTES];
    let cap_frame = blob_put_frame(&exact_cap)?;
    assert_eq!(cap_frame["type"], "blob_put");
    assert_eq!(cap_frame["hash"], blob_hash(&exact_cap));

    let small = blob_put_frame(b"android-id")?;
    assert_eq!(small["hash"], blob_hash(b"android-id"));
    assert_eq!(small["data_base64"], "YW5kcm9pZC1pZA==");

    let receipt = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": blob_hash(b"android-id"),
        "size": 10_u64,
    }))?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(b"android-id"),
            size: 10,
        }
    );

    assert!(blob_receipt(&json!({"type": "view"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 10})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    Ok(())
}

#[test]
fn path_names_normalizes_relative_segments_and_rejects_traversal() {
    assert_eq!(MAX_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_PATH_NAMES, 32);

    assert_eq!(
        path_names("notes/./2026//todo.md"),
        Ok(vec![
            String::from("notes"),
            String::from("2026"),
            String::from("todo.md"),
        ])
    );

    for invalid in [
        "",
        ".",
        "/",
        "/etc/passwd",
        "a/../b",
        "dir\\file.txt",
        "bad\0name",
    ] {
        assert_eq!(path_names(invalid), Err(REFUSAL_INVALID_PATH));
    }

    let too_deep = vec!["seg"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn file_read_provider_enforces_grant_revocation_and_malformed_refusals() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider name or empty nonce refused before grant checks.
    let malformed = provider.request(
        &json!({
            "nonce": "",
            "provider": CLIENT_FILE_READ,
            "deadline_ms": 500_u64,
        }),
        1_000,
    );
    assert!(matches!(
        malformed,
        FileReadStep::Reply(ref v) if v["error"] == REFUSAL_MALFORMED
    ));

    // Zero deadline budget rejected as expired.
    let expired = provider.request(
        &json!({
            "nonce": "n-1",
            "provider": CLIENT_FILE_READ,
            "deadline_ms": 0_u64,
        }),
        1_000,
    );
    assert!(matches!(
        expired,
        FileReadStep::Reply(ref v) if v["error"] == REFUSAL_EXPIRED
    ));

    // Un-granted provider returns REFUSAL_NOT_GRANTED.
    let not_granted = provider.request(
        &json!({
            "nonce": "n-2",
            "provider": CLIENT_FILE_READ,
            "deadline_ms": 500_u64,
            "path": "notes/readme.md",
        }),
        1_000,
    );
    assert!(matches!(
        not_granted,
        FileReadStep::Reply(ref v) if v["error"] == REFUSAL_NOT_GRANTED
    ));

    // Granting then revoking transitions refusal code to REFUSAL_REVOKED.
    provider.set_allowed(true);
    assert!(provider.allowed());
    provider.set_allowed(false);
    assert!(!provider.allowed());

    let revoked = provider.request(
        &json!({
            "nonce": "n-3",
            "provider": CLIENT_FILE_READ,
            "deadline_ms": 500_u64,
            "path": "notes/readme.md",
        }),
        1_100,
    );
    assert!(matches!(
        revoked,
        FileReadStep::Reply(ref v) if v["error"] == REFUSAL_REVOKED
    ));
}

//! Integration tests for Android remote `blobs` and `file_read` contracts.
//!
//! Covers small blob hashing, `blob_put` framing, receipt validation,
//! non-fatal session refusal routing, relative path normalization, and
//! the `client.file.read` provider grant/revoke/expiry state machine.

use anyhow::{Result, bail};
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use id_android_remote::{RemoteInputRefusal, RemoteSessionUpdate, parse_session_update};
use serde_json::{Value, json};

fn file_read_request(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": { "path": path },
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn blob_put_frame_enforces_size_bounds_and_matches_receipt_contract() -> Result<()> {
    assert!(blob_put_frame(&[]).is_err());

    let max_bytes = vec![0x5a_u8; MAX_BLOB_BYTES];
    let frame = blob_put_frame(&max_bytes)?;
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], blob_hash(&max_bytes));
    assert!(frame["data_base64"].as_str().is_some_and(|s| !s.is_empty()));

    let oversize = vec![0x5a_u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&oversize).is_err());

    let expected_hash = blob_hash(b"hello android blob");
    let receipt_frame = json!({
        "type": "blob_stored",
        "hash": expected_hash,
        "size": 18,
    });
    let receipt = blob_receipt(&receipt_frame)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: expected_hash,
            size: 18,
        }
    );

    // The receipt reader does not validate the hash's shape: the host
    // checks the claimed hash against the bytes (see blobs.rs and its
    // unit test using hash "ab"), so a short host hash reads back as-is.
    let short_hash = json!({
        "type": "blob_stored",
        "hash": "deadbeef",
        "size": 4,
    });
    assert_eq!(
        blob_receipt(&short_hash)?,
        BlobReceipt {
            hash: "deadbeef".to_owned(),
            size: 4,
        }
    );
    // What the contract does refuse: a missing hash or a missing size.
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 4})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "deadbeef"})).is_err());
    Ok(())
}

#[test]
fn session_update_routes_blob_receipts_and_nonfatal_blob_refusals() -> Result<()> {
    let hash = blob_hash(b"payload");
    let stored = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 7,
    });
    assert_eq!(
        parse_session_update(&stored)?,
        Some(RemoteSessionUpdate::BlobStored(BlobReceipt {
            hash,
            size: 7,
        }))
    );

    let refused = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "quota exceeded",
    });
    assert_eq!(
        parse_session_update(&refused)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "quota exceeded".to_owned(),
        }))
    );
    Ok(())
}

#[test]
fn file_read_path_names_normalizes_clean_paths_and_rejects_escapes() -> Result<()> {
    let normalized = path_names("./docs//nested/notes.md")
        .map_err(|code| anyhow::anyhow!("unexpected refusal: {code}"))?;
    assert_eq!(normalized, vec!["docs", "nested", "notes.md"]);

    let max_depth = vec!["dir"; MAX_PATH_NAMES].join("/");
    let ok_deep = path_names(&max_depth)
        .map_err(|code| anyhow::anyhow!("max depth should pass: {code}"))?;
    assert_eq!(ok_deep.len(), MAX_PATH_NAMES);

    let too_deep = vec!["dir"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));

    for rejected in [
        "",
        ".",
        "/abs/path.txt",
        "../secret.txt",
        "sub/../secret.txt",
        r"win\sep.txt",
        "nul\0byte.txt",
    ] {
        assert_eq!(
            path_names(rejected),
            Err(REFUSAL_INVALID_PATH),
            "expected refusal for {rejected:?}"
        );
    }
    Ok(())
}

#[test]
fn file_read_provider_grant_revoke_cancel_and_regrant_lifecycle() -> Result<()> {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    let FileReadStep::Reply(denied) =
        provider.request(&file_read_request("n1", "readme.txt", 2_000), 100)
    else {
        bail!("expected not_granted refusal before folder grant");
    };
    assert_eq!(denied["error"], REFUSAL_NOT_GRANTED);

    provider.set_allowed(true);
    assert!(provider.allowed());

    let FileReadStep::Read(ask) =
        provider.request(&file_read_request("n2", "./notes/day.txt", 2_000), 100)
    else {
        bail!("expected open read after grant");
    };
    assert_eq!(ask.nonce, "n2");
    assert_eq!(ask.path(), "notes/day.txt");

    let Some(cancelled) = provider.cancel_open() else {
        bail!("expected cancel_open reply for inflight read");
    };
    assert_eq!(cancelled["nonce"], "n2");
    assert_eq!(cancelled["error"], REFUSAL_REVOKED);
    assert!(provider.cancel_open().is_none());

    let FileReadStep::Read(_) =
        provider.request(&file_read_request("n3", "a.txt", 2_000), 200)
    else {
        bail!("expected read n3 to open");
    };
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(provider.complete("n3", Ok(b"late".to_vec()), 250), None);

    let FileReadStep::Reply(revoked) =
        provider.request(&file_read_request("n4", "a.txt", 2_000), 300)
    else {
        bail!("expected revoked refusal after set_allowed(false)");
    };
    assert_eq!(revoked["error"], REFUSAL_REVOKED);

    provider.set_allowed(true);
    let _ = provider.cancel_open();
    let FileReadStep::Read(reopened) =
        provider.request(&file_read_request("n5", "fresh.txt", 2_000), 400)
    else {
        bail!("expected read to succeed after re-grant");
    };
    assert_eq!(reopened.path(), "fresh.txt");
    Ok(())
}

#[test]
fn file_read_provider_enforces_single_inflight_size_expiry_and_error_codes() -> Result<()> {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    let wrong_provider = json!({
        "type": "provider_request",
        "nonce": "bad1",
        "provider": "client.notify",
        "args": { "path": "a.txt" },
        "deadline_ms": 1_000,
    });
    let FileReadStep::Reply(malformed) = provider.request(&wrong_provider, 0) else {
        bail!("expected malformed refusal for wrong provider");
    };
    assert_eq!(malformed["error"], REFUSAL_MALFORMED);

    let FileReadStep::Reply(zero_budget) =
        provider.request(&file_read_request("bad2", "a.txt", 0), 0)
    else {
        bail!("expected expired refusal for zero deadline_ms");
    };
    assert_eq!(zero_budget["error"], REFUSAL_EXPIRED);

    let FileReadStep::Read(_) = provider.request(&file_read_request("r1", "a.bin", 1_000), 10)
    else {
        bail!("expected r1 to open");
    };
    let FileReadStep::Reply(busy) =
        provider.request(&file_read_request("r2", "b.bin", 1_000), 20)
    else {
        bail!("expected busy refusal while r1 is open");
    };
    assert_eq!(busy["error"], REFUSAL_BUSY);
    assert_eq!(provider.complete("other", Ok(Vec::new()), 25), None);

    let Some(ok_reply) = provider.complete("r1", Ok(vec![0x00, 0x0a, 0xff]), 30) else {
        bail!("expected hex reply for r1");
    };
    assert_eq!(ok_reply["ok"], true);
    assert_eq!(ok_reply["result_hex"], "000aff");

    let FileReadStep::Read(_) = provider.request(&file_read_request("r3", "big.bin", 1_000), 50)
    else {
        bail!("expected r3 to open");
    };
    let Some(too_large) =
        provider.complete("r3", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 60)
    else {
        bail!("expected too_large refusal");
    };
    assert_eq!(too_large["error"], REFUSAL_TOO_LARGE);

    let FileReadStep::Read(_) = provider.request(&file_read_request("r4", "slow.bin", 500), 100)
    else {
        bail!("expected r4 to open");
    };
    assert_eq!(provider.expire(600), None);
    let Some(expired) = provider.expire(601) else {
        bail!("expected expiry reply past deadline");
    };
    assert_eq!(expired["nonce"], "r4");
    assert_eq!(expired["error"], REFUSAL_EXPIRED);

    for (app_err, expected) in [
        (REFUSAL_NOT_FOUND, REFUSAL_NOT_FOUND),
        (REFUSAL_NOT_A_FILE, REFUSAL_NOT_A_FILE),
        ("unexpected_platform_error", REFUSAL_IO),
    ] {
        let FileReadStep::Read(_) =
            provider.request(&file_read_request("err_n", "x.txt", 1_000), 700)
        else {
            bail!("expected error-mapping read to open");
        };
        let Some(reply) = provider.complete("err_n", Err(app_err.to_owned()), 710) else {
            bail!("expected refusal reply for {app_err}");
        };
        assert_eq!(reply["error"], expected);
    }
    Ok(())
}

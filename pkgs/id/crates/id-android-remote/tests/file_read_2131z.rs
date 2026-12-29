//! Integration tests for `id_android_remote::file_read` (#32203): SAF path
//! normalization and traversal rejection, grant/revoke lifecycle, single-flight
//! busy/cancel/expiry handling, hex encoding, and stable refusal codes.

use anyhow::Result;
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

fn expect_refusal(step: FileReadStep) -> Result<String> {
    match step {
        FileReadStep::Reply(val) => val["error"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| anyhow::anyhow!("missing error string in {val}")),
        FileReadStep::Read(ask) => anyhow::bail!("expected refusal, got read {ask:?}"),
    }
}

fn expect_read(step: FileReadStep) -> Result<FileReadAsk> {
    match step {
        FileReadStep::Read(ask) => Ok(ask),
        FileReadStep::Reply(val) => anyhow::bail!("expected read, got refusal {val}"),
    }
}

#[test]
fn path_names_normalizes_relative_segments_and_rejects_escapes() -> Result<()> {
    assert_eq!(
        path_names("docs/./sub//readme.md")
            .map_err(|code| anyhow::anyhow!("unexpected refusal: {code}"))?,
        vec!["docs", "sub", "readme.md"]
    );
    let max_depth = vec!["dir"; MAX_PATH_NAMES].join("/");
    assert_eq!(
        path_names(&max_depth)
            .map_err(|code| anyhow::anyhow!("max depth should succeed: {code}"))?
            .len(),
        MAX_PATH_NAMES
    );

    let over_depth = vec!["dir"; MAX_PATH_NAMES + 1].join("/");
    for bad in [
        "",
        ".",
        "./",
        "/abs/path",
        "../secret",
        "a/../b",
        "win\\path",
        "nul\0byte",
        over_depth.as_str(),
    ] {
        assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH));
    }
    Ok(())
}

#[test]
fn provider_enforces_grant_revoke_single_flight_and_cancel_open() -> Result<()> {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());
    assert_eq!(
        expect_refusal(provider.request(&make_req("n1", "a.txt", 1_000), 10))?,
        REFUSAL_NOT_GRANTED
    );

    provider.set_allowed(true);
    assert!(provider.allowed());
    let ask = expect_read(provider.request(&make_req("n2", "sub/a.txt", 1_000), 10))?;
    assert_eq!(ask.nonce, "n2");
    assert_eq!(ask.path(), "sub/a.txt");

    // Second concurrent read is refused as busy.
    assert_eq!(
        expect_refusal(provider.request(&make_req("n3", "b.txt", 1_000), 20))?,
        REFUSAL_BUSY
    );

    // Canceling the open read yields a revoked reply and frees the slot.
    let canceled = provider
        .cancel_open()
        .ok_or_else(|| anyhow::anyhow!("expected cancel_open reply"))?;
    assert_eq!(
        canceled,
        json!({"type": "provider_reply", "nonce": "n2", "ok": false, "error": REFUSAL_REVOKED})
    );
    assert!(provider.cancel_open().is_none());

    // Revoking stops future reads with REFUSAL_REVOKED and drops late completions.
    let _ = expect_read(provider.request(&make_req("n4", "c.txt", 1_000), 30))?;
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert!(provider.complete("n4", Ok(b"late".to_vec()), 40).is_none());
    assert_eq!(
        expect_refusal(provider.request(&make_req("n5", "d.txt", 1_000), 50))?,
        REFUSAL_REVOKED
    );
    Ok(())
}

#[test]
fn complete_encodes_hex_caps_size_normalizes_errors_and_checks_deadlines() -> Result<()> {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Malformed provider/nonce and zero deadline fail closed.
    let bad_provider = json!({
        "type": "provider_request",
        "nonce": "m1",
        "provider": "other.provider",
        "args": {"path": "a.txt"},
        "deadline_ms": 1000,
    });
    assert_eq!(
        expect_refusal(provider.request(&bad_provider, 0))?,
        REFUSAL_MALFORMED
    );
    assert_eq!(
        expect_refusal(provider.request(&make_req("", "a.txt", 1000), 0))?,
        REFUSAL_MALFORMED
    );
    assert_eq!(
        expect_refusal(provider.request(&make_req("z1", "a.txt", 0), 0))?,
        REFUSAL_EXPIRED
    );

    // Exact deadline_at_ms succeeds; +1 ms expires.
    let _ = expect_read(provider.request(&make_req("ok1", "f.bin", 500), 1_000))?;
    assert!(provider.expire(1_500).is_none());
    let ok_reply = provider
        .complete("ok1", Ok(vec![0x00, 0x0a, 0xff]), 1_500)
        .ok_or_else(|| anyhow::anyhow!("expected ok reply"))?;
    assert_eq!(
        ok_reply,
        json!({"type": "provider_reply", "nonce": "ok1", "ok": true, "result_hex": "000aff"})
    );

    // Oversize read returns REFUSAL_TOO_LARGE.
    let _ = expect_read(provider.request(&make_req("big", "big.bin", 500), 2_000))?;
    let big_reply = provider
        .complete("big", Ok(vec![0_u8; MAX_FILE_READ_BYTES + 1]), 2_100)
        .ok_or_else(|| anyhow::anyhow!("expected big reply"))?;
    assert_eq!(big_reply["error"], REFUSAL_TOO_LARGE);

    // Known app refusal passes through; unknown error maps to REFUSAL_IO.
    for (raw, expected) in [
        (REFUSAL_NOT_FOUND, REFUSAL_NOT_FOUND),
        (REFUSAL_NOT_A_FILE, REFUSAL_NOT_A_FILE),
        ("unexpected_android_exception", REFUSAL_IO),
    ] {
        let _ = expect_read(provider.request(&make_req("e1", "x", 500), 3_000))?;
        let rep = provider
            .complete("e1", Err(raw.to_owned()), 3_100)
            .ok_or_else(|| anyhow::anyhow!("expected error reply"))?;
        assert_eq!(rep["error"], expected);
    }

    // Expiry past deadline emits REFUSAL_EXPIRED and clears open slot.
    let _ = expect_read(provider.request(&make_req("t1", "slow", 500), 4_000))?;
    let expired = provider
        .expire(4_501)
        .ok_or_else(|| anyhow::anyhow!("expected timeout reply"))?;
    assert_eq!(expired["error"], REFUSAL_EXPIRED);
    assert!(provider.expire(5_000).is_none());
    Ok(())
}

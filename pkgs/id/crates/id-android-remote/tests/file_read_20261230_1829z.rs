//! Integration tests for `id_android_remote::file_read` covering `path_names`
//! traversal guards, single-flight `FileReadProvider` grant/revoke/busy/timeout
//! state transitions, hex encoding, oversize rejection, and refusal whitelisting.
//!
//! Refs #32203.

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_A_FILE, REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE,
    path_names,
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_req(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "deadline_ms": deadline_ms,
        "args": { "path": path }
    })
}

fn reply_error(step: FileReadStep) -> Result<String, Box<dyn std::error::Error>> {
    match step {
        FileReadStep::Reply(v) => {
            assert_eq!(v.get("ok").and_then(Value::as_bool), Some(false));
            let err = v
                .get("error")
                .and_then(Value::as_str)
                .ok_or("missing error code")?;
            Ok(err.to_owned())
        }
        FileReadStep::Read(ask) => Err(format!("expected Reply, got Read({ask:?})").into()),
    }
}

#[test]
fn path_names_normalizes_dots_and_rejects_traversal_or_overdeep_paths() {
    assert_eq!(
        path_names("docs/./sub//readme.md"),
        Ok(vec![
            "docs".to_owned(),
            "sub".to_owned(),
            "readme.md".to_owned()
        ])
    );

    assert_eq!(path_names(""), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("/etc/passwd"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("a\\b"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("a\0b"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("a/../b"), Err(REFUSAL_INVALID_PATH));
    assert_eq!(path_names("./."), Err(REFUSAL_INVALID_PATH));

    let max_depth = vec!["x"; MAX_PATH_NAMES].join("/");
    assert_eq!(path_names(&max_depth).map(|v| v.len()), Ok(MAX_PATH_NAMES));
    let too_deep = vec!["x"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));
}

#[test]
fn provider_grant_revoke_malformed_busy_and_complete_lifecycle() -> TestResult {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider or empty nonce.
    assert_eq!(
        reply_error(provider.request(&json!({"nonce": "", "provider": CLIENT_FILE_READ}), 100))?,
        REFUSAL_MALFORMED
    );
    assert_eq!(
        reply_error(provider.request(&json!({"nonce": "n0", "provider": "other"}), 100))?,
        REFUSAL_MALFORMED
    );
    // Zero deadline expires immediately.
    assert_eq!(
        reply_error(provider.request(&make_req("n1", "a.txt", 0), 100))?,
        REFUSAL_EXPIRED
    );
    // Not granted yet -> provider_not_granted.
    assert_eq!(
        reply_error(provider.request(&make_req("n1", "a.txt", 500), 100))?,
        REFUSAL_NOT_GRANTED
    );

    // Grant access and issue a read.
    provider.set_allowed(true);
    assert!(provider.allowed());
    let ask = match provider.request(&make_req("n2", "dir/note.txt", 500), 1_000) {
        FileReadStep::Read(ask) => ask,
        FileReadStep::Reply(v) => return Err(format!("expected Read, got Reply({v})").into()),
    };
    assert_eq!(ask.nonce, "n2");
    assert_eq!(ask.path(), "dir/note.txt");

    // Concurrent second request while n2 is open -> provider_busy.
    assert_eq!(
        reply_error(provider.request(&make_req("n3", "b.txt", 500), 1_050))?,
        REFUSAL_BUSY
    );

    // Complete n2 with bytes -> lowercase hex result.
    let ok_reply = provider
        .complete("n2", Ok(vec![0xde, 0xad, 0xbe, 0xef]), 1_200)
        .ok_or("missing ok reply")?;
    assert_eq!(ok_reply.get("ok").and_then(Value::as_bool), Some(true));
    assert_eq!(
        ok_reply.get("result_hex").and_then(Value::as_str),
        Some("deadbeef")
    );

    // Revoking after grant produces provider_revoked.
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert_eq!(
        reply_error(provider.request(&make_req("n4", "a.txt", 500), 2_000))?,
        REFUSAL_REVOKED
    );
    Ok(())
}

#[test]
fn provider_complete_enforces_size_limit_known_refusals_timeout_and_cancel() -> TestResult {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Oversize payload -> result_too_large.
    assert!(matches!(
        provider.request(&make_req("big", "big.bin", 500), 1_000),
        FileReadStep::Read(_)
    ));
    let big_reply = provider
        .complete("big", Ok(vec![0u8; MAX_FILE_READ_BYTES + 1]), 1_100)
        .ok_or("missing oversize reply")?;
    assert_eq!(
        big_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_TOO_LARGE)
    );

    // Known app refusal passes through; unknown refusal maps to file_read_io.
    assert!(matches!(
        provider.request(&make_req("nf", "missing.txt", 500), 2_000),
        FileReadStep::Read(_)
    ));
    let nf_reply = provider
        .complete("nf", Err(REFUSAL_NOT_FOUND.to_owned()), 2_100)
        .ok_or("missing not_found reply")?;
    assert_eq!(
        nf_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_NOT_FOUND)
    );

    assert!(matches!(
        provider.request(&make_req("unk", "x.txt", 500), 3_000),
        FileReadStep::Read(_)
    ));
    let unk_reply = provider
        .complete("unk", Err("arbitrary_internal_error".to_owned()), 3_100)
        .ok_or("missing mapped io reply")?;
    assert_eq!(
        unk_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_IO)
    );

    // Deadline expiry via expire().
    assert!(matches!(
        provider.request(&make_req("exp", "slow.txt", 100), 4_000),
        FileReadStep::Read(_)
    ));
    assert!(provider.expire(4_100).is_none());
    let exp_reply = provider.expire(4_101).ok_or("missing timeout reply")?;
    assert_eq!(
        exp_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_EXPIRED)
    );

    // cancel_open() returns provider_revoked and clears open slot.
    assert!(matches!(
        provider.request(&make_req("can", "dir", 500), 5_000),
        FileReadStep::Read(_)
    ));
    let cancel_reply = provider.cancel_open().ok_or("missing cancel reply")?;
    assert_eq!(
        cancel_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_REVOKED)
    );
    assert!(provider.cancel_open().is_none());

    // Verify REFUSAL_NOT_A_FILE is accepted as a known refusal.
    assert!(matches!(
        provider.request(&make_req("naf", "folder", 500), 6_000),
        FileReadStep::Read(_)
    ));
    let naf_reply = provider
        .complete("naf", Err(REFUSAL_NOT_A_FILE.to_owned()), 6_100)
        .ok_or("missing not_a_file reply")?;
    assert_eq!(
        naf_reply.get("error").and_then(Value::as_str),
        Some(REFUSAL_NOT_A_FILE)
    );
    Ok(())
}

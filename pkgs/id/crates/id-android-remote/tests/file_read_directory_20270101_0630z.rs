//! Integration tests for `id_android_remote::file_read` and
//! `id_android_remote::directory` (Refs #32203, #32081).

use id_android_remote::directory::{MAX_LISTED_WORLDS, host_directory};
use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, MAX_FILE_READ_BYTES, MAX_PATH_NAMES,
    REFUSAL_BUSY, REFUSAL_EXPIRED, REFUSAL_INVALID_PATH, REFUSAL_IO, REFUSAL_MALFORMED,
    REFUSAL_NOT_FOUND, REFUSAL_NOT_GRANTED, REFUSAL_REVOKED, REFUSAL_TOO_LARGE, path_names,
};
use serde_json::{Value, json};

fn make_request(nonce: &str, path: &str, deadline_ms: u64) -> Value {
    json!({
        "type": "provider_request",
        "nonce": nonce,
        "provider": CLIENT_FILE_READ,
        "args": { "path": path },
        "deadline_ms": deadline_ms,
    })
}

#[test]
fn path_names_normalizes_valid_paths_and_rejects_traversal_or_excess_depth() {
    assert_eq!(
        path_names("notes/2027/today.txt"),
        Ok(vec![
            "notes".to_owned(),
            "2027".to_owned(),
            "today.txt".to_owned(),
        ])
    );
    assert_eq!(
        path_names("./sub//dir/./leaf.md"),
        Ok(vec!["sub".to_owned(), "dir".to_owned(), "leaf.md".to_owned()])
    );

    let max_depth = vec!["seg"; MAX_PATH_NAMES].join("/");
    assert_eq!(path_names(&max_depth).map(|v| v.len()), Ok(MAX_PATH_NAMES));

    let too_deep = vec!["seg"; MAX_PATH_NAMES + 1].join("/");
    assert_eq!(path_names(&too_deep), Err(REFUSAL_INVALID_PATH));

    for invalid in ["", "/", "/etc/hosts", ".", "..", "a/../b", "a\\b", "a\0b"] {
        assert_eq!(
            path_names(invalid),
            Err(REFUSAL_INVALID_PATH),
            "expected invalid path for {invalid:?}"
        );
    }
}

#[test]
fn provider_enforces_grant_revoke_busy_and_malformed_guards() {
    let mut provider = FileReadProvider::default();
    assert!(!provider.allowed());

    // Malformed provider or empty nonce fails before grant check.
    let bad_provider = json!({
        "type": "provider_request",
        "nonce": "n1",
        "provider": "client.notify",
        "args": { "path": "a.txt" },
        "deadline_ms": 5000,
    });
    assert!(matches!(
        provider.request(&bad_provider, 100),
        FileReadStep::Reply(v) if v["error"] == REFUSAL_MALFORMED && v["ok"] == false
    ));

    // Zero deadline expires immediately.
    assert!(matches!(
        provider.request(&make_request("n2", "a.txt", 0), 100),
        FileReadStep::Reply(v) if v["error"] == REFUSAL_EXPIRED
    ));

    // Ungranted distinguishes not_granted vs revoked.
    assert!(matches!(
        provider.request(&make_request("n3", "a.txt", 5000), 100),
        FileReadStep::Reply(v) if v["error"] == REFUSAL_NOT_GRANTED
    ));

    provider.set_allowed(true);
    assert!(provider.allowed());

    let step = provider.request(&make_request("n4", "notes/hello.txt", 2000), 1000);
    let FileReadStep::Read(ask) = step else {
        assert_eq!("expected_read", "got_reply");
        return;
    };
    assert_eq!(ask.nonce, "n4");
    assert_eq!(ask.path(), "notes/hello.txt");

    // Second concurrent read is refused with busy.
    assert!(matches!(
        provider.request(&make_request("n5", "notes/other.txt", 2000), 1050),
        FileReadStep::Reply(v) if v["error"] == REFUSAL_BUSY && v["nonce"] == "n5"
    ));

    // Revoking cancels open read and switches future refusals to revoked.
    let cancelled = provider.cancel_open();
    assert!(matches!(
        cancelled,
        Some(v) if v["error"] == REFUSAL_REVOKED && v["nonce"] == "n4"
    ));
    provider.set_allowed(false);
    assert!(!provider.allowed());
    assert!(matches!(
        provider.request(&make_request("n6", "a.txt", 5000), 1100),
        FileReadStep::Reply(v) if v["error"] == REFUSAL_REVOKED
    ));
    // Late completion after revoke is dropped.
    assert!(provider.complete("n4", Ok(b"late".to_vec()), 1150).is_none());
}

#[test]
fn provider_complete_handles_hex_encoding_size_cap_refusal_mapping_and_expiry() {
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);

    // Successful read encodes bytes as lowercase hex.
    assert!(matches!(
        provider.request(&make_request("ok1", "a.bin", 1000), 500),
        FileReadStep::Read(_)
    ));
    let reply = provider.complete("ok1", Ok(vec![0x00, 0xab, 0xff]), 1500);
    assert!(matches!(
        reply,
        Some(v) if v["ok"] == true && v["nonce"] == "ok1" && v["result_hex"] == "00abff"
    ));

    // Oversized payload is refused with too_large.
    assert!(matches!(
        provider.request(&make_request("big1", "big.bin", 1000), 2000),
        FileReadStep::Read(_)
    ));
    let oversized = vec![0x42_u8; MAX_FILE_READ_BYTES + 1];
    let big_reply = provider.complete("big1", Ok(oversized), 2500);
    assert!(matches!(
        big_reply,
        Some(v) if v["ok"] == false && v["error"] == REFUSAL_TOO_LARGE
    ));

    // Known app refusal passes through; unknown error maps to REFUSAL_IO.
    assert!(matches!(
        provider.request(&make_request("nf1", "missing.txt", 1000), 3000),
        FileReadStep::Read(_)
    ));
    let nf_reply = provider.complete("nf1", Err(REFUSAL_NOT_FOUND.to_owned()), 3100);
    assert!(matches!(
        nf_reply,
        Some(v) if v["ok"] == false && v["error"] == REFUSAL_NOT_FOUND
    ));

    assert!(matches!(
        provider.request(&make_request("io1", "err.txt", 1000), 3200),
        FileReadStep::Read(_)
    ));
    let io_reply = provider.complete("io1", Err("arbitrary_internal_error".to_owned()), 3300);
    assert!(matches!(
        io_reply,
        Some(v) if v["ok"] == false && v["error"] == REFUSAL_IO
    ));

    // Deadline expiry via expire() releases the slot.
    assert!(matches!(
        provider.request(&make_request("exp1", "slow.txt", 500), 4000),
        FileReadStep::Read(_)
    ));
    assert!(provider.expire(4500).is_none());
    let expired = provider.expire(4501);
    assert!(matches!(
        expired,
        Some(v) if v["ok"] == false && v["nonce"] == "exp1" && v["error"] == REFUSAL_EXPIRED
    ));
    assert!(provider.expire(4600).is_none());
}

#[test]
fn host_directory_filters_invalid_names_marks_default_and_caps_listing() {
    let overlong = "w".repeat(65);
    let entries = vec![
        ("".to_owned(), true, 1),
        ("   ".to_owned(), true, 2),
        ("bad\nworld".to_owned(), true, 3),
        (overlong, true, 4),
        ("lobby".to_owned(), true, 5),
        ("studio".to_owned(), false, 0),
    ];

    let dir = host_directory("lobby".to_owned(), entries);
    assert_eq!(dir.default, "lobby");
    assert!(!dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, "lobby");
    assert!(dir.worlds[0].default);
    assert!(dir.worlds[0].open);
    assert_eq!(dir.worlds[0].presence, 5);
    assert_eq!(dir.worlds[1].name, "studio");
    assert!(!dir.worlds[1].default);
    assert!(!dir.worlds[1].open);

    // Exceeding MAX_LISTED_WORLDS truncates and sets more = true.
    let many: Vec<(String, bool, usize)> = (0..=(MAX_LISTED_WORLDS + 3))
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let capped = host_directory("world-0".to_owned(), many);
    assert_eq!(capped.worlds.len(), MAX_LISTED_WORLDS);
    assert!(capped.more);
    assert!(capped.worlds[0].default);
}

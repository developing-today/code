//! Contract tests for `WANTS_PROTOCOL.md` §2 (`Enforced Limits` — exact `N` vs `N + 1`
//! boundary enforcement on `MAX_WANTS_BYTES`, `MAX_WANTS_ENTRIES`, `MAX_NAME_BYTES`, and
//! `MAX_ARGS_BYTES`):
//! - `MAX_WANTS_BYTES == 65_536` (`64 * 1024`)
//! - `MAX_WANTS_ENTRIES == 64`
//! - `MAX_NAME_BYTES == 64`
//! - `MAX_ARGS_BYTES == 8_192` (`8 * 1024`)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_NAME_BYTES, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, parse_wants,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn enforced_limit_constants_and_exact_boundaries() -> TestResult {
    assert_eq!(MAX_WANTS_BYTES, 64 * 1024);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8 * 1024);

    // Document byte limit: exact N passes, N + 1 fails.
    let prefix = "{\"v\":1";
    let exact_doc = format!(
        "{prefix}{}}}",
        " ".repeat(MAX_WANTS_BYTES - prefix.len() - 1)
    );
    assert_eq!(exact_doc.len(), MAX_WANTS_BYTES);
    assert!(parse_wants(&exact_doc).is_ok());

    let over_doc = format!("{prefix}{}}}", " ".repeat(MAX_WANTS_BYTES - prefix.len()));
    assert_eq!(over_doc.len(), MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());

    // Name byte limit on subscribe, id, and cap.
    let ok_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);
    let ok_names_doc = format!(
        r#"{{"subscribe":["{ok_name}"],"requests":[{{"id":"{ok_name}","cap":"{ok_name}"}}]}}"#
    );
    assert!(parse_wants(&ok_names_doc).is_ok());
    assert!(parse_wants(&format!(r#"{{"subscribe":["{over_name}"]}}"#)).is_err());
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"{over_name}","cap":"time.now"}}]}}"#
        ))
        .is_err()
    );
    assert!(
        parse_wants(&format!(
            r#"{{"requests":[{{"id":"r1","cap":"{over_name}"}}]}}"#
        ))
        .is_err()
    );

    // Entry count limit on requests (64 passes, 65 fails).
    let reqs_64: Vec<String> = (0..MAX_WANTS_ENTRIES)
        .map(|i| format!(r#"{{"id":"r{i}","cap":"time.now"}}"#))
        .collect();
    let doc_64 = format!(r#"{{"requests":[{}]}}"#, reqs_64.join(","));
    assert_eq!(parse_wants(&doc_64)?.requests.len(), MAX_WANTS_ENTRIES);

    let mut reqs_65 = reqs_64;
    reqs_65.push(r#"{"id":"r64","cap":"time.now"}"#.to_owned());
    let doc_65 = format!(r#"{{"requests":[{}]}}"#, reqs_65.join(","));
    assert!(parse_wants(&doc_65).is_err());

    // Args serialized byte limit: {"k":"<pad>"} has 8 wrapper bytes.
    let ok_pad = "x".repeat(MAX_ARGS_BYTES - 8);
    let ok_args_doc =
        format!(r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{ok_pad}"}}}}]}}"#);
    assert!(parse_wants(&ok_args_doc).is_ok());

    let over_pad = "x".repeat(MAX_ARGS_BYTES - 7);
    let over_args_doc =
        format!(r#"{{"requests":[{{"id":"r1","cap":"kv.set","args":{{"k":"{over_pad}"}}}}]}}"#);
    assert!(parse_wants(&over_args_doc).is_err());
    Ok(())
}

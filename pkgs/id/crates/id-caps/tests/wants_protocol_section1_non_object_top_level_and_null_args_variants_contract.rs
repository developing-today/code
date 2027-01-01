//! Contract tests for `WANTS_PROTOCOL.md` Section 1 (`parse_wants`),
//! pinning non-object top-level rejection, non-array `subscribe`/`requests`
//! rejection (including `null`), non-object/non-null `args` rejection with
//! exact error-type wording, `v` rejection for `null`/floats/strings/other
//! integers, and duplicate-key rejection inside nested `args`.

use anyhow::{Result, anyhow};
use id_caps::world_caps::parse_wants;

fn expect_parse_err(doc: &str, expected_substring: &str) -> Result<()> {
    match parse_wants(doc) {
        Ok(_) => Err(anyhow!(
            "expected parse_wants to fail containing {expected_substring:?} for {doc:?}"
        )),
        Err(err) => {
            let rendered = format!("{err:#}");
            assert!(
                rendered.contains(expected_substring),
                "unexpected error message: {rendered:?} (expected substring {expected_substring:?})"
            );
            Ok(())
        }
    }
}

#[test]
fn non_object_top_level_and_non_array_collections_are_rejected() -> Result<()> {
    for bad_top in ["[]", "null", "true", "42", r#""hello""#] {
        expect_parse_err(bad_top, "wants must be a JSON object")?;
    }

    for bad_sub in ["null", "{}", "42", r#""players""#, "false"] {
        let doc = format!(r#"{{"subscribe":{bad_sub}}}"#);
        expect_parse_err(&doc, "wants.subscribe must be an array")?;
    }

    for bad_reqs in ["null", "{}", "42", r#""r0""#, "true"] {
        let doc = format!(r#"{{"requests":{bad_reqs}}}"#);
        expect_parse_err(&doc, "wants.requests must be an array")?;
    }
    Ok(())
}

#[test]
fn version_field_rejects_null_floats_strings_and_wrong_integers() -> Result<()> {
    let ok = parse_wants(r#"{"v":1}"#)?;
    assert!(ok.subscribe.is_empty());
    assert!(ok.requests.is_empty());

    let omitted = parse_wants("{}")?;
    assert!(omitted.subscribe.is_empty());
    assert!(omitted.requests.is_empty());

    for bad_v in ["null", "1.0", "0", "2", r#""1""#, "true", "[]", "{}"] {
        let doc = format!(r#"{{"v":{bad_v}}}"#);
        expect_parse_err(&doc, "unsupported wants version")?;
    }
    Ok(())
}

#[test]
fn request_args_reject_non_object_non_null_json_values_with_type_labels() -> Result<()> {
    let cases = [
        ("42", "not a number"),
        (r#""text""#, "not a string"),
        ("[1,2]", "not an array"),
        ("true", "not a boolean"),
    ];
    for (bad_args, expected_phrase) in cases {
        let doc = format!(
            r#"{{"requests":[{{"id":"r0","cap":"chat.say","args":{bad_args}}}]}}"#
        );
        expect_parse_err(&doc, expected_phrase)?;
    }

    let with_null = parse_wants(r#"{"requests":[{"id":"r0","cap":"chat.say","args":null}]}"#)?;
    assert_eq!(with_null.requests.len(), 1);
    assert!(with_null.requests[0].args.is_null());

    let omitted_args = parse_wants(r#"{"requests":[{"id":"r1","cap":"chat.say"}]}"#)?;
    assert_eq!(omitted_args.requests.len(), 1);
    assert!(omitted_args.requests[0].args.is_null());
    Ok(())
}

#[test]
fn duplicate_keys_are_rejected_at_top_level_and_nested_args() -> Result<()> {
    let dup_top_v = r#"{"v":1,"v":1}"#;
    expect_parse_err(dup_top_v, "wants is not JSON")?;

    let dup_nested_args =
        r#"{"requests":[{"id":"r0","cap":"chat.say","args":{"text":"a","text":"b"}}]}"#;
    expect_parse_err(dup_nested_args, "wants is not JSON")?;

    let dup_req_key = r#"{"requests":[{"id":"r0","id":"r1","cap":"chat.say"}]}"#;
    expect_parse_err(dup_req_key, "wants is not JSON")?;
    Ok(())
}

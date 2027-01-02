//! Contract tests for `WANTS_PROTOCOL.md` §1 (`Document Schema` — `requests`
//! `id` validation, duplicate `id` rejection, `args` null-or-object rule, and
//! order preservation):
//! - Control characters in `id` and duplicate `id`s are rejected
//! - Non-object/non-null `args` (number, string, array, bool) are rejected
//! - Absent `args` defaults to `Value::Null`; valid object `args` and request
//!   order are preserved verbatim
//!
//! Refs #2341, #31813.

use id_caps::world_caps::parse_wants;

#[test]
fn parse_wants_validates_request_ids_args_shape_and_order_per_section_1() {
    assert!(parse_wants(r#"{"requests":[{"id":"bad\nid","cap":"time.now"}]}"#).is_err());
    assert!(
        parse_wants(
            r#"{"requests":[{"id":"dup","cap":"time.now"},{"id":"dup","cap":"time.now"}]}"#
        )
        .is_err()
    );

    for bad_args in ["123", r#""text""#, "[]", "true"] {
        let doc = format!(r#"{{"requests":[{{"id":"r1","cap":"time.now","args":{bad_args}}}]}}"#);
        assert!(parse_wants(&doc).is_err());
    }

    let ok = parse_wants(
        r#"{"requests":[{"id":"first","cap":"time.now"},{"id":"second","cap":"kv.get","args":{"key":"k"}}]}"#,
    );
    assert!(ok.is_ok());
    if let Ok(wants) = ok {
        assert_eq!(wants.requests.len(), 2);
        assert_eq!(wants.requests[0].id, "first");
        assert!(wants.requests[0].args.is_null());
        assert_eq!(wants.requests[1].id, "second");
        assert_eq!(wants.requests[1].args["key"], "k");
    }
}

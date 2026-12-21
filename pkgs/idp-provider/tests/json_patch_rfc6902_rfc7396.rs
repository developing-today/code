//! Conformance tests for RFC 6902 JSON Patch and RFC 7396 JSON
//! Merge Patch (code#25109).
//!
//! Named oracles: RFC 6902 Appendix A and RFC 7396 Appendix A —
//! the cases below are those appendices' examples. The atomicity
//! tests pin RFC 6902 §5: a patch that fails partway (including a
//! failed `test` operation) leaves the target document untouched.
//! The merge-patch limit tests pin the documented limits of
//! RFC 7396: `null` deletes rather than sets, and arrays replace
//! wholesale rather than merging element-wise.

use idp_provider::json_patch::{PatchError, apply_json_patch, apply_merge_patch};
use serde_json::{Value, json};

fn patched(target: Value, patch: Value) -> Value {
    apply_json_patch(&target, &patch).expect("patch applies")
}

// ---- RFC 6902 Appendix A -------------------------------------------

#[test]
fn a1_adding_an_object_member() {
    let doc = json!({"foo": "bar"});
    let patch = json!([{"op": "add", "path": "/baz", "value": "qux"}]);
    assert_eq!(patched(doc, patch), json!({"baz": "qux", "foo": "bar"}));
}

#[test]
fn a2_adding_an_array_element() {
    let doc = json!({"foo": ["bar", "baz"]});
    let patch = json!([{"op": "add", "path": "/foo/1", "value": "qux"}]);
    assert_eq!(patched(doc, patch), json!({"foo": ["bar", "qux", "baz"]}));
}

#[test]
fn a3_removing_an_object_member() {
    let doc = json!({"baz": "qux", "foo": "bar"});
    let patch = json!([{"op": "remove", "path": "/baz"}]);
    assert_eq!(patched(doc, patch), json!({"foo": "bar"}));
}

#[test]
fn a4_removing_an_array_element() {
    let doc = json!({"foo": ["bar", "qux", "baz"]});
    let patch = json!([{"op": "remove", "path": "/foo/1"}]);
    assert_eq!(patched(doc, patch), json!({"foo": ["bar", "baz"]}));
}

#[test]
fn a5_replacing_a_value() {
    let doc = json!({"baz": "qux", "foo": "bar"});
    let patch = json!([{"op": "replace", "path": "/baz", "value": "boo"}]);
    assert_eq!(patched(doc, patch), json!({"baz": "boo", "foo": "bar"}));
}

#[test]
fn a6_moving_a_value() {
    let doc = json!({
        "foo": {"bar": "baz", "waldo": "fred"},
        "qux": {"corge": "grault"}
    });
    let patch = json!([{"op": "move", "from": "/foo/waldo", "path": "/qux/thud"}]);
    assert_eq!(
        patched(doc, patch),
        json!({
            "foo": {"bar": "baz"},
            "qux": {"corge": "grault", "thud": "fred"}
        })
    );
}

#[test]
fn a7_moving_an_array_element() {
    let doc = json!({"foo": ["all", "grass", "cows", "eat"]});
    let patch = json!([{"op": "move", "from": "/foo/1", "path": "/foo/3"}]);
    assert_eq!(
        patched(doc, patch),
        json!({"foo": ["all", "cows", "eat", "grass"]})
    );
}

#[test]
fn a8_testing_a_value_success() {
    let doc = json!({"baz": "qux", "foo": ["a", 2, "c"]});
    let patch = json!([
        {"op": "test", "path": "/baz", "value": "qux"},
        {"op": "test", "path": "/foo/1", "value": 2}
    ]);
    assert_eq!(patched(doc.clone(), patch.clone()), doc);
}

#[test]
fn a9_testing_a_value_error() {
    let doc = json!({"baz": "qux"});
    let patch = json!([{"op": "test", "path": "/baz", "value": "bar"}]);
    assert_eq!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::TestFailed {
            op_index: 0,
            pointer: "/baz".to_string()
        })
    );
}

#[test]
fn a10_adding_a_nested_member_object() {
    let doc = json!({"foo": "bar"});
    let patch = json!([{"op": "add", "path": "/child", "value": {"grandchild": {}}}]);
    assert_eq!(
        patched(doc, patch),
        json!({"foo": "bar", "child": {"grandchild": {}}})
    );
}

#[test]
fn a12_adding_to_a_nonexistent_target_fails() {
    let doc = json!({"foo": "bar"});
    let patch = json!([{"op": "add", "path": "/baz/bat", "value": "qux"}]);
    assert!(matches!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::NotFound { op_index: 0, .. })
    ));
}

#[test]
fn a13_invalid_patch_document_fails() {
    // A.13's document has a `path` that is not a JSON Pointer
    // (it does not begin with an empty string or `/`).
    let doc = json!({"foo": "bar"});
    let patch = json!([{"op": "add", "path": "foo", "value": "bar"}]);
    assert!(matches!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::InvalidPointer { op_index: 0, .. })
    ));
}

#[test]
fn a14_test_compares_strings_not_numbers() {
    // "/baz" holds the string "qux"; testing it against the string
    // "bar" fails — and a numeric test value never equals a string.
    let doc = json!({"baz": "qux", "bar": 1});
    let patch = json!([{"op": "test", "path": "/baz", "value": "bar"}]);
    assert!(matches!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::TestFailed { op_index: 0, .. })
    ));
}

#[test]
fn a15_escape_ordering() {
    // "~01" unescapes to "~1", never to "/": the member named "~1"
    // is selected, per RFC 6901 §3 evaluation order.
    let doc = json!({"/": 9, "~1": 10});
    let patch = json!([{"op": "test", "path": "/~01", "value": 10}]);
    assert_eq!(patched(doc.clone(), patch.clone()), doc);
}

#[test]
fn a16_test_against_a_whole_array() {
    let doc = json!({"foo": {"bar": [1, 2, 5, 4]}});
    let patch = json!([{"op": "test", "path": "/foo/bar", "value": [1, 2, 5, 4]}]);
    assert_eq!(patched(doc.clone(), patch.clone()), doc);
    // Array order matters: the permuted array does not compare equal.
    let patch = json!([{"op": "test", "path": "/foo/bar", "value": [1, 2, 4, 5]}]);
    assert!(matches!(
        apply_json_patch(&json!({"foo": {"bar": [1, 2, 5, 4]}}), &patch),
        Err(PatchError::TestFailed { .. })
    ));
}

// ---- RFC 6902 §5 atomicity -----------------------------------------

#[test]
fn failed_test_rolls_back_the_whole_patch() {
    // The first two operations would succeed; the failing `test`
    // must abort the patch with the target byte-for-byte intact —
    // no partial application is observable.
    let doc = json!({"foo": "bar", "count": 1});
    let patch = json!([
        {"op": "add", "path": "/baz", "value": "qux"},
        {"op": "replace", "path": "/count", "value": 2},
        {"op": "test", "path": "/foo", "value": "not-bar"}
    ]);
    let before = doc.clone();
    assert_eq!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::TestFailed {
            op_index: 2,
            pointer: "/foo".to_string()
        })
    );
    assert_eq!(doc, before, "target must be untouched after a failed patch");
}

#[test]
fn failed_remove_rolls_back_the_whole_patch() {
    let doc = json!({"foo": ["a", "b"]});
    let patch = json!([
        {"op": "add", "path": "/foo/-", "value": "c"},
        {"op": "remove", "path": "/foo/9"}
    ]);
    let before = doc.clone();
    assert!(apply_json_patch(&doc, &patch).is_err());
    assert_eq!(doc, before);
}

#[test]
fn move_into_own_child_is_rejected() {
    let doc = json!({"foo": {"bar": "baz"}});
    let patch = json!([{"op": "move", "from": "/foo", "path": "/foo/bar/deep"}]);
    assert_eq!(
        apply_json_patch(&doc, &patch),
        Err(PatchError::MoveIntoOwnChild { op_index: 0 })
    );
}

#[test]
fn copy_duplicates_without_removing() {
    let doc = json!({"foo": {"bar": "baz"}});
    let patch = json!([{"op": "copy", "from": "/foo/bar", "path": "/qux"}]);
    assert_eq!(
        patched(doc, patch),
        json!({"foo": {"bar": "baz"}, "qux": "baz"})
    );
}

#[test]
fn numeric_test_equality_is_numeric_not_textual() {
    // RFC 6902 §4.6: numbers compare numerically, so 1.0 tests
    // equal against a stored 1.
    let doc = json!({"n": 1});
    let patch = json!([{"op": "test", "path": "/n", "value": 1.0}]);
    assert_eq!(patched(doc, patch.clone()), json!({"n": 1}));
}

// ---- RFC 7396 Appendix A -------------------------------------------

#[test]
fn merge_patch_appendix_a_cases() {
    let cases: Vec<(Value, Value, Value)> = vec![
        (json!({"a": "b"}), json!({"a": "c"}), json!({"a": "c"})),
        (
            json!({"a": "b"}),
            json!({"b": "c"}),
            json!({"a": "b", "b": "c"}),
        ),
        (json!({"a": "b"}), json!({"a": null}), json!({})),
        (
            json!({"a": "b", "b": "c"}),
            json!({"a": null}),
            json!({"b": "c"}),
        ),
        (json!({"a": ["b"]}), json!({"a": "c"}), json!({"a": "c"})),
        (json!({"a": "c"}), json!({"a": ["b"]}), json!({"a": ["b"]})),
        (
            json!({"a": {"b": "c"}}),
            json!({"a": {"b": "d", "c": null}}),
            json!({"a": {"b": "d"}}),
        ),
        (
            json!({"a": [{"b": "c"}]}),
            json!({"a": [1]}),
            json!({"a": [1]}),
        ),
        (json!(["a", "b"]), json!(["c", "d"]), json!(["c", "d"])),
        (json!({"a": "b"}), json!(["c"]), json!(["c"])),
        (json!({"a": "foo"}), json!(null), json!(null)),
        (json!({"a": "foo"}), json!("bar"), json!("bar")),
        (
            json!({"e": null}),
            json!({"a": 1}),
            json!({"e": null, "a": 1}),
        ),
        (
            json!([1, 2]),
            json!({"a": "b", "c": null}),
            json!({"a": "b"}),
        ),
        (
            json!({}),
            json!({"a": {"bb": {"ccc": null}}}),
            json!({"a": {"bb": {}}}),
        ),
    ];
    for (i, (target, patch, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            apply_merge_patch(&target, &patch),
            expected,
            "RFC 7396 Appendix A case {}",
            i + 1
        );
    }
}

// ---- RFC 7396 documented limits -------------------------------------

#[test]
fn merge_patch_cannot_set_a_member_to_null() {
    // A null patch member deletes; there is no way to merge a
    // member *into* null — the limit is the format's, pinned here.
    let doc = json!({"a": "b"});
    assert_eq!(apply_merge_patch(&doc, &json!({"a": null})), json!({}));
}

#[test]
fn merge_patch_replaces_arrays_wholesale() {
    // No element-wise array merge exists in RFC 7396: the patch
    // array replaces the target array whole, even when shorter.
    let doc = json!({"a": [1, 2, 3]});
    assert_eq!(
        apply_merge_patch(&doc, &json!({"a": [9]})),
        json!({"a": [9]})
    );
}

#[test]
fn merge_patch_does_not_mutate_inputs() {
    let doc = json!({"a": {"b": "c"}});
    let patch = json!({"a": {"b": null, "d": "e"}});
    let (doc_before, patch_before) = (doc.clone(), patch.clone());
    assert_eq!(apply_merge_patch(&doc, &patch), json!({"a": {"d": "e"}}));
    assert_eq!(doc, doc_before);
    assert_eq!(patch, patch_before);
}

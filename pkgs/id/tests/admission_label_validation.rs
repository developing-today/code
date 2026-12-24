//! Label validation oracles for `OperationId`, `HookId`, and `Annotation`
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::admission::{Annotation, HookId, OperationId};

#[test]
fn operation_id_and_hook_id_reject_empty_whitespace_control_and_non_ascii() {
    for bad in [
        "",
        "has space",
        "line\nbreak",
        "tab\there",
        "café",
        "null\0byte",
    ] {
        assert!(
            OperationId::new(bad).is_err(),
            "OperationId must reject {bad:?}"
        );
        assert!(HookId::new(bad).is_err(), "HookId must reject {bad:?}");
    }

    for good in ["op-1", "sync/2026:abc_123", "hook.v1-alpha"] {
        assert_eq!(OperationId::new(good).unwrap().as_str(), good);
        assert_eq!(HookId::new(good).unwrap().as_str(), good);
    }
}

#[test]
fn annotation_validates_namespace_and_key_labels() {
    assert!(Annotation::new("", "key", vec![]).is_err());
    assert!(Annotation::new("ns/ok", "", vec![]).is_err());
    assert!(Annotation::new("ns with space", "key", vec![]).is_err());
    assert!(Annotation::new("ns/ok", "key\n", vec![]).is_err());

    let ok = Annotation::new("ns/audit", "trace-id", b"42".to_vec()).unwrap();
    assert_eq!(ok.namespace(), "ns/audit");
    assert_eq!(ok.key(), "trace-id");
    assert_eq!(ok.value(), b"42");
}

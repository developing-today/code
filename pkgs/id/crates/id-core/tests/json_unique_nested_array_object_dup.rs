//! ABI drift audit (2026-12-27): pure safe Rust unit test verifying
//! `parse_json_without_duplicate_keys` rejects duplicate keys in nested objects and arrays;
//! contains zero `unsafe` blocks, zero FFI exports, and zero Roc host ABI shims. Checked
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`; zero ABI drift observed (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::json_unique::parse_json_without_duplicate_keys;

#[test]
fn nested_object_and_array_element_duplicate_keys_are_rejected() {
    for raw in [
        r#"{"outer":{"k":1,"k":2}}"#,
        r#"{"list":[{"ok":1},{"dup":true,"dup":false}]}"#,
        r#"[[[{"deep":1,"deep":2}]]]"#,
    ] {
        let err = parse_json_without_duplicate_keys(raw).unwrap_err();
        assert!(
            err.to_string().contains("duplicate JSON object key"),
            "{raw} -> {err}"
        );
    }
}

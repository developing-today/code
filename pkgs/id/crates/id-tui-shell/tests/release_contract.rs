#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::release::verify_module_info;
use serde_json::json;

#[test]
fn verify_module_info_returns_none_when_no_module_build_present() {
    let frame = json!({
        "type": "module_info",
        "active_module_hash": null
    });
    let res = verify_module_info(&frame).unwrap();
    assert!(res.is_none());
}

#[test]
fn verify_module_info_rejects_malformed_module_build_object() {
    let frame = json!({
        "type": "module_info",
        "active_module_hash": "not-a-valid-release",
        "active_module_provenance": {
            "module_hash": "not-a-valid-release"
        }
    });
    let outcome = verify_module_info(&frame);
    assert!(outcome.is_err() || outcome.unwrap().is_none());
}

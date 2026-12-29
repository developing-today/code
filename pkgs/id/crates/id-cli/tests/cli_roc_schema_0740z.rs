//! Cross-platform Roc schema codegen parity tests for `id_cli::schema_roc`
//! covering deterministic scalar record emission, fail-closed rejection of
//! optional/lossy/unbounded/keyword fields, and root schema invariants.
//!
//! Refs #4411.

use anyhow::Result;
use id_cli::schema_roc::generate;
use serde_json::json;

#[test]
fn generates_deterministic_sorted_roc_record_for_required_scalars() -> Result<()> {
    let schema = json!({
        "title": "WorldStatus",
        "type": "object",
        "properties": {
            "online": { "type": "boolean" },
            "peerCount": {
                "type": "integer",
                "minimum": i64::MIN,
                "maximum": i64::MAX
            },
            "worldName": { "type": "string" }
        },
        "required": ["worldName", "peerCount", "online"],
        "additionalProperties": false
    });

    let roc = generate(&schema)?;
    assert!(roc.starts_with("WorldStatus : {\n"));
    assert!(roc.contains("    online : Bool,"));
    assert!(roc.contains("    worldName : Str"));
    assert!(roc.ends_with("}\n"));

    // Verify deterministic output regardless of required-array permutation.
    let reordered = json!({
        "title": "WorldStatus",
        "type": "object",
        "properties": {
            "worldName": { "type": "string" },
            "online": { "type": "boolean" },
            "peerCount": {
                "type": "integer",
                "minimum": i64::MIN,
                "maximum": i64::MAX
            }
        },
        "required": ["online", "worldName", "peerCount"],
        "additionalProperties": false
    });
    assert_eq!(generate(&reordered)?, roc);
    Ok(())
}

#[test]
fn refuses_optional_lossy_unbounded_and_keyword_fields_fail_closed() {
    let optional_field = json!({
        "title": "Config",
        "type": "object",
        "properties": { "name": { "type": "string" } },
        "required": [],
        "additionalProperties": false
    });
    assert!(generate(&optional_field).is_err());

    let lossy_constraint = json!({
        "title": "Config",
        "type": "object",
        "properties": { "name": { "type": "string", "minLength": 1 } },
        "required": ["name"],
        "additionalProperties": false
    });
    assert!(generate(&lossy_constraint).is_err());

    let unbounded_int = json!({
        "title": "Config",
        "type": "object",
        "properties": { "count": { "type": "integer" } },
        "required": ["count"],
        "additionalProperties": false
    });
    assert!(generate(&unbounded_int).is_err());

    let keyword_field = json!({
        "title": "Config",
        "type": "object",
        "properties": { "when": { "type": "string" } },
        "required": ["when"],
        "additionalProperties": false
    });
    assert!(generate(&keyword_field).is_err());

    let open_object = json!({
        "title": "Config",
        "type": "object",
        "properties": { "name": { "type": "string" } },
        "required": ["name"],
        "additionalProperties": true
    });
    assert!(generate(&open_object).is_err());

    let builtin_title = json!({
        "title": "Str",
        "type": "object",
        "properties": { "name": { "type": "string" } },
        "required": ["name"],
        "additionalProperties": false
    });
    assert!(generate(&builtin_title).is_err());
}

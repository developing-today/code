//! Pure, fail-closed JSON Schema to Roc source generation.

use anyhow::{Result, bail};
use serde_json::Value;

/// Generate a Roc record type from the supported JSON Schema subset.
///
/// This initial compiler slice accepts one titled object with only required,
/// flat primitive fields. It does not infer optionality or flatten unsupported
/// JSON Schema constructs.
pub fn generate(schema: &Value) -> Result<String> {
    let _ = schema;
    bail!("schema-to-Roc generation is not implemented")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::generate;
    use serde_json::json;

    #[test]
    fn generates_a_deterministic_required_scalar_record() {
        let schema = json!({
            "title": "Person",
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "age": { "type": "integer" },
                "active": { "type": "boolean" }
            },
            "required": ["name", "age", "active"],
            "additionalProperties": false
        });

        let generated = generate(&schema).unwrap();

        assert_eq!(
            generated,
            "Person : {\n    active : Bool,\n    age : I64,\n    name : Str\n}\n"
        );
    }

    #[test]
    fn refuses_optional_fields() {
        let schema = json!({
            "title": "Person",
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": [],
            "additionalProperties": false
        });

        assert!(generate(&schema).is_err());
    }
}

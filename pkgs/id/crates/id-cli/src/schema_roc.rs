//! Pure, fail-closed JSON Schema to Roc source generation.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value};

const ROOT_KEYS: &[&str] = &[
    "$schema",
    "additionalProperties",
    "properties",
    "required",
    "title",
    "type",
];

/// Generate a Roc record type from the supported JSON Schema subset.
///
/// This initial compiler slice accepts one titled object with only required,
/// flat primitive fields. It does not infer optionality or flatten unsupported
/// JSON Schema constructs.
pub fn generate(schema: &Value) -> Result<String> {
    let object = schema
        .as_object()
        .context("schema-to-Roc expects a JSON object schema")?;
    reject_unknown_keys(object, ROOT_KEYS, "object schema")?;

    let title = object
        .get("title")
        .and_then(Value::as_str)
        .context("object schema requires a string title")?;
    ensure!(
        is_roc_type_identifier(title),
        "title is not a Roc type identifier: {title:?}"
    );
    ensure!(
        object.get("type").and_then(Value::as_str) == Some("object"),
        "schema-to-Roc supports only type=object"
    );
    ensure!(
        object.get("additionalProperties") == Some(&Value::Bool(false)),
        "object schema must set additionalProperties to false"
    );

    let properties = object
        .get("properties")
        .and_then(Value::as_object)
        .context("object schema requires a properties object")?;
    ensure!(
        !properties.is_empty(),
        "object schema must declare at least one property"
    );

    let required_values = object
        .get("required")
        .and_then(Value::as_array)
        .context("object schema requires an explicit required array")?;
    let required = required_values
        .iter()
        .map(|value| value.as_str().context("required entries must be strings"))
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        required.len() == required_values.len(),
        "required array contains a duplicate property"
    );
    for name in properties.keys() {
        ensure!(
            required.contains(name.as_str()),
            "optional properties are not supported: {name:?}"
        );
    }
    for name in &required {
        ensure!(
            properties.contains_key(*name),
            "required property has no schema: {name:?}"
        );
    }

    let mut fields = properties.iter().collect::<Vec<_>>();
    fields.sort_by(|(left, _), (right, _)| left.cmp(right));

    let mut generated = format!("{title} : {{\n");
    for (index, (name, property)) in fields.iter().enumerate() {
        ensure!(
            is_roc_field_identifier(name),
            "property name is not a supported Roc field identifier: {name:?}"
        );
        let property = property
            .as_object()
            .with_context(|| format!("property {name:?} must be a schema object"))?;
        reject_unknown_keys(property, &["type"], &format!("property {name:?}"))?;
        let schema_type = property
            .get("type")
            .and_then(Value::as_str)
            .with_context(|| format!("property {name:?} requires one scalar type"))?;
        let roc_type = match schema_type {
            "boolean" => "Bool",
            "integer" => "I64",
            "number" => "F64",
            "string" => "Str",
            other => bail!("unsupported JSON Schema type {other:?} for property {name:?}"),
        };
        let comma = if index + 1 == fields.len() { "" } else { "," };
        generated.push_str(&format!("    {name} : {roc_type}{comma}\n"));
    }
    generated.push_str("}\n");
    Ok(generated)
}

fn reject_unknown_keys(object: &Map<String, Value>, allowed: &[&str], context: &str) -> Result<()> {
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        bail!("{context} uses unsupported keyword {key:?}");
    }
    Ok(())
}

fn is_roc_type_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_uppercase())
        && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn is_roc_field_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase())
        && chars.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
        && !matches!(
            name,
            "as" | "else"
                | "expect"
                | "for"
                | "has"
                | "if"
                | "import"
                | "in"
                | "is"
                | "let"
                | "match"
                | "module"
                | "package"
                | "return"
                | "try"
                | "when"
                | "where"
                | "with"
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::generate;
    use serde_json::{Value, json};

    #[test]
    fn generates_a_deterministic_required_scalar_record() {
        let schema: Value = serde_json::from_str(
            r#"{
                "title": "Person",
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "age": { "type": "integer" },
                    "active": { "type": "boolean" },
                    "score": { "type": "number" }
                },
                "required": ["name", "age", "active", "score"],
                "additionalProperties": false
            }"#,
        )
        .unwrap();

        let generated = generate(&schema).unwrap();

        assert_eq!(
            generated,
            "Person : {\n    active : Bool,\n    age : I64,\n    name : Str,\n    score : F64\n}\n"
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

    #[test]
    fn refuses_field_constraints_that_would_be_lost() {
        let schema = json!({
            "title": "Person",
            "type": "object",
            "properties": { "age": { "type": "integer", "minimum": 0 } },
            "required": ["age"],
            "additionalProperties": false
        });

        assert!(generate(&schema).is_err());
    }

    #[test]
    fn refuses_roc_keywords_as_field_names() {
        let schema = json!({
            "title": "Person",
            "type": "object",
            "properties": { "match": { "type": "string" } },
            "required": ["match"],
            "additionalProperties": false
        });

        assert!(generate(&schema).is_err());
    }
}

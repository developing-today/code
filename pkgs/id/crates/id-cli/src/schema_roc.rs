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

const ROC_BUILTIN_TYPES: &[&str] = &[
    "Bool", "Box", "Dec", "Dict", "F32", "F64", "I128", "I16", "I32", "I64", "I8", "List", "Num",
    "Result", "Set", "Str", "Task", "Try", "U128", "U16", "U32", "U64", "U8",
];

/// Generate a Roc record type from the supported JSON Schema subset.
///
/// This initial compiler slice accepts one titled object with only required,
/// flat string/boolean fields and signed-64-bit integer fields explicitly
/// bounded to the full `I64` range. It refuses unbounded integers and JSON
/// numbers, whose value domains are wider than these Roc representations.
/// Generated types describe representation; they are not JSON validators.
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
        "title is not a supported Roc type identifier: {title:?}"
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
        let schema_type = property
            .get("type")
            .and_then(Value::as_str)
            .with_context(|| format!("property {name:?} requires one scalar type"))?;
        let roc_type = match schema_type {
            "boolean" => {
                reject_unknown_keys(property, &["type"], &format!("property {name:?}"))?;
                "Bool"
            }
            "integer" => {
                reject_unknown_keys(
                    property,
                    &["maximum", "minimum", "type"],
                    &format!("property {name:?}"),
                )?;
                ensure!(
                    property.get("minimum").and_then(Value::as_i64) == Some(i64::MIN)
                        && property.get("maximum").and_then(Value::as_i64) == Some(i64::MAX),
                    "integer property {name:?} must be bounded to the full I64 range"
                );
                "I64"
            }
            "string" => {
                reject_unknown_keys(property, &["type"], &format!("property {name:?}"))?;
                "Str"
            }
            "number" => bail!(
                "JSON Schema number is not representable without precision loss: property {name:?}"
            ),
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
        && !ROC_BUILTIN_TYPES.contains(&name)
}

fn is_roc_field_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase())
        && chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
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
                    "age": {
                        "type": "integer",
                        "minimum": -9223372036854775808,
                        "maximum": 9223372036854775807
                    },
                    "active": { "type": "boolean" },
                    "userName": { "type": "string" }
                },
                "required": ["name", "age", "active", "userName"],
                "additionalProperties": false
            }"#,
        )
        .unwrap();

        let generated = generate(&schema).unwrap();

        assert_eq!(
            generated,
            "Person : {\n    active : Bool,\n    age : I64,\n    name : Str,\n    userName : Str\n}\n"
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
            "properties": { "name": { "type": "string", "minLength": 1 } },
            "required": ["name"],
            "additionalProperties": false
        });

        assert!(generate(&schema).is_err());
    }

    #[test]
    fn refuses_unbounded_integers_and_numbers() {
        let unbounded_integer = json!({
            "title": "Person",
            "type": "object",
            "properties": { "age": { "type": "integer" } },
            "required": ["age"],
            "additionalProperties": false
        });
        let number = json!({
            "title": "Person",
            "type": "object",
            "properties": { "score": { "type": "number" } },
            "required": ["score"],
            "additionalProperties": false
        });

        assert!(generate(&unbounded_integer).is_err());
        assert!(generate(&number).is_err());
    }

    #[test]
    fn refuses_builtin_type_names_and_accepts_mixed_case_fields() {
        for title in ["Bool", "Str", "I64", "F64", "Dec", "Num", "List", "Result"] {
            let builtin_name = json!({
                "title": title,
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false
            });
            assert!(
                generate(&builtin_name).is_err(),
                "{title} must not shadow a Roc type"
            );
        }

        let mixed_case_field = json!({
            "title": "Person",
            "type": "object",
            "properties": { "createdAt": { "type": "string" } },
            "required": ["createdAt"],
            "additionalProperties": false
        });
        assert_eq!(
            generate(&mixed_case_field).unwrap(),
            "Person : {\n    createdAt : Str\n}\n"
        );
    }

    #[test]
    fn refuses_invalid_root_and_duplicate_required_names() {
        let no_closed_properties = json!({
            "title": "Person",
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["name"]
        });
        let duplicate_required = json!({
            "title": "Person",
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["name", "name"],
            "additionalProperties": false
        });
        let union_type = json!({
            "title": "Person",
            "type": ["object", "null"],
            "properties": { "name": { "type": "string" } },
            "required": ["name"],
            "additionalProperties": false
        });

        assert!(generate(&no_closed_properties).is_err());
        assert!(generate(&duplicate_required).is_err());
        assert!(generate(&union_type).is_err());
    }

    #[test]
    fn refuses_unknown_schema_and_property_shapes() {
        let unsupported_root_key = json!({
            "title": "Person",
            "type": "object",
            "description": "not emitted by this generator",
            "properties": { "name": { "type": "string" } },
            "required": ["name"],
            "additionalProperties": false
        });
        let required_name_missing_from_properties = json!({
            "title": "Person",
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["age"],
            "additionalProperties": false
        });
        let nested_property = json!({
            "title": "Person",
            "type": "object",
            "properties": { "address": { "type": "object" } },
            "required": ["address"],
            "additionalProperties": false
        });
        let invalid_field_name = json!({
            "title": "Person",
            "type": "object",
            "properties": { "9lives": { "type": "string" } },
            "required": ["9lives"],
            "additionalProperties": false
        });

        for schema in [
            unsupported_root_key,
            required_name_missing_from_properties,
            nested_property,
            invalid_field_name,
        ] {
            assert!(
                generate(&schema).is_err(),
                "unsupported schema should be refused: {schema}"
            );
        }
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

//! Structural input for regenerating the research catalogue.
//! Run `cargo run -p id-caps --example export_provider_catalogue` in the ID workspace.
//! This does not claim target availability and does not overwrite historical evidence.

use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_CATALOG_ENTRIES, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, ProviderBound, ProviderKind, ProviderManifest, ProviderSide,
    RequiredScope,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Write},
};

fn argument_schema(schema: ArgumentSchema) -> Value {
    match schema {
        ArgumentSchema::JsonObject(fields) => json!({
            "type": "object",
            "fields": fields.iter().map(|field| json!({
                "name": field.name,
                "required": field.required,
                "type": match field.value_type {
                    ArgumentType::String => "string",
                    ArgumentType::UnsignedInteger => "unsigned_integer",
                    ArgumentType::Object => "object",
                    ArgumentType::Array => "array",
                },
            })).collect::<Vec<_>>(),
        }),
        ArgumentSchema::Subscription(spec) => json!({"type": "subscription", "syntax": spec}),
        ArgumentSchema::NotApplicable => json!({"type": "not_applicable"}),
    }
}

fn bound_value(bound: ProviderBound) -> Value {
    match bound {
        ProviderBound::ArgsBytes(n) => json!({"type": "args_bytes", "value": n}),
        ProviderBound::Items(n) => json!({"type": "items", "value": n}),
        ProviderBound::IdentifierBytes(n) => json!({"type": "identifier_bytes", "value": n}),
        ProviderBound::ResponseBytes(n) => json!({"type": "response_bytes", "value": n}),
        ProviderBound::HorizonMillis(n) => json!({"type": "horizon_ms", "value": n}),
        ProviderBound::WorldLimit(name) => json!({"type": "world_limit", "name": name}),
    }
}

fn rows<'a>(entries: impl IntoIterator<Item = &'a ProviderManifest>) -> io::Result<Vec<Value>> {
    let mut names = BTreeSet::new();
    entries
        .into_iter()
        .map(|entry| {
            if !names.insert(entry.name) {
                return Err(io::Error::other(format!(
                    "duplicate provider: {}",
                    entry.name
                )));
            }
            Ok(json!({
                "name": entry.name,
                "version": entry.version,
                "kind": match entry.kind {
                    ProviderKind::Request => "request",
                    ProviderKind::Subscription => "subscription",
                    ProviderKind::Event => "event",
                    ProviderKind::PlatformModule => "platform_module",
                },
                "class": entry.class,
                "side": match entry.side {
                    ProviderSide::Host => "host",
                    ProviderSide::Client => "client",
                },
                "default_ceiling": match entry.default_ceiling {
                    DefaultCeiling::Included => "included",
                    DefaultCeiling::Excluded => "excluded",
                },
                "required_scope": match entry.required_scope {
                    RequiredScope::Join => "join",
                    RequiredScope::Chat => "chat",
                    RequiredScope::ChatRead => "chat_read",
                },
                "arguments": argument_schema(entry.argument_schema),
                "bounds": entry.bounds.iter().copied().map(bound_value).collect::<Vec<_>>(),
            }))
        })
        .collect()
}

fn production_rows() -> io::Result<Vec<Value>> {
    rows(
        PRODUCTION_CATALOG_ENTRIES
            .iter()
            .chain(CLIENT_CATALOG_ENTRIES),
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(
        &mut out,
        &json!({
            "format": "id.provider-catalogue.structure.v1",
            "providers": production_rows()?,
        }),
    )?;
    writeln!(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_caps::world_caps::{CATALOG_ENTRIES, MAX_CLIENT_FILE_READ_BYTES};

    #[test]
    fn export_preserves_the_production_prefix_of_the_assembled_registry() {
        let exported = production_rows().unwrap();
        let names: Vec<_> = exported
            .iter()
            .map(|row| row["name"].as_str().unwrap())
            .collect();
        let assembled: Vec<_> = CATALOG_ENTRIES.iter().map(|entry| entry.name).collect();
        assert_eq!(
            names,
            assembled[..PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()]
        );
        assert!(!names.contains(&"RegistryProbe"));
        assert_eq!(production_rows().unwrap(), exported);
    }

    #[test]
    fn export_emits_resolved_request_fields_and_client_bounds_without_support_claims() {
        let exported = production_rows().unwrap();
        let schedule = exported
            .iter()
            .find(|row| row["name"] == "schedule.at")
            .unwrap();
        assert_eq!(schedule["kind"], "request");
        assert_eq!(schedule["side"], "host");
        assert!(
            schedule["arguments"]["fields"]
                .as_array()
                .unwrap()
                .contains(&json!({"name": "at", "type": "unsigned_integer", "required": true}))
        );
        let read = exported
            .iter()
            .find(|row| row["name"] == "client.file.read")
            .unwrap();
        assert_eq!(read["side"], "client");
        assert_eq!(read["default_ceiling"], "excluded");
        assert!(
            read["bounds"]
                .as_array()
                .unwrap()
                .contains(&json!({"type": "response_bytes", "value": MAX_CLIENT_FILE_READ_BYTES}))
        );
        assert!(read.get("targets").is_none());
    }

    #[test]
    fn export_refuses_duplicate_names() {
        let first = &PRODUCTION_CATALOG_ENTRIES[0];
        let error = rows([first, first]).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("duplicate provider: {}", first.name)
        );
    }
}

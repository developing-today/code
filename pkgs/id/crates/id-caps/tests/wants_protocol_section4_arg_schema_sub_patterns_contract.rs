//! Contract tests for `WANTS_PROTOCOL.md` §4 (`## 4. Production Catalog`):
//! exact `ArgumentSchema` partition across all 97 host + 2 client catalog
//! entries, exact `ArgumentSchema::Subscription` syntax strings for all 5
//! subscription providers, `ProviderArgument` naming/uniqueness invariants,
//! and core protocol request argument schemas.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderArgument, ProviderKind,
};

fn assert_json_object_args(
    cap_name: &str,
    expected: &[(&str, ArgumentType, bool)],
) -> Result<(), String> {
    let manifest = PROVIDER_REGISTRY
        .get(cap_name)
        .ok_or_else(|| format!("missing manifest in PROVIDER_REGISTRY for {cap_name}"))?;
    let ArgumentSchema::JsonObject(args) = manifest.argument_schema else {
        return Err(format!(
            "expected ArgumentSchema::JsonObject for {cap_name}, got {:?}",
            manifest.argument_schema
        ));
    };
    let actual: Vec<(&str, ArgumentType, bool)> = args
        .iter()
        .map(|arg: &ProviderArgument| (arg.name, arg.value_type, arg.required))
        .collect();
    if actual != expected {
        return Err(format!(
            "argument schema mismatch for {cap_name}: got {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

#[test]
fn section4_all_five_subscription_providers_pin_exact_subscription_schema_patterns()
-> Result<(), String> {
    let expected_patterns = [
        ("time.tick", "time.tick:<positive-milliseconds>"),
        ("players", "players"),
        ("loc.watch", "loc.watch:<positive-milliseconds>"),
        ("speech.capture", "speech.capture"),
        ("ipc.subscribe", "ipc.subscribe"),
        ("boards", "boards"),
        ("chat", "chat"),
        ("feed", "feed"),
        ("issues", "issues"),
        ("media", "media"),
        ("notes", "notes"),
    ];

    let mut actual_subs = Vec::new();
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        if entry.kind == ProviderKind::Subscription {
            match entry.argument_schema {
                ArgumentSchema::Subscription(pattern) => actual_subs.push((entry.name, pattern)),
                other => {
                    return Err(format!(
                        "subscription provider {} must use ArgumentSchema::Subscription, got {other:?}",
                        entry.name
                    ));
                }
            }
        }
    }

    assert_eq!(actual_subs, expected_patterns);
    Ok(())
}

#[test]
fn section4_argument_schema_partition_matches_exact_97_host_plus_2_client_counts()
-> Result<(), String> {
    let mut host_sub = 0_usize;
    let mut host_not_applicable_event = 0_usize;
    let mut host_not_applicable_pm = 0_usize;
    let mut host_req_zero_arg = 0_usize;
    let mut host_req_parameterized = 0_usize;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match (entry.kind, entry.argument_schema) {
            (ProviderKind::Subscription, ArgumentSchema::Subscription(_)) => host_sub += 1,
            (ProviderKind::Event, ArgumentSchema::NotApplicable) => {
                host_not_applicable_event += 1;
            }
            (ProviderKind::PlatformModule, ArgumentSchema::NotApplicable) => {
                host_not_applicable_pm += 1;
            }
            (ProviderKind::Request, ArgumentSchema::JsonObject(args)) => {
                if args.is_empty() {
                    host_req_zero_arg += 1;
                } else {
                    host_req_parameterized += 1;
                }
            }
            (kind, schema) => {
                return Err(format!(
                    "unexpected (kind, schema) pair for host entry {}: ({kind:?}, {schema:?})",
                    entry.name
                ));
            }
        }
    }

    assert_eq!(host_sub, 11);
    assert_eq!(host_not_applicable_event, 1);
    assert_eq!(host_not_applicable_pm, 13);
    assert_eq!(host_req_zero_arg, 46);
    assert_eq!(host_req_parameterized, 39);
    assert_eq!(
        host_sub
            + host_not_applicable_event
            + host_not_applicable_pm
            + host_req_zero_arg
            + host_req_parameterized,
        PRODUCTION_CATALOG_ENTRIES.len()
    );

    let mut client_req_parameterized = 0_usize;
    for entry in CLIENT_CATALOG_ENTRIES {
        match (entry.kind, entry.argument_schema) {
            (ProviderKind::Request, ArgumentSchema::JsonObject(args)) if !args.is_empty() => {
                client_req_parameterized += 1;
            }
            (kind, schema) => {
                return Err(format!(
                    "unexpected (kind, schema) pair for client entry {}: ({kind:?}, {schema:?})",
                    entry.name
                ));
            }
        }
    }
    assert_eq!(client_req_parameterized, 2);

    Ok(())
}

#[test]
fn section4_all_request_argument_names_are_unique_snake_case_and_core_schemas_match()
-> Result<(), String> {
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        if let ArgumentSchema::JsonObject(args) = entry.argument_schema {
            let mut seen = BTreeSet::new();
            for arg in args {
                assert!(
                    !arg.name.is_empty(),
                    "empty argument name in provider {}",
                    entry.name
                );
                assert!(
                    arg.name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "non-snake_case argument {:?} in provider {}",
                    arg.name,
                    entry.name
                );
                assert!(
                    seen.insert(arg.name),
                    "duplicate argument {:?} in provider {}",
                    arg.name,
                    entry.name
                );
            }
        }
    }

    // Core runtime and client request schemas pinned to authoritative catalog definitions.
    assert_json_object_args("chat.say", &[("text", ArgumentType::String, true)])?;
    assert_json_object_args(
        "chat.history",
        &[("count", ArgumentType::UnsignedInteger, false)],
    )?;
    assert_json_object_args(
        "records.read",
        &[
            ("prefix", ArgumentType::String, false),
            ("after", ArgumentType::String, false),
        ],
    )?;
    assert_json_object_args("kv.get", &[("key", ArgumentType::String, true)])?;
    assert_json_object_args(
        "kv.set",
        &[
            ("key", ArgumentType::String, true),
            ("value", ArgumentType::Object, true),
        ],
    )?;
    assert_json_object_args("kv.delete", &[("key", ArgumentType::String, true)])?;
    assert_json_object_args("blob.put", &[("data", ArgumentType::String, true)])?;
    assert_json_object_args("blob.get", &[("hash", ArgumentType::String, true)])?;
    assert_json_object_args("blob.delete", &[("hash", ArgumentType::String, true)])?;
    assert_json_object_args(
        "schedule.at",
        &[
            ("id", ArgumentType::String, true),
            ("at", ArgumentType::UnsignedInteger, true),
            ("interval_ms", ArgumentType::UnsignedInteger, false),
            ("count", ArgumentType::UnsignedInteger, false),
            ("world", ArgumentType::String, false),
        ],
    )?;
    assert_json_object_args("schedule.cancel", &[("id", ArgumentType::String, true)])?;
    assert_json_object_args("http.fetch", &[("url", ArgumentType::String, true)])?;
    assert_json_object_args("notify", &[("text", ArgumentType::String, true)])?;
    assert_json_object_args("client.file.read", &[("path", ArgumentType::String, true)])?;
    assert_json_object_args(
        "client.notify",
        &[("head", ArgumentType::UnsignedInteger, false)],
    )?;

    Ok(())
}

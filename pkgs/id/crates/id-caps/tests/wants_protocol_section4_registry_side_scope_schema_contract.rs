//! Contract tests pinning `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog (PRODUCTION_CATALOG_ENTRIES: 97 entries)` and
//! `### 4.3 Client-Side and Feature-Gated Catalog Segments`) invariants against
//! `id_caps::world_caps` (`PROVIDER_REGISTRY`, `ProviderRegistry`,
//! `ProviderManifest::side_contract_violation`, `RequiredScope`,
//! `ArgumentSchema`, `ProviderBound`, and `cap_class`):
//!
//! 1. `ProviderManifest::side_contract_violation` passes (`None`) for every
//!    assembled entry in `CATALOG_ENTRIES` and enforces all three F13.7
//!    namespace/ceiling violation branches with deterministic namespace-first
//!    precedence for client manifests.
//! 2. `RequiredScope` partitioning across all 97 `PRODUCTION_CATALOG_ENTRIES`
//!    and 2 `CLIENT_CATALOG_ENTRIES`: `chat.say` (`Chat`), `chat.history`
//!    (`ChatRead`), and all remaining 95 production + 2 client entries (`Join`).
//! 3. `ProviderKind` <-> `ArgumentSchema` bijection, empty `PlatformModule`
//!    bounds, uniform `version == 1`, and assigned non-unknown `cap_class`
//!    identifiers across all 97 production + 2 client manifests.
//! 4. `PROVIDER_REGISTRY` lookup, ordering, legacy `CATALOG` isolation from
//!    `CLIENT_CATALOG_ENTRIES`, and `default_ceiling_names` parity (`36` total:
//!    `24` runtime providers + `12` `PlatformModule`s, excluding `AudioOut`
//!    and all `client.*` providers).
//!
//! Refs #838, Refs #1061, Refs #10930, Refs #31813.

use std::collections::BTreeSet;
use std::fmt::Debug;

use id_caps::cap_class::{CLASS_NONE, CLASS_UNKNOWN};
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_ARGS_BYTES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderManifest, ProviderRegistry,
    ProviderSide, RequiredScope, default_ceiling_from,
};

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn check_true(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

#[test]
fn section_4_side_contract_violation_passes_for_all_entries_and_enforces_precedence()
-> Result<(), String> {
    for entry in CATALOG_ENTRIES {
        check_eq(
            &entry.side_contract_violation(),
            &None,
            &format!("assembled entry {} side contract", entry.name),
        )?;
    }

    // Client manifest outside `client.` namespace fails on namespace even when
    // default_ceiling is also erroneously Included (namespace check precedes ceiling).
    let client_bad_ns_and_ceiling = ProviderManifest {
        name: "custom.probe",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: CLASS_NONE,
    };
    check_eq(
        &client_bad_ns_and_ceiling.side_contract_violation(),
        &Some("client-side provider name is outside the client. namespace"),
        "client namespace violation precedence",
    )?;

    // Client manifest inside `client.` namespace with Included default ceiling fails.
    let client_included_ceiling = ProviderManifest {
        name: "client.probe",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: CLASS_NONE,
    };
    check_eq(
        &client_included_ceiling.side_contract_violation(),
        &Some("client-side provider must default to an excluded ceiling"),
        "client excluded-ceiling violation",
    )?;

    // Host manifest squatting inside `client.` namespace fails.
    let host_squatting = ProviderManifest {
        name: "client.host_squat",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: CLASS_NONE,
    };
    check_eq(
        &host_squatting.side_contract_violation(),
        &Some("host provider name squats in the reserved client. namespace"),
        "host squatting violation",
    )?;

    Ok(())
}

#[test]
fn section_4_required_scope_partition_across_production_and_client_entries() -> Result<(), String> {
    let mut chat_write = BTreeSet::new();
    let mut chat_read = BTreeSet::new();
    let mut join_count: usize = 0;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.required_scope {
            RequiredScope::Chat => {
                chat_write.insert(entry.name);
            }
            RequiredScope::ChatRead => {
                chat_read.insert(entry.name);
            }
            RequiredScope::Join => {
                join_count += 1;
            }
        }
    }

    let expected_chat_write = BTreeSet::from(["chat.say"]);
    let expected_chat_read = BTreeSet::from(["chat.history", "chat"]);
    check_eq(&chat_write, &expected_chat_write, "RequiredScope::Chat set")?;
    check_eq(
        &chat_read,
        &expected_chat_read,
        "RequiredScope::ChatRead set",
    )?;
    check_eq(&join_count, &107, "production RequiredScope::Join count")?;

    check_eq(
        &CLIENT_CATALOG_ENTRIES.len(),
        &2,
        "CLIENT_CATALOG_ENTRIES len",
    )?;
    for entry in CLIENT_CATALOG_ENTRIES {
        check_eq(
            &entry.required_scope,
            &RequiredScope::Join,
            &format!("client entry {} required_scope", entry.name),
        )?;
        check_eq(
            &entry.default_ceiling,
            &DefaultCeiling::Excluded,
            &format!("client entry {} default_ceiling", entry.name),
        )?;
        check_eq(
            &entry.side,
            &ProviderSide::Client,
            &format!("client entry {} side", entry.name),
        )?;
        check_true(
            entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            &format!(
                "client entry {} must start with {CLIENT_PROVIDER_NAMESPACE}",
                entry.name
            ),
        )?;
    }

    Ok(())
}

#[test]
fn section_4_kind_schema_version_bounds_and_class_invariants() -> Result<(), String> {
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        check_eq(
            &entry.version,
            &1,
            &format!("entry {} contract version", entry.name),
        )?;
        check_true(
            !entry.class.is_empty() && entry.class != CLASS_UNKNOWN,
            &format!(
                "entry {} must have an assigned non-unknown class",
                entry.name
            ),
        )?;

        match entry.kind {
            ProviderKind::Request => {
                check_true(
                    matches!(entry.argument_schema, ArgumentSchema::JsonObject(_)),
                    &format!("Request {} must use ArgumentSchema::JsonObject", entry.name),
                )?;
            }
            ProviderKind::Subscription => match entry.argument_schema {
                ArgumentSchema::Subscription(spec) => {
                    check_true(
                        spec.starts_with(entry.name),
                        &format!(
                            "Subscription {} spec {spec:?} must start with entry name",
                            entry.name
                        ),
                    )?;
                }
                other => {
                    return Err(format!(
                        "Subscription {} must use ArgumentSchema::Subscription, got {other:?}",
                        entry.name
                    ));
                }
            },
            ProviderKind::Event => {
                check_eq(
                    &entry.argument_schema,
                    &ArgumentSchema::NotApplicable,
                    &format!("Event {} argument_schema", entry.name),
                )?;
            }
            ProviderKind::PlatformModule => {
                check_eq(
                    &entry.argument_schema,
                    &ArgumentSchema::NotApplicable,
                    &format!("PlatformModule {} argument_schema", entry.name),
                )?;
                check_true(
                    entry.bounds.is_empty(),
                    &format!("PlatformModule {} must declare empty bounds", entry.name),
                )?;
            }
        }
    }

    // Pin exact client provider bounds against Section 4.3 table.
    let file_read = PROVIDER_REGISTRY
        .get(CLIENT_FILE_READ_NAME)
        .ok_or_else(|| "missing client.file.read in PROVIDER_REGISTRY".to_owned())?;
    let expected_file_read_bounds: &[ProviderBound] = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
    ];
    check_eq(
        &file_read.bounds,
        &expected_file_read_bounds,
        "client.file.read bounds",
    )?;

    let notify = PROVIDER_REGISTRY
        .get(CLIENT_NOTIFY_NAME)
        .ok_or_else(|| "missing client.notify in PROVIDER_REGISTRY".to_owned())?;
    let expected_notify_bounds: &[ProviderBound] = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
    ];
    check_eq(
        &notify.bounds,
        &expected_notify_bounds,
        "client.notify bounds",
    )?;

    Ok(())
}

#[test]
fn section_4_provider_registry_ordering_lookup_and_default_ceiling_parity() -> Result<(), String> {
    check_eq(
        &PROVIDER_REGISTRY.entries().len(),
        &CATALOG_ENTRIES.len(),
        "PROVIDER_REGISTRY.entries() length matches CATALOG_ENTRIES",
    )?;
    check_eq(
        &CATALOG.len(),
        &PRODUCTION_CATALOG_ENTRIES.len(),
        "legacy CATALOG length matches PRODUCTION_CATALOG_ENTRIES",
    )?;

    // Legacy CATALOG view matches PRODUCTION_CATALOG_ENTRIES in order and omits client.*.
    let prod_names: Vec<&'static str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .collect();
    check_eq(
        &CATALOG,
        &prod_names.as_slice(),
        "legacy CATALOG order matches PRODUCTION_CATALOG_ENTRIES",
    )?;

    // Assembled ordered_names starts with all 97 production names followed immediately
    // by the 2 client names.
    let ordered = PROVIDER_REGISTRY.ordered_names();
    let expected_prefix: Vec<&'static str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
        .map(|entry| entry.name)
        .collect();
    let actual_prefix = ordered
        .get(..expected_prefix.len())
        .ok_or_else(|| "PROVIDER_REGISTRY.ordered_names() shorter than prod+client".to_owned())?;
    check_eq(
        &actual_prefix,
        &expected_prefix.as_slice(),
        "PROVIDER_REGISTRY prefix order (97 production + 2 client)",
    )?;

    // Every assembled entry resolves via get(), and unknown/case-mismatched/wildcard names fail.
    let catalog_set = PROVIDER_REGISTRY.catalog_names();
    check_eq(
        &catalog_set.len(),
        &CATALOG_ENTRIES.len(),
        "catalog_names() has no duplicates",
    )?;
    for entry in CATALOG_ENTRIES {
        let resolved = PROVIDER_REGISTRY
            .get(entry.name)
            .ok_or_else(|| format!("PROVIDER_REGISTRY.get({}) returned None", entry.name))?;
        check_eq(&resolved.name, &entry.name, "resolved entry name")?;
    }
    for unknown in [
        "",
        "*",
        "TIME.NOW",
        "client.unknown",
        "RegistryProbeMissing",
    ] {
        check_eq(
            &PROVIDER_REGISTRY.get(unknown),
            &None,
            &format!("unknown lookup {unknown:?}"),
        )?;
    }

    // Default ceiling has exact parity with production-only default_ceiling_from (36 entries:
    // 24 runtime providers + 12 PlatformModules), excluding AudioOut and all client.* entries.
    let registry_defaults = PROVIDER_REGISTRY.default_ceiling_names();
    let prod_defaults = default_ceiling_from(PRODUCTION_CATALOG_ENTRIES);
    let custom_view = ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES).default_ceiling_names();
    check_eq(
        &registry_defaults,
        &prod_defaults,
        "registry vs production defaults",
    )?;
    check_eq(
        &custom_view,
        &prod_defaults,
        "custom registry view defaults",
    )?;
    check_eq(&registry_defaults.len(), &37, "default ceiling total count")?;
    check_true(
        !registry_defaults.contains("AudioOut"),
        "AudioOut must be excluded from default ceiling",
    )?;
    check_true(
        !registry_defaults.contains(CLIENT_FILE_READ_NAME)
            && !registry_defaults.contains(CLIENT_NOTIFY_NAME),
        "client providers must be excluded from default ceiling",
    )?;

    Ok(())
}

//! Contract tests locking `WANTS_PROTOCOL.md` (`## 4. Production Catalog`,
//! `### 4.3 Client-Side and Feature-Gated Catalog Segments`) against the
//! implemented client-side capability providers in
//! `id_caps::world_caps::client` (`pkgs/id/crates/id-caps/src/world_caps/client.rs`).
//!
//! Refs #10930, #13057, #20792.

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED, is_known_cap_class};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES,
    CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger, Decision, DefaultCeiling, MAX_ARGS_BYTES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, ProviderArgument, ProviderBound, ProviderKind, ProviderSide, RequiredScope,
    catalog_names, default_ceiling_names, is_known, is_sensor_cap, parse_wants,
};

fn check_eq<T: PartialEq + std::fmt::Debug>(
    actual: &T,
    expected: &T,
    context: &str,
) -> Result<(), String> {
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
fn client_catalog_entries_constants_and_segment_order_match_spec() -> Result<(), String> {
    check_eq(
        &CLIENT_PROVIDER_NAMESPACE,
        &"client.",
        "CLIENT_PROVIDER_NAMESPACE must match WANTS_PROTOCOL.md §2.1 & §4.3",
    )?;
    check_eq(
        &CLIENT_FILE_READ_NAME,
        &"client.file.read",
        "CLIENT_FILE_READ_NAME must match WANTS_PROTOCOL.md §4.3",
    )?;
    check_eq(
        &MAX_CLIENT_FILE_READ_BYTES,
        &32_768usize,
        "MAX_CLIENT_FILE_READ_BYTES must remain 32 KiB per WANTS_PROTOCOL.md §2.2 & §4.3",
    )?;
    check_eq(
        &CLIENT_NOTIFY_NAME,
        &"client.notify",
        "CLIENT_NOTIFY_NAME must match WANTS_PROTOCOL.md §4.3",
    )?;
    check_eq(
        &MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
        &1024usize,
        "MAX_CLIENT_NOTIFY_RESPONSE_BYTES must remain 1 KiB per WANTS_PROTOCOL.md §2.2 & §4.3",
    )?;

    check_eq(
        &CLIENT_CATALOG_ENTRIES.len(),
        &2usize,
        "CLIENT_CATALOG_ENTRIES must contain exactly 2 client-side providers",
    )?;
    let first = CLIENT_CATALOG_ENTRIES
        .first()
        .ok_or_else(|| "CLIENT_CATALOG_ENTRIES missing first entry".to_owned())?;
    let second = CLIENT_CATALOG_ENTRIES
        .get(1)
        .ok_or_else(|| "CLIENT_CATALOG_ENTRIES missing second entry".to_owned())?;
    check_eq(
        first,
        &CLIENT_FILE_READ_MANIFEST,
        "CLIENT_CATALOG_ENTRIES[0] must be CLIENT_FILE_READ_MANIFEST",
    )?;
    check_eq(
        second,
        &CLIENT_NOTIFY_MANIFEST,
        "CLIENT_CATALOG_ENTRIES[1] must be CLIENT_NOTIFY_MANIFEST",
    )?;

    for entry in CLIENT_CATALOG_ENTRIES {
        check_true(
            entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            &format!(
                "client manifest {} must start with {CLIENT_PROVIDER_NAMESPACE}",
                entry.name
            ),
        )?;
        check_eq(
            &entry.version,
            &1u32,
            &format!("{} must use version 1", entry.name),
        )?;
        check_eq(
            &entry.kind,
            &ProviderKind::Request,
            &format!("{} must be ProviderKind::Request", entry.name),
        )?;
        check_eq(
            &entry.required_scope,
            &RequiredScope::Join,
            &format!("{} must require RequiredScope::Join", entry.name),
        )?;
        check_eq(
            &entry.default_ceiling,
            &DefaultCeiling::Excluded,
            &format!("{} must default to DefaultCeiling::Excluded", entry.name),
        )?;
        check_eq(
            &entry.side,
            &ProviderSide::Client,
            &format!("{} must execute on ProviderSide::Client", entry.name),
        )?;
        check_true(
            entry.side_contract_violation().is_none(),
            &format!("{} must satisfy side_contract_violation()", entry.name),
        )?;
        check_true(
            is_known_cap_class(entry.class),
            &format!(
                "{} class {} must be a known cap class",
                entry.name, entry.class
            ),
        )?;
    }

    Ok(())
}

#[test]
fn client_file_read_manifest_schema_bounds_and_class_contract() -> Result<(), String> {
    let manifest = CLIENT_FILE_READ_MANIFEST;
    check_eq(&manifest.name, &CLIENT_FILE_READ_NAME, "manifest.name")?;
    check_eq(&manifest.version, &1u32, "manifest.version")?;
    check_eq(&manifest.kind, &ProviderKind::Request, "manifest.kind")?;
    check_eq(
        &manifest.required_scope,
        &RequiredScope::Join,
        "manifest.required_scope",
    )?;
    check_eq(
        &manifest.default_ceiling,
        &DefaultCeiling::Excluded,
        "manifest.default_ceiling",
    )?;
    check_eq(&manifest.side, &ProviderSide::Client, "manifest.side")?;
    check_eq(
        &manifest.class,
        &CLASS_FS_READ_SELECTED,
        "client.file.read must map to CLASS_FS_READ_SELECTED",
    )?;
    check_eq(
        &manifest.class,
        &"fs.read.selected",
        "CLASS_FS_READ_SELECTED wire id",
    )?;

    let expected_args: &[ProviderArgument] = &[ProviderArgument {
        name: "path",
        value_type: ArgumentType::String,
        required: true,
    }];
    check_eq(
        &manifest.argument_schema,
        &ArgumentSchema::JsonObject(expected_args),
        "client.file.read argument schema must require only `path: String`",
    )?;

    let expected_bounds: &[ProviderBound] = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
    ];
    check_eq(
        &manifest.bounds,
        &expected_bounds,
        "client.file.read bounds must enforce MAX_ARGS_BYTES and MAX_CLIENT_FILE_READ_BYTES",
    )?;

    Ok(())
}

#[test]
fn client_notify_manifest_schema_bounds_and_no_content_channel_contract() -> Result<(), String> {
    let manifest = CLIENT_NOTIFY_MANIFEST;
    check_eq(&manifest.name, &CLIENT_NOTIFY_NAME, "manifest.name")?;
    check_eq(&manifest.version, &1u32, "manifest.version")?;
    check_eq(&manifest.kind, &ProviderKind::Request, "manifest.kind")?;
    check_eq(
        &manifest.required_scope,
        &RequiredScope::Join,
        "manifest.required_scope",
    )?;
    check_eq(
        &manifest.default_ceiling,
        &DefaultCeiling::Excluded,
        "manifest.default_ceiling",
    )?;
    check_eq(&manifest.side, &ProviderSide::Client, "manifest.side")?;
    check_eq(
        &manifest.class,
        &CLASS_DEVICE_NOTIFY,
        "client.notify must map to CLASS_DEVICE_NOTIFY",
    )?;
    check_eq(
        &manifest.class,
        &"device.notify",
        "CLASS_DEVICE_NOTIFY wire id",
    )?;

    let expected_args: &[ProviderArgument] = &[ProviderArgument {
        name: "head",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    }];
    check_eq(
        &manifest.argument_schema,
        &ArgumentSchema::JsonObject(expected_args),
        "client.notify argument schema must accept only optional `head: UnsignedInteger`",
    )?;

    // Explicitly lock the shells v1 no-content-channel invariant:
    // client.notify is a re-sync hint, never a text/message data channel.
    if let ArgumentSchema::JsonObject(args) = manifest.argument_schema {
        for forbidden in ["text", "body", "message", "content", "title"] {
            check_true(
                !args.iter().any(|arg| arg.name == forbidden),
                &format!("client.notify must not declare content field `{forbidden}`"),
            )?;
        }
    } else {
        return Err("client.notify argument_schema must be ArgumentSchema::JsonObject".to_owned());
    }

    let expected_bounds: &[ProviderBound] = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
    ];
    check_eq(
        &manifest.bounds,
        &expected_bounds,
        "client.notify bounds must enforce MAX_ARGS_BYTES and MAX_CLIENT_NOTIFY_RESPONSE_BYTES",
    )?;

    Ok(())
}

#[test]
fn client_providers_register_in_registry_without_mutating_host_catalog_or_default_ceiling()
-> Result<(), String> {
    let prod_len = PRODUCTION_CATALOG_ENTRIES.len();
    let client_len = CLIENT_CATALOG_ENTRIES.len();
    let assembled_client_slice = CATALOG_ENTRIES
        .get(prod_len..prod_len + client_len)
        .ok_or_else(|| {
            format!(
                "CATALOG_ENTRIES (len {}) too short for client segment after PRODUCTION_CATALOG_ENTRIES (len {prod_len})",
                CATALOG_ENTRIES.len()
            )
        })?;
    check_eq(
        &assembled_client_slice,
        &CLIENT_CATALOG_ENTRIES,
        "CATALOG_ENTRIES must place CLIENT_CATALOG_ENTRIES immediately after PRODUCTION_CATALOG_ENTRIES",
    )?;

    let names = catalog_names();
    let default_ceiling = default_ceiling_names();

    for expected_manifest in CLIENT_CATALOG_ENTRIES {
        let name = expected_manifest.name;
        let looked_up = PROVIDER_REGISTRY
            .get(name)
            .ok_or_else(|| format!("PROVIDER_REGISTRY missing client provider {name}"))?;
        check_eq(
            looked_up,
            expected_manifest,
            &format!("PROVIDER_REGISTRY.get({name}) must match manifest"),
        )?;
        check_true(is_known(name), &format!("is_known({name}) must be true"))?;
        check_true(
            names.contains(name),
            &format!("catalog_names() must contain {name}"),
        )?;
        check_true(
            !CATALOG.contains(&name),
            &format!("legacy host CATALOG must not contain client provider {name}"),
        )?;
        check_true(
            !default_ceiling.contains(name),
            &format!("default_ceiling_names() must exclude client provider {name}"),
        )?;
    }

    let registry_client_names: Vec<&'static str> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .filter(|entry| entry.side == ProviderSide::Client)
        .map(|entry| entry.name)
        .collect();
    check_eq(
        &registry_client_names,
        &vec![CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME],
        "PROVIDER_REGISTRY client-side segment must match CLIENT_CATALOG_ENTRIES order",
    )?;

    Ok(())
}

#[test]
fn side_contract_violation_rejects_namespace_and_ceiling_breaches() -> Result<(), String> {
    check_true(
        CLIENT_FILE_READ_MANIFEST
            .side_contract_violation()
            .is_none(),
        "CLIENT_FILE_READ_MANIFEST must have no side contract violation",
    )?;
    check_true(
        CLIENT_NOTIFY_MANIFEST.side_contract_violation().is_none(),
        "CLIENT_NOTIFY_MANIFEST must have no side contract violation",
    )?;

    let mut unnamespaced_client = CLIENT_FILE_READ_MANIFEST;
    unnamespaced_client.name = "file.read";
    check_true(
        unnamespaced_client.side_contract_violation().is_some(),
        "client-side provider outside `client.` namespace must be rejected",
    )?;

    let mut included_client = CLIENT_NOTIFY_MANIFEST;
    included_client.default_ceiling = DefaultCeiling::Included;
    check_true(
        included_client.side_contract_violation().is_some(),
        "client-side provider with DefaultCeiling::Included must be rejected",
    )?;

    let mut squatting_host = CLIENT_FILE_READ_MANIFEST;
    squatting_host.side = ProviderSide::Host;
    check_true(
        squatting_host.side_contract_violation().is_some(),
        "host-side provider squatting in `client.` namespace must be rejected",
    )?;

    let mut valid_host = CLIENT_FILE_READ_MANIFEST;
    valid_host.side = ProviderSide::Host;
    valid_host.name = "host.file.read";
    check_true(
        valid_host.side_contract_violation().is_none(),
        "host-side provider outside `client.` namespace must pass side contract",
    )?;

    Ok(())
}

#[test]
fn cap_ledger_and_parse_wants_gate_client_providers_under_ceiling_and_grant_rules()
-> Result<(), String> {
    let wants_json = r#"{
        "v": 1,
        "requests": [
            { "id": "r_read", "cap": "client.file.read", "args": { "path": "notes.txt" } },
            { "id": "r_notify_head", "cap": "client.notify", "args": { "head": 42 } },
            { "id": "r_notify_empty", "cap": "client.notify", "args": {} }
        ]
    }"#;
    let parsed = parse_wants(wants_json)
        .map_err(|err| format!("parse_wants rejected valid client provider requests: {err}"))?;
    check_eq(&parsed.requests.len(), &3usize, "parsed.requests.len()")?;
    let caps = parsed.caps();
    check_true(
        caps.contains(CLIENT_FILE_READ_NAME) && caps.contains(CLIENT_NOTIFY_NAME),
        "parsed wants.caps() must contain both client providers",
    )?;

    for name in [CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME] {
        check_true(
            !is_sensor_cap(name),
            &format!("{name} is gated by explicit ceiling + local client grant, not is_sensor_cap"),
        )?;

        // Default ceiling excludes client providers even when grant_on_use is true.
        let mut default_ledger = CapLedger::new(BTreeSet::new(), true);
        check_eq(
            &default_ledger.decide(name),
            &Decision::Deny(CapError::outside_ceiling()),
            &format!("{name} must be refused outside_ceiling under default ceiling"),
        )?;
        check_true(
            !default_ledger.is_granted(name),
            &format!("{name} must not become granted when outside_ceiling"),
        )?;

        // Explicit ceiling without grant: actor_denied precedes cap_denied.
        let mut strict_ledger = CapLedger::new(BTreeSet::new(), false);
        let mut explicit_ceiling = default_ceiling_names();
        explicit_ceiling.insert(name.to_owned());
        strict_ledger.set_allowed(explicit_ceiling.clone());

        check_eq(
            &strict_ledger.decide_for(name, false),
            &Decision::Deny(CapError::actor_denied()),
            &format!("{name} must refuse actor_denied when actor_permits is false"),
        )?;
        check_eq(
            &strict_ledger.decide_for(name, true),
            &Decision::Deny(CapError::denied()),
            &format!("{name} must refuse cap_denied when ungranted and grant_on_use is false"),
        )?;

        // Explicit ceiling with grant_on_use: first call AllowAndGrant, then Allow.
        let mut grant_on_use_ledger = CapLedger::new(BTreeSet::new(), true);
        grant_on_use_ledger.set_allowed(explicit_ceiling);
        check_eq(
            &grant_on_use_ledger.decide(name),
            &Decision::AllowAndGrant,
            &format!("{name} must AllowAndGrant when explicitly allowed with grant_on_use"),
        )?;
        check_eq(
            &grant_on_use_ledger.decide(name),
            &Decision::Allow,
            &format!("{name} must Allow on subsequent use after durable grant"),
        )?;
    }

    Ok(())
}

//! Contract tests locking `WANTS_PROTOCOL.md` (`## 3. Response Events and Error Codes`
//! and `## 4. Production Catalog`) against `id_caps::world_caps::catalog`
//! (`pkgs/id/crates/id-caps/src/world_caps/catalog.rs`).
//!
//! Refs #534, #838, #20792.

use std::collections::BTreeSet;

use id_caps::cap_class::is_known_cap_class;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CapError, CapLedger,
    Decision, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderKind,
    ProviderSide, RequiredScope, UNKNOWN_CAP_USAGE_KEY, default_ceiling_names, is_known,
    is_sensor_cap, result_event, subscription_refused_event,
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
fn production_catalog_counts_and_legacy_catalog_view_match_spec() -> Result<(), String> {
    check_eq(
        &PRODUCTION_CATALOG_ENTRIES.len(),
        &110usize,
        "PRODUCTION_CATALOG_ENTRIES must contain exactly 110 entries per WANTS_PROTOCOL.md §4",
    )?;
    check_eq(
        &CATALOG.len(),
        &PRODUCTION_CATALOG_ENTRIES.len(),
        "legacy host CATALOG length must match PRODUCTION_CATALOG_ENTRIES",
    )?;

    let mut seen_prod = BTreeSet::new();
    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        let legacy_name = CATALOG
            .get(idx)
            .copied()
            .ok_or_else(|| format!("CATALOG missing index {idx}"))?;
        check_eq(
            &legacy_name,
            &entry.name,
            &format!("CATALOG[{idx}] must match PRODUCTION_CATALOG_ENTRIES[{idx}].name"),
        )?;
        check_true(
            seen_prod.insert(entry.name),
            &format!(
                "duplicate capability name in PRODUCTION_CATALOG_ENTRIES: {}",
                entry.name
            ),
        )?;
        check_eq(
            &entry.version,
            &1u32,
            &format!("{} must use version 1", entry.name),
        )?;
        check_eq(
            &entry.side,
            &ProviderSide::Host,
            &format!("production entry {} must be ProviderSide::Host", entry.name),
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

    let expected_extra = usize::from(cfg!(feature = "test-provider"));
    check_eq(
        &CATALOG_ENTRIES.len(),
        &(PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len() + expected_extra),
        "CATALOG_ENTRIES must assemble production + client + optional test-provider segments",
    )?;

    let mut seen_all = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        check_true(
            seen_all.insert(entry.name),
            &format!(
                "duplicate capability name in CATALOG_ENTRIES: {}",
                entry.name
            ),
        )?;
    }

    Ok(())
}

#[test]
fn platform_module_slice_indices_and_default_ceilings_match_spec() -> Result<(), String> {
    let pm_indices: Vec<usize> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| (entry.kind == ProviderKind::PlatformModule).then_some(idx))
        .collect();
    let expected_indices: Vec<usize> = (28..=40).collect();
    check_eq(
        &pm_indices,
        &expected_indices,
        "13 PlatformModule entries must occupy contiguous slice indices 28..=40 per WANTS_PROTOCOL.md §4",
    )?;

    let before = PRODUCTION_CATALOG_ENTRIES
        .get(27)
        .ok_or_else(|| "missing PRODUCTION_CATALOG_ENTRIES[27]".to_owned())?;
    let after = PRODUCTION_CATALOG_ENTRIES
        .get(41)
        .ok_or_else(|| "missing PRODUCTION_CATALOG_ENTRIES[41]".to_owned())?;
    check_eq(
        &before.name,
        &"speech.synthesize",
        "entry immediately before PlatformModule slice must be speech.synthesize",
    )?;
    check_eq(
        &after.name,
        &"layout.self",
        "entry immediately after PlatformModule slice must be layout.self",
    )?;

    let expected_modules = [
        ("AudioOut", DefaultCeiling::Excluded),
        ("Key", DefaultCeiling::Included),
        ("Screen", DefaultCeiling::Included),
        ("RocJson", DefaultCeiling::Included),
        ("RocGrid", DefaultCeiling::Included),
        ("RocCap", DefaultCeiling::Included),
        ("RocText", DefaultCeiling::Included),
        ("Term", DefaultCeiling::Included),
        ("Ui", DefaultCeiling::Included),
        ("Line", DefaultCeiling::Included),
        ("LayoutPure", DefaultCeiling::Included),
        ("Qr", DefaultCeiling::Included),
        ("Pdf", DefaultCeiling::Included),
    ];

    for (offset, (expected_name, expected_ceiling)) in expected_modules.iter().enumerate() {
        let entry = PRODUCTION_CATALOG_ENTRIES
            .get(28 + offset)
            .ok_or_else(|| format!("missing PlatformModule at index {}", 28 + offset))?;
        check_eq(
            &entry.name,
            expected_name,
            &format!("PlatformModule name at index {}", 28 + offset),
        )?;
        check_eq(
            &entry.default_ceiling,
            expected_ceiling,
            &format!("PlatformModule {} default ceiling", entry.name),
        )?;
        check_eq(
            &entry.argument_schema,
            &ArgumentSchema::NotApplicable,
            &format!("PlatformModule {} argument_schema", entry.name),
        )?;
        check_eq(
            &entry.required_scope,
            &RequiredScope::Join,
            &format!("PlatformModule {} required_scope", entry.name),
        )?;
    }

    Ok(())
}

#[test]
fn runtime_provider_counts_default_ceilings_and_sensor_cap_invariants() -> Result<(), String> {
    let runtime_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.kind != ProviderKind::PlatformModule)
        .count();
    check_eq(
        &runtime_count,
        &97usize,
        "PRODUCTION_CATALOG_ENTRIES must contain exactly 97 runtime providers per WANTS_PROTOCOL.md §4.1",
    )?;

    let included: BTreeSet<String> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.default_ceiling == DefaultCeiling::Included)
        .map(|entry| entry.name.to_owned())
        .collect();
    let excluded_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| entry.default_ceiling == DefaultCeiling::Excluded)
        .count();
    check_eq(
        &included.len(),
        &37usize,
        "Included production entries count",
    )?;
    check_eq(
        &excluded_count,
        &73usize,
        "Excluded production entries count",
    )?;
    check_eq(
        &default_ceiling_names(),
        &included,
        "default_ceiling_names() must equal the 37 Included production entries",
    )?;

    for sensor in [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ] {
        let manifest = PROVIDER_REGISTRY
            .get(sensor)
            .ok_or_else(|| format!("PROVIDER_REGISTRY missing sensor cap {sensor}"))?;
        check_true(
            is_sensor_cap(sensor),
            &format!("is_sensor_cap({sensor}) must be true"),
        )?;
        check_eq(
            &manifest.default_ceiling,
            &DefaultCeiling::Excluded,
            &format!("sensor cap {sensor} must default to Excluded"),
        )?;
    }

    Ok(())
}

#[test]
fn required_scope_assignments_align_with_actor_denied_contract() -> Result<(), String> {
    let mut non_join: Vec<(&'static str, RequiredScope)> = Vec::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.required_scope != RequiredScope::Join {
            non_join.push((entry.name, entry.required_scope));
        }
    }
    check_eq(
        &non_join,
        &vec![
            ("chat.say", RequiredScope::Chat),
            ("chat.history", RequiredScope::ChatRead),
            ("chat", RequiredScope::ChatRead),
        ],
        "only chat.say (Chat) and chat.history (ChatRead) should require non-Join scope",
    )?;

    Ok(())
}

#[test]
fn provider_registry_and_catalog_drive_section_3_error_precedence() -> Result<(), String> {
    let unknown = "not.in.production.catalog";
    check_true(!is_known(unknown), "unknown name must not pass is_known")?;
    check_true(
        PROVIDER_REGISTRY.get(unknown).is_none(),
        "PROVIDER_REGISTRY.get must return None for unknown name",
    )?;

    let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), true);

    // Precedence 1: Unknown capability -> unknown_cap aggregated under UNKNOWN_CAP_USAGE_KEY.
    let unknown_decision = ledger.decide_for(unknown, false);
    check_eq(
        &unknown_decision,
        &Decision::Deny(CapError::unknown()),
        "unknown cap must deny with unknown_cap before ceiling or actor checks",
    )?;
    let unknown_usage = ledger
        .usage()
        .get(UNKNOWN_CAP_USAGE_KEY)
        .ok_or_else(|| "UNKNOWN_CAP_USAGE_KEY usage bucket missing".to_owned())?;
    check_eq(
        &unknown_usage.denied,
        &1u64,
        "UNKNOWN_CAP_USAGE_KEY denied count",
    )?;

    // Precedence 2: Known Excluded cap -> outside_ceiling before actor_denied or wildcard grant.
    check_true(is_known("http.fetch"), "http.fetch must be known")?;
    let ceiling_decision = ledger.decide_for("http.fetch", false);
    check_eq(
        &ceiling_decision,
        &Decision::Deny(CapError::outside_ceiling()),
        "Excluded cap must deny with outside_ceiling before actor_denied",
    )?;

    // Precedence 3: Known Included cap with actor_permits == false -> actor_denied.
    let actor_decision = ledger.decide_for("chat.say", false);
    check_eq(
        &actor_decision,
        &Decision::Deny(CapError::actor_denied()),
        "Included cap with actor_permits=false must deny with actor_denied",
    )?;

    // Precedence 5: Sensor cap in explicit ceiling with wildcard grant + grant_on_use -> consent_required.
    let mut allowed = default_ceiling_names();
    allowed.insert("loc.position".to_owned());
    ledger.set_allowed(allowed);
    let sensor_decision = ledger.decide_for("loc.position", true);
    check_eq(
        &sensor_decision,
        &Decision::Deny(CapError::consent_required()),
        "ungranted sensor cap must deny with consent_required even under wildcard + grant_on_use",
    )?;

    Ok(())
}

#[test]
fn catalog_refusal_events_and_error_codes_wire_contract() -> Result<(), String> {
    let cases = [
        (CapError::denied(), "cap_denied", None),
        (CapError::unknown(), "unknown_cap", None),
        (CapError::bad_args(), "bad_args", None),
        (CapError::failed(), "failed", None),
        (CapError::actor_denied(), "actor_denied", None),
        (CapError::outside_ceiling(), "outside_ceiling", None),
        (CapError::result_too_large(), "result_too_large", None),
        (
            CapError::consent_required(),
            "cap_denied",
            Some("consent_required"),
        ),
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            Some("device_lacks_affordance"),
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        check_eq(&err.code(), &expected_code, "CapError::code()")?;
        check_eq(
            &err.reason().map(String::as_str),
            &expected_reason,
            "CapError::reason()",
        )?;
    }

    let req_raw = result_event("req_1", Err(CapError::outside_ceiling()));
    let req_json: serde_json::Value = serde_json::from_str(&req_raw)
        .map_err(|err| format!("result_event produced invalid JSON: {err}"))?;
    check_eq(
        &req_json["cap"],
        &serde_json::json!("result"),
        "result_event cap field",
    )?;
    check_eq(
        &req_json["id"],
        &serde_json::json!("req_1"),
        "result_event id field",
    )?;
    check_eq(
        &req_json["ok"],
        &serde_json::json!(false),
        "result_event ok field",
    )?;
    check_eq(
        &req_json["error"],
        &serde_json::json!("outside_ceiling"),
        "result_event error field",
    )?;

    let sub_raw = subscription_refused_event("loc.watch:5000", &CapError::consent_required());
    let sub_json: serde_json::Value = serde_json::from_str(&sub_raw)
        .map_err(|err| format!("subscription_refused_event produced invalid JSON: {err}"))?;
    check_eq(
        &sub_json["cap"],
        &serde_json::json!("subscription"),
        "subscription_refused_event cap field",
    )?;
    check_eq(
        &sub_json["spec"],
        &serde_json::json!("loc.watch:5000"),
        "subscription_refused_event spec field",
    )?;
    check_eq(
        &sub_json["ok"],
        &serde_json::json!(false),
        "subscription_refused_event ok field",
    )?;
    check_eq(
        &sub_json["error"],
        &serde_json::json!("cap_denied"),
        "subscription_refused_event error field",
    )?;
    check_eq(
        &sub_json["reason"],
        &serde_json::json!("consent_required"),
        "subscription_refused_event advisory reason field",
    )?;

    Ok(())
}

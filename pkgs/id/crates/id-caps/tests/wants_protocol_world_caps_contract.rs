//! Contract tests for `id_caps::world_caps` against `WANTS_PROTOCOL.md` (§1–§4).
//!
//! Covers:
//! - Production catalog layout (`PRODUCTION_CATALOG_ENTRIES`: 97 entries, 84 runtime
//!   providers + 13 `PlatformModule`s at slice indices `28..=40`), `RequiredScope`
//!   assignments, and the 5-capability sensor set (`is_sensor_cap`).
//! - Client-side catalog (`CLIENT_CATALOG_ENTRIES`) and `ProviderManifest::side_contract_violation`.
//! - `ProviderRegistry` lookup, `default_ceiling_names` subset invariants, and `is_known`.
//! - `world_caps::purity` lattice (`PurityLevel`, `PurityClass`, `ImpurityKind`) and
//!   fail-closed classification of unknown/wildcard names.
//! - `parse_wants` schema/limits and `result_event` / `subscription_refused_event` / `CapError`
//!   wire codes and advisory reasons.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_caps::cap_class;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    CapError, DefaultCeiling, ImpurityKind, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES,
    MAX_PENDING_FORMS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderKind,
    ProviderManifest, ProviderSide, PurityClass, PurityLevel, RequiredScope, Subscription,
    UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, catalog_names, default_ceiling_names, is_known,
    is_sensor_cap, parse_wants, result_event, subscription_refused_event,
};

#[test]
fn production_catalog_layout_counts_scopes_and_sensor_set() -> Result<(), String> {
    if PRODUCTION_CATALOG_ENTRIES.len() != 110 {
        return Err(format!(
            "expected 110 PRODUCTION_CATALOG_ENTRIES, got {}",
            PRODUCTION_CATALOG_ENTRIES.len()
        ));
    }
    if CATALOG.len() != PRODUCTION_CATALOG_ENTRIES.len() {
        return Err(format!(
            "CATALOG len {} != PRODUCTION_CATALOG_ENTRIES len {}",
            CATALOG.len(),
            PRODUCTION_CATALOG_ENTRIES.len()
        ));
    }

    let mut runtime_count = 0usize;
    let mut platform_indices = Vec::new();
    let mut chat_scope_caps = BTreeSet::new();
    let mut chat_read_scope_caps = BTreeSet::new();
    let mut sensor_caps = BTreeSet::new();

    for (idx, manifest) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        if CATALOG[idx] != manifest.name {
            return Err(format!(
                "CATALOG[{idx}] = {:?} != manifest.name {:?}",
                CATALOG[idx], manifest.name
            ));
        }
        if manifest.side != ProviderSide::Host {
            return Err(format!(
                "production entry {:?} must be ProviderSide::Host",
                manifest.name
            ));
        }
        if manifest.kind == ProviderKind::PlatformModule {
            platform_indices.push(idx);
        } else {
            runtime_count += 1;
        }
        match manifest.required_scope {
            RequiredScope::Chat => {
                chat_scope_caps.insert(manifest.name);
            }
            RequiredScope::ChatRead => {
                chat_read_scope_caps.insert(manifest.name);
            }
            RequiredScope::Join => {}
        }
        if is_sensor_cap(manifest.name) {
            sensor_caps.insert(manifest.name);
            if manifest.default_ceiling != DefaultCeiling::Excluded {
                return Err(format!(
                    "sensor capability {:?} must have DefaultCeiling::Excluded",
                    manifest.name
                ));
            }
        }
    }

    if runtime_count != 97 {
        return Err(format!(
            "expected 97 runtime providers, got {runtime_count}"
        ));
    }
    let expected_pm_indices: Vec<usize> = (28..=40).collect();
    if platform_indices != expected_pm_indices {
        return Err(format!(
            "expected PlatformModule indices 28..=40, got {platform_indices:?}"
        ));
    }
    if chat_scope_caps != BTreeSet::from(["chat.say"]) {
        return Err(format!("unexpected Chat scope caps: {chat_scope_caps:?}"));
    }
    if chat_read_scope_caps != BTreeSet::from(["chat.history", "chat"]) {
        return Err(format!(
            "unexpected ChatRead scope caps: {chat_read_scope_caps:?}"
        ));
    }
    let expected_sensors = BTreeSet::from([
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
    ]);
    if sensor_caps != expected_sensors {
        return Err(format!(
            "expected sensor set {expected_sensors:?}, got {sensor_caps:?}"
        ));
    }
    Ok(())
}

#[test]
fn client_catalog_and_side_contract_invariants() -> Result<(), String> {
    if CLIENT_PROVIDER_NAMESPACE != "client." {
        return Err(format!(
            "unexpected CLIENT_PROVIDER_NAMESPACE: {CLIENT_PROVIDER_NAMESPACE:?}"
        ));
    }
    if MAX_CLIENT_FILE_READ_BYTES != 32_768 {
        return Err(format!(
            "unexpected MAX_CLIENT_FILE_READ_BYTES: {MAX_CLIENT_FILE_READ_BYTES}"
        ));
    }
    if MAX_CLIENT_NOTIFY_RESPONSE_BYTES != 1_024 {
        return Err(format!(
            "unexpected MAX_CLIENT_NOTIFY_RESPONSE_BYTES: {MAX_CLIENT_NOTIFY_RESPONSE_BYTES}"
        ));
    }
    if CLIENT_CATALOG_ENTRIES.len() != 2 {
        return Err(format!(
            "expected 2 CLIENT_CATALOG_ENTRIES, got {}",
            CLIENT_CATALOG_ENTRIES.len()
        ));
    }
    if CLIENT_CATALOG_ENTRIES[0].name != CLIENT_FILE_READ_NAME
        || CLIENT_CATALOG_ENTRIES[0] != CLIENT_FILE_READ_MANIFEST
    {
        return Err("CLIENT_CATALOG_ENTRIES[0] mismatch with CLIENT_FILE_READ_MANIFEST".to_owned());
    }
    if CLIENT_CATALOG_ENTRIES[1].name != CLIENT_NOTIFY_NAME
        || CLIENT_CATALOG_ENTRIES[1] != CLIENT_NOTIFY_MANIFEST
    {
        return Err("CLIENT_CATALOG_ENTRIES[1] mismatch with CLIENT_NOTIFY_MANIFEST".to_owned());
    }

    for entry in CLIENT_CATALOG_ENTRIES {
        if entry.side != ProviderSide::Client
            || entry.kind != ProviderKind::Request
            || entry.required_scope != RequiredScope::Join
            || entry.default_ceiling != DefaultCeiling::Excluded
        {
            return Err(format!(
                "client entry {:?} violates expected side/kind/scope/ceiling",
                entry.name
            ));
        }
    }

    for entry in PROVIDER_REGISTRY.entries() {
        if let Some(violation) = entry.side_contract_violation() {
            return Err(format!(
                "registered manifest {:?} failed side_contract_violation: {violation}",
                entry.name
            ));
        }
    }

    let client_outside_ns = ProviderManifest {
        name: "host.file.read",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: cap_class::CLASS_NONE,
    };
    if client_outside_ns.side_contract_violation().is_none() {
        return Err("client manifest outside client. namespace must fail side contract".to_owned());
    }

    let client_included_default = ProviderManifest {
        name: "client.included.probe",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: cap_class::CLASS_NONE,
    };
    if client_included_default.side_contract_violation().is_none() {
        return Err(
            "client manifest with DefaultCeiling::Included must fail side contract".to_owned(),
        );
    }

    let host_squatting_client = ProviderManifest {
        name: "client.host.squat",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: cap_class::CLASS_NONE,
    };
    if host_squatting_client.side_contract_violation().is_none() {
        return Err("host manifest in client. namespace must fail side contract".to_owned());
    }

    Ok(())
}

#[test]
fn provider_registry_lookup_and_default_ceiling_subset() -> Result<(), String> {
    let min_entries = PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len();
    if PROVIDER_REGISTRY.entries().len() < min_entries {
        return Err(format!(
            "PROVIDER_REGISTRY has {} entries, expected at least {min_entries}",
            PROVIDER_REGISTRY.entries().len()
        ));
    }
    if PROVIDER_REGISTRY.entries().len() != CATALOG_ENTRIES.len() {
        return Err(
            "PROVIDER_REGISTRY.entries() length must equal CATALOG_ENTRIES.len()".to_owned(),
        );
    }

    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        if !seen.insert(entry.name) {
            return Err(format!("duplicate catalog entry name: {:?}", entry.name));
        }
        if !is_known(entry.name) {
            return Err(format!(
                "catalog entry {:?} must satisfy is_known",
                entry.name
            ));
        }
        let Some(found) = PROVIDER_REGISTRY.get(entry.name) else {
            return Err(format!(
                "PROVIDER_REGISTRY.get({:?}) returned None",
                entry.name
            ));
        };
        if found.name != entry.name || found.kind != entry.kind {
            return Err(format!(
                "PROVIDER_REGISTRY.get({:?}) returned mismatched entry",
                entry.name
            ));
        }
    }

    if is_known(UNKNOWN_CAP_USAGE_KEY) || is_known("nonexistent.cap.probe") {
        return Err("unknown capability names must not satisfy is_known".to_owned());
    }

    let all_names = catalog_names();
    let defaults = default_ceiling_names();
    if !defaults.is_subset(&all_names) {
        return Err("default_ceiling_names() must be a subset of catalog_names()".to_owned());
    }
    if defaults.len() >= all_names.len() {
        return Err(
            "default_ceiling_names() must be strictly smaller than catalog_names()".to_owned(),
        );
    }

    for must_exclude in [
        "http.fetch",
        "notify",
        "AudioOut",
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "layout.inspect.background",
        CLIENT_FILE_READ_NAME,
        CLIENT_NOTIFY_NAME,
    ] {
        if defaults.contains(must_exclude) {
            return Err(format!(
                "default_ceiling_names() must exclude {must_exclude:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn purity_lattice_laws_and_fail_closed_classification() -> Result<(), String> {
    let ordered = [
        (PurityLevel::L1Pure, 1u8, "pure", true),
        (
            PurityLevel::L2ReproducibleWithDeps,
            2,
            "reproducible_with_deps",
            true,
        ),
        (PurityLevel::L3JournalPure, 3, "journal_pure", true),
        (PurityLevel::L4GraphContained, 4, "graph_contained", true),
        (PurityLevel::L5FetchImpure, 5, "fetch_impure", true),
        (
            PurityLevel::L6GathererPipeline,
            6,
            "gatherer_pipeline",
            true,
        ),
        (PurityLevel::UnscopedImpure, 7, "unscoped_impure", false),
    ];

    for (level, expected_ord, expected_wire, expected_certified) in ordered {
        if level.ordinal() != expected_ord {
            return Err(format!(
                "{level:?} ordinal {} != {expected_ord}",
                level.ordinal()
            ));
        }
        if level.wire_name() != expected_wire {
            return Err(format!(
                "{level:?} wire_name {:?} != {expected_wire:?}",
                level.wire_name()
            ));
        }
        if PurityLevel::from_wire_name(expected_wire) != Some(level) {
            return Err(format!(
                "from_wire_name({expected_wire:?}) failed to round-trip to {level:?}"
            ));
        }
        if level.is_certified() != expected_certified {
            return Err(format!("{level:?} is_certified() != {expected_certified}"));
        }
        if level.join(PurityLevel::L1Pure) != level || PurityLevel::L1Pure.join(level) != level {
            return Err(format!("L1Pure must be join identity for {level:?}"));
        }
        if level.join(PurityLevel::UnscopedImpure) != PurityLevel::UnscopedImpure {
            return Err(format!("UnscopedImpure must absorb {level:?}"));
        }
    }

    if PurityLevel::from_wire_name("impure") != Some(PurityLevel::UnscopedImpure) {
        return Err("legacy wire name \"impure\" must map to UnscopedImpure".to_owned());
    }
    if PurityLevel::from_wire_name("not_a_level").is_some() {
        return Err("unknown purity wire name must return None".to_owned());
    }

    for unknown_name in ["*", UNKNOWN_CAP_USAGE_KEY, "unregistered.probe.cap"] {
        let legacy = PROVIDER_REGISTRY.purity_for_name(unknown_name);
        if legacy != PurityClass::Impure(ImpurityKind::Unknown) {
            return Err(format!(
                "purity_for_name({unknown_name:?}) = {legacy:?}, expected Impure(Unknown)"
            ));
        }
        let level = PROVIDER_REGISTRY.min_purity_level_for_name(unknown_name);
        if level != PurityLevel::UnscopedImpure {
            return Err(format!(
                "min_purity_level_for_name({unknown_name:?}) = {level:?}, expected UnscopedImpure"
            ));
        }
    }
    Ok(())
}

#[test]
fn wants_document_schema_limits_and_subscription_parsing() -> Result<(), String> {
    if WANTS_VERSION != 1
        || MAX_WANTS_BYTES != 64 * 1024
        || MAX_WANTS_ENTRIES != 64
        || MAX_NAME_BYTES != 64
        || MAX_ARGS_BYTES != 8 * 1024
        || MAX_EVENT_BYTES != 64 * 1024
        || MAX_PENDING_FORMS != 64
        || MAX_TICK_INTERVALS != 4
        || MAX_LOC_WATCHES != 4
        || MIN_LOC_WATCH_INTERVAL_MS != 5_000
    {
        return Err("one or more §2.1 WANTS framing constants drifted".to_owned());
    }

    let valid_doc = r#"{"v":1,"subscribe":["players","time.tick:5000","loc.watch:5000"],"requests":[{"id":"r1","cap":"time.now"}]}"#;
    let parsed = parse_wants(valid_doc).map_err(|err| format!("valid wants rejected: {err}"))?;
    if !parsed.subscribe.contains(&Subscription::Players)
        || !parsed.subscribe.contains(&Subscription::Tick(5_000))
        || !parsed.subscribe.contains(&Subscription::LocWatch(5_000))
    {
        return Err(format!(
            "unexpected parsed subscriptions: {:?}",
            parsed.subscribe
        ));
    }
    if parsed.requests.len() != 1
        || parsed.requests[0].id != "r1"
        || parsed.requests[0].cap != "time.now"
    {
        return Err(format!("unexpected parsed requests: {:?}", parsed.requests));
    }

    if parse_wants(r#"{"v":2,"subscribe":[],"requests":[]}"#).is_ok() {
        return Err("unsupported wants version v=2 must be rejected".to_owned());
    }
    if parse_wants(r#"{"v":1,"v":1,"subscribe":[],"requests":[]}"#).is_ok() {
        return Err("duplicate keys in wants JSON must be rejected".to_owned());
    }

    Ok(())
}

#[test]
fn response_event_envelopes_and_cap_error_codes() -> Result<(), String> {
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
            CapError::os_permission_denied(),
            "cap_denied",
            Some("os_permission_denied"),
        ),
        (
            CapError::precision_ceiling(),
            "outside_ceiling",
            Some("precision_ceiling"),
        ),
        (CapError::no_fix(), "failed", Some("no_fix")),
        (
            CapError::device_lacks_affordance(),
            "unknown_cap",
            Some("device_lacks_affordance"),
        ),
        (
            CapError::asr_unavailable(),
            "failed",
            Some("asr_unavailable"),
        ),
    ];

    for (err, expected_code, expected_reason) in cases {
        if err.code() != expected_code {
            return Err(format!(
                "expected code {expected_code:?}, got {:?}",
                err.code()
            ));
        }
        let actual_reason = err.reason().map(String::as_str);
        if actual_reason != expected_reason {
            return Err(format!(
                "for code {expected_code:?}, expected reason {expected_reason:?}, got {actual_reason:?}"
            ));
        }
    }

    let ok_raw = result_event("r1", Ok(serde_json::json!({"now": 1_700_000_000u64})));
    let ok_val: serde_json::Value = serde_json::from_str(&ok_raw)
        .map_err(|err| format!("invalid ok result_event JSON: {err}"))?;
    if ok_val["cap"] != "result" || ok_val["id"] != "r1" || ok_val["ok"] != true {
        return Err(format!("unexpected ok result_event shape: {ok_val}"));
    }

    let err_raw = result_event("r2", Err(CapError::consent_required()));
    let err_val: serde_json::Value = serde_json::from_str(&err_raw)
        .map_err(|err| format!("invalid err result_event JSON: {err}"))?;
    if err_val["cap"] != "result"
        || err_val["id"] != "r2"
        || err_val["ok"] != false
        || err_val["error"] != "cap_denied"
        || err_val["reason"] != "consent_required"
    {
        return Err(format!("unexpected err result_event shape: {err_val}"));
    }

    let sub_raw = subscription_refused_event("loc.watch:5000", &CapError::precision_ceiling());
    let sub_val: serde_json::Value = serde_json::from_str(&sub_raw)
        .map_err(|err| format!("invalid subscription_refused_event JSON: {err}"))?;
    if sub_val["cap"] != "subscription"
        || sub_val["spec"] != "loc.watch:5000"
        || sub_val["ok"] != false
        || sub_val["error"] != "outside_ceiling"
        || sub_val["reason"] != "precision_ceiling"
    {
        return Err(format!(
            "unexpected subscription_refused_event shape: {sub_val}"
        ));
    }

    Ok(())
}

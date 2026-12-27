//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`)
//! event-framing boundaries (`MAX_EVENT_BYTES`, `RESULT_EVENT_ENVELOPE_BYTES`,
//! `MAX_RECORDS_RESULT_PAGE_BYTES`), `CLIENT_PROVIDER_NAMESPACE` /
//! `ProviderManifest::side_contract_violation()` invariants, and `client.*`
//! Section 2.2 manifest bounds against `id_caps::world_caps`.

use id_caps::cap_class::CLASS_NONE;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    CapError, DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_NAME_BYTES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS,
    PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderManifest, ProviderSide,
    RESULT_EVENT_ENVELOPE_BYTES, RequiredScope, default_ceiling_names, result_event,
};

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary_for_ok_payloads() -> Result<(), String> {
    assert_eq!(MAX_EVENT_BYTES, 65_536);

    let empty_envelope = result_event("r1", Ok(serde_json::json!("")));
    let exact_len = MAX_EVENT_BYTES - empty_envelope.len();
    let mut payload = "a".repeat(exact_len);

    let at_limit = result_event("r1", Ok(serde_json::json!(payload)));
    assert_eq!(at_limit.len(), MAX_EVENT_BYTES);
    let parsed_ok: serde_json::Value =
        serde_json::from_str(&at_limit).map_err(|err| err.to_string())?;
    assert_eq!(parsed_ok["cap"], "result");
    assert_eq!(parsed_ok["id"], "r1");
    assert_eq!(parsed_ok["ok"], true);
    assert_eq!(parsed_ok["value"], payload);

    payload.push('a');
    let over_limit = result_event("r1", Ok(serde_json::json!(payload)));
    assert!(over_limit.len() <= MAX_EVENT_BYTES);
    let parsed_err: serde_json::Value =
        serde_json::from_str(&over_limit).map_err(|err| err.to_string())?;
    assert_eq!(parsed_err["cap"], "result");
    assert_eq!(parsed_err["id"], "r1");
    assert_eq!(parsed_err["ok"], false);
    assert_eq!(parsed_err["error"], "result_too_large");
    assert!(parsed_err.get("value").is_none());
    assert!(parsed_err.get("reason").is_none());

    Ok(())
}

#[test]
fn result_event_enforces_exact_max_event_bytes_boundary_for_err_reasons() -> Result<(), String> {
    let empty_err_envelope = result_event("e1", Err(CapError::failed_with("")));
    let exact_reason_len = MAX_EVENT_BYTES - empty_err_envelope.len();
    let mut reason = "x".repeat(exact_reason_len);

    let at_limit = result_event("e1", Err(CapError::failed_with(reason.clone())));
    assert_eq!(at_limit.len(), MAX_EVENT_BYTES);
    let parsed_at_limit: serde_json::Value =
        serde_json::from_str(&at_limit).map_err(|err| err.to_string())?;
    assert_eq!(parsed_at_limit["cap"], "result");
    assert_eq!(parsed_at_limit["id"], "e1");
    assert_eq!(parsed_at_limit["ok"], false);
    assert_eq!(parsed_at_limit["error"], "failed");
    assert_eq!(parsed_at_limit["reason"], reason);

    reason.push('x');
    let over_limit = result_event("e1", Err(CapError::failed_with(reason)));
    assert!(over_limit.len() <= MAX_EVENT_BYTES);
    let parsed_over: serde_json::Value =
        serde_json::from_str(&over_limit).map_err(|err| err.to_string())?;
    assert_eq!(parsed_over["cap"], "result");
    assert_eq!(parsed_over["id"], "e1");
    assert_eq!(parsed_over["ok"], false);
    assert_eq!(parsed_over["error"], "result_too_large");
    assert!(parsed_over.get("reason").is_none());

    Ok(())
}

#[test]
fn records_result_page_budget_fits_inside_max_event_bytes_with_max_name_id() -> Result<(), String> {
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    let max_id = "r".repeat(MAX_NAME_BYTES);
    let page_payload = "p".repeat(MAX_RECORDS_RESULT_PAGE_BYTES);
    let event = result_event(&max_id, Ok(serde_json::json!(page_payload)));
    assert!(event.len() <= MAX_EVENT_BYTES);
    let parsed: serde_json::Value =
        serde_json::from_str(&event).map_err(|err| err.to_string())?;
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["id"], max_id);

    Ok(())
}

#[test]
fn client_provider_namespace_and_side_contract_hold_across_registry_and_synthetic_manifests() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    for manifest in PROVIDER_REGISTRY.entries() {
        assert_eq!(
            manifest.side_contract_violation(),
            None,
            "registered provider {} must satisfy the side contract",
            manifest.name
        );
        match manifest.side {
            ProviderSide::Client => {
                assert!(
                    manifest.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                    "client provider {} must live under {}",
                    manifest.name,
                    CLIENT_PROVIDER_NAMESPACE
                );
                assert_eq!(
                    manifest.default_ceiling,
                    DefaultCeiling::Excluded,
                    "client provider {} must be excluded from default ceilings",
                    manifest.name
                );
            }
            ProviderSide::Host => {
                assert!(
                    !manifest.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
                    "host provider {} must not squat in {}",
                    manifest.name,
                    CLIENT_PROVIDER_NAMESPACE
                );
            }
        }
    }

    let client_outside_namespace = ProviderManifest {
        name: "host.probe",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: CLASS_NONE,
    };
    assert_eq!(
        client_outside_namespace.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let client_in_default_ceiling = ProviderManifest {
        name: "client.probe",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: CLASS_NONE,
    };
    assert_eq!(
        client_in_default_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let host_squatting_client_namespace = ProviderManifest {
        name: "client.squat",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: CLASS_NONE,
    };
    assert_eq!(
        host_squatting_client_namespace.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}

#[test]
fn client_catalog_entries_pin_section_2_2_bounds_and_stay_out_of_default_ceiling() {
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    assert_eq!(
        CLIENT_CATALOG_ENTRIES,
        &[CLIENT_FILE_READ_MANIFEST, CLIENT_NOTIFY_MANIFEST]
    );

    let default_ceiling = default_ceiling_names();
    for (name, expected_response_bytes) in [
        (CLIENT_FILE_READ_NAME, MAX_CLIENT_FILE_READ_BYTES),
        (CLIENT_NOTIFY_NAME, MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
    ] {
        let Some(manifest) = PROVIDER_REGISTRY.get(name) else {
            assert!(
                PROVIDER_REGISTRY.get(name).is_some(),
                "expected {name} in PROVIDER_REGISTRY"
            );
            continue;
        };
        assert_eq!(manifest.side, ProviderSide::Client);
        assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(manifest.side_contract_violation(), None);
        assert_eq!(
            manifest.bounds,
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::ResponseBytes(expected_response_bytes),
            ]
        );
        assert!(
            !default_ceiling.contains(name),
            "client provider {name} must stay out of default_ceiling_names()"
        );
        assert!(
            !CATALOG.contains(&name),
            "client provider {name} must stay out of legacy host CATALOG"
        );
    }
}

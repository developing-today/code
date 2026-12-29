//! Port-contract negotiation, capability family metadata, stream-offset
//! progression, and duplicate-key JSON gate tests for `id-core`
//! (Refs #3447, Refs #9110).

use id_core::json_unique::{from_slice_without_duplicate_keys, parse_json_without_duplicate_keys};
use id_core::port::{
    CapabilityId, DataClassification, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor,
    PortError, PortKind, PortLimits, SemanticGuarantees, StreamOffset, negotiate,
};

fn sample_descriptor() -> PortDescriptor {
    PortDescriptor {
        kind: PortKind::MessageStream,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "core-stream-1".to_owned(),
        scope: "tenant:lane-a".to_owned(),
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        optional_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND, CapabilityId::RANGE_READ],
        guarantees: SemanticGuarantees {
            ordered: true,
            durable: true,
            atomic_commit: false,
            atomic_outbox: false,
            exactly_once: false,
        },
        limits: PortLimits {
            max_record_bytes: Some(65_536),
            max_batch_records: Some(128),
            max_message_bytes: Some(1_048_576),
        },
    }
}

#[test]
fn port_negotiation_grants_advertised_capabilities_and_rejects_mismatches() -> Result<(), String> {
    let desc = sample_descriptor();
    if !desc.is_current_contract() || desc.capability_count() != 3 {
        return Err("descriptor contract version or capability count mismatch".to_owned());
    }
    if !desc.advertises(CapabilityId::ORDERED_STREAM)
        || !desc.advertises(CapabilityId::IDEMPOTENT_APPEND)
        || desc.advertises(CapabilityId::SIGNED_RECEIPTS)
    {
        return Err("descriptor advertises() predicate mismatch".to_owned());
    }

    let ok_req = OperationRequest {
        required_capabilities: vec![
            CapabilityId::ORDERED_STREAM,
            CapabilityId::IDEMPOTENT_APPEND,
        ],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let profile = negotiate(&desc, &ok_req).map_err(|e| format!("negotiate failed: {e:?}"))?;
    if profile.granted_count() != 2
        || profile.is_empty()
        || !profile.grants(CapabilityId::ORDERED_STREAM)
        || !profile.grants(CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err(format!("unexpected negotiated profile: {profile:?}"));
    }

    let unsupported_req = OperationRequest {
        required_capabilities: vec![CapabilityId::SIGNED_RECEIPTS],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    match negotiate(&desc, &unsupported_req) {
        Err(PortError::UnsupportedCapability { capability, .. })
            if capability == CapabilityId::SIGNED_RECEIPTS => {}
        other => {
            return Err(format!(
                "expected UnsupportedCapability(SIGNED_RECEIPTS), got {other:?}"
            ));
        }
    }

    let bad_ver = OperationRequest {
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        protocol_version: PORT_CONTRACT_VERSION + 1,
    };
    match negotiate(&desc, &bad_ver) {
        Err(PortError::VersionMismatch {
            declared,
            requested,
        }) if declared == PORT_CONTRACT_VERSION && requested == PORT_CONTRACT_VERSION + 1 => {}
        other => return Err(format!("expected VersionMismatch, got {other:?}")),
    }

    if StreamOffset(41).next() != Some(StreamOffset(42))
        || StreamOffset(u64::MAX).next().is_some()
        || StreamOffset(7).as_u64() != 7
    {
        return Err("StreamOffset arithmetic invariant failed".to_owned());
    }
    if DataClassification::Public.is_restricted()
        || DataClassification::Internal.is_restricted()
        || !DataClassification::Confidential.is_restricted()
    {
        return Err("DataClassification::is_restricted invariant failed".to_owned());
    }
    Ok(())
}

#[test]
fn json_unique_refuses_top_level_and_nested_duplicate_keys() -> Result<(), String> {
    let clean = r#"{"a":1,"nested":{"x":true,"y":[1,2]}}"#;
    let parsed = parse_json_without_duplicate_keys(clean)
        .map_err(|e| format!("valid JSON rejected: {e}"))?;
    if parsed.get("a").and_then(|v| v.as_u64()) != Some(1) {
        return Err("parsed value mismatch for clean JSON".to_owned());
    }

    let top_dup = r#"{"a":1,"a":2}"#;
    if parse_json_without_duplicate_keys(top_dup).is_ok() {
        return Err("top-level duplicate key was accepted".to_owned());
    }

    let nested_dup = r#"{"outer":{"k":"first","k":"second"}}"#;
    if parse_json_without_duplicate_keys(nested_dup).is_ok() {
        return Err("nested duplicate key was accepted".to_owned());
    }

    let typed_dup: Result<serde_json::Map<String, serde_json::Value>, _> =
        from_slice_without_duplicate_keys(nested_dup.as_bytes());
    if typed_dup.is_ok() {
        return Err("from_slice_without_duplicate_keys accepted nested duplicate".to_owned());
    }
    Ok(())
}

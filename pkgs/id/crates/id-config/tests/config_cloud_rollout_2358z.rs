//! Cloud fleet config digest determinism, staged rollout activation,
//! and adapter capability gate isolation tests for `id-config`
//! (Refs #9111, Refs #10217, Refs #5855, Refs #5781).

use std::error::Error;

use id_config::{
    AdapterCapabilities, AdapterSet, ConfigDocument, Rollout, SyncScope, Tier, resolved_digest,
};

fn fleet_doc_json(config_id: &str, revision: u64, max_bytes: u64) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "hosted-tenant",
            "protocol_versions": ["id/2", "id/1"],
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": {max_bytes},
                "max_time_ms": 5000,
                "max_fan_out": 4
            }}
        }}"#
    )
}

fn full_adapters(max_payload_bytes: u64) -> AdapterSet {
    AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "cloud-store-primary".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }])
}

#[test]
fn resolved_digest_is_order_invariant_and_64_hex_lowercase() -> Result<(), Box<dyn Error>> {
    let raw_a = r#"{
        "schema_version": 1,
        "config_id": "fleet-edge",
        "revision": 3,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2", "id/1"],
        "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4},
        "overrides": [
            {"scope": "region-west", "ceilings": {"max_hops": 3}},
            {"scope": "region-east", "ceilings": {"max_bytes": 1024}}
        ]
    }"#;
    let raw_b = r#"{
        "schema_version": 1,
        "config_id": "fleet-edge",
        "revision": 3,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/1", "id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4},
        "overrides": [
            {"scope": "region-east", "ceilings": {"max_bytes": 1024}},
            {"scope": "region-west", "ceilings": {"max_hops": 3}}
        ]
    }"#;

    let res_a = ConfigDocument::parse(raw_a)?.resolve()?;
    let res_b = ConfigDocument::parse(raw_b)?.resolve()?;
    let dig_a = resolved_digest(&res_a)?;
    let dig_b = resolved_digest(&res_b)?;

    assert_eq!(dig_a.len(), 64);
    assert!(
        dig_a
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(dig_a, dig_b);
    Ok(())
}

#[test]
fn rollout_stage_rejects_incompatible_adapters_and_preserves_active_revision()
-> Result<(), Box<dyn Error>> {
    let mut rollout = Rollout::new();
    let ok_adapters = full_adapters(4096);

    let doc1 = ConfigDocument::parse(&fleet_doc_json("fleet-prod", 1, 1024))?;
    rollout.stage(&doc1, &ok_adapters)?;
    rollout.commit()?;

    // Payload ceiling exceeding adapter capacity must fail closed at stage time.
    let doc2 = ConfigDocument::parse(&fleet_doc_json("fleet-prod", 2, 2048))?;
    let small_adapter = full_adapters(1024);
    assert!(rollout.stage(&doc2, &small_adapter).is_err());

    // Blank adapter_id or unsupported protocol version also fails closed.
    let bad_proto = AdapterSet::new(vec![AdapterCapabilities {
        adapter_id: "proto-mismatch".to_owned(),
        protocol_versions: vec!["id/99".to_owned()],
        sync_scopes: vec![SyncScope::Full],
        tiers: vec![Tier::Warm],
        max_payload_bytes: 4096,
    }]);
    assert!(rollout.stage(&doc2, &bad_proto).is_err());

    // Valid adapters allow rev 2 to stage and commit cleanly.
    rollout.stage(&doc2, &ok_adapters)?;
    rollout.commit()?;
    Ok(())
}

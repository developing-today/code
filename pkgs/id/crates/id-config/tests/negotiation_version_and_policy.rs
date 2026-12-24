#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_config::negotiation::{
    CapabilityClass, NegotiationError, NegotiationPolicy, ProtocolVersion,
};
use id_config::{ConfigDocument, FIXED_GATE_IDS};

#[test]
fn protocol_version_parse_canonical_ordering_and_serde() {
    let v2 = ProtocolVersion::parse("id/2").unwrap();
    assert_eq!(v2.family(), "id");
    assert_eq!(v2.major(), 2);
    assert_eq!(v2.minor(), 0);
    assert_eq!(v2.canonical(), "id/2.0");
    assert_eq!(v2.to_string(), "id/2.0");

    let v2_9 = ProtocolVersion::parse("id/2.9").unwrap();
    let v2_10 = ProtocolVersion::parse("id/2.10").unwrap();
    assert!(v2 < v2_9);
    assert!(v2_9 < v2_10);

    let json = serde_json::to_string(&v2).unwrap();
    assert_eq!(json, "\"id/2.0\"");
    assert_eq!(serde_json::from_str::<ProtocolVersion>(&json).unwrap(), v2);

    for bad in [
        "", "id", "/2", "id/", "id/2.1.0", "id/a", "id/2.b", " id/2", "id/2/3",
    ] {
        assert_eq!(
            ProtocolVersion::parse(bad).unwrap_err(),
            NegotiationError::MalformedVersion(bad.to_owned())
        );
    }
}

#[test]
fn negotiation_policy_new_and_from_resolved_config_validation() {
    let v2 = ProtocolVersion::parse("id/2.0").unwrap();
    let v3 = ProtocolVersion::parse("id/3.0").unwrap();
    let mut allow = BTreeSet::new();
    allow.insert(v2.clone());

    assert_eq!(
        NegotiationPolicy::new(" ", allow.clone(), v2.clone(), BTreeMap::new()).unwrap_err(),
        NegotiationError::EmptyLocalIdentity
    );
    assert_eq!(
        NegotiationPolicy::new("local", BTreeSet::new(), v2.clone(), BTreeMap::new()).unwrap_err(),
        NegotiationError::EmptyAllowlist
    );
    assert_eq!(
        NegotiationPolicy::new("local", allow.clone(), v3, BTreeMap::new()).unwrap_err(),
        NegotiationError::FloorNotAllowlisted {
            floor: "id/3.0".to_owned()
        }
    );

    let mut bad_caps = BTreeMap::new();
    bad_caps.insert(" ".to_owned(), CapabilityClass::Optional);
    assert_eq!(
        NegotiationPolicy::new("local", allow, v2, bad_caps).unwrap_err(),
        NegotiationError::EmptyCapabilityName
    );

    let resolved = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-neg",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2", "id/2.1"],
            "ceilings": {"max_hops": 4, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4}
        }"#,
    )
    .unwrap()
    .resolve()
    .unwrap();

    let policy =
        NegotiationPolicy::from_resolved_config(&resolved, "node-a", "id/2", &["batching"])
            .unwrap();
    let req = policy.required_capabilities();
    for gate in FIXED_GATE_IDS {
        assert!(req.contains(gate), "missing required gate {gate}");
    }
    assert_eq!(
        policy.capabilities.get("batching"),
        Some(&CapabilityClass::Optional)
    );

    // Trying to classify a fixed gate as optional rejects.
    assert_eq!(
        NegotiationPolicy::from_resolved_config(&resolved, "node-a", "id/2", &["validation"])
            .unwrap_err(),
        NegotiationError::CapabilityClassConflict("validation".to_owned())
    );
}

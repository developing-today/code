#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    AdapterCapabilities, AdapterSet, CapabilityFailure, ConfigDocument, Rollout, RolloutError,
    SyncScope, Tier,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-caps",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4}
        }"#,
    )
    .unwrap()
}

fn good_adapter(id: &str) -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_id: id.to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata],
        tiers: vec![Tier::Cold],
        max_payload_bytes: 2048,
    }
}

#[test]
fn adapter_set_sorts_by_id_and_enforces_all_five_requirements() {
    let set = AdapterSet::new(vec![good_adapter("z-adapter"), good_adapter("a-adapter")]);
    assert_eq!(set.adapters()[0].adapter_id, "a-adapter");
    assert_eq!(set.adapters()[1].adapter_id, "z-adapter");

    let doc = base_doc();
    let cases: [(&str, AdapterCapabilities); 5] = [
        (
            "adapter-identity",
            AdapterCapabilities {
                adapter_id: "  ".to_owned(),
                ..good_adapter("x")
            },
        ),
        (
            "protocol-version",
            AdapterCapabilities {
                protocol_versions: vec!["id/9".to_owned()],
                ..good_adapter("a")
            },
        ),
        (
            "sync-scope",
            AdapterCapabilities {
                sync_scopes: vec![SyncScope::Full],
                ..good_adapter("a")
            },
        ),
        (
            "tier",
            AdapterCapabilities {
                tiers: vec![Tier::Hot],
                ..good_adapter("a")
            },
        ),
        (
            "payload-ceiling",
            AdapterCapabilities {
                max_payload_bytes: 2047,
                ..good_adapter("a")
            },
        ),
    ];

    for (expected_req, cap) in cases {
        let mut rollout = Rollout::new();
        let set = AdapterSet::new(vec![cap]);
        match rollout.stage(&doc, &set).unwrap_err() {
            RolloutError::Capability(fail) => assert_eq!(fail.requirement, expected_req),
            other => panic!("expected CapabilityFailure({expected_req}), got {other:?}"),
        }
        assert!(rollout.staged().is_none());
        assert!(rollout.active().is_none());
    }
}

#[test]
fn closure_validator_rejection_leaves_active_revision_untouched() {
    let mut rollout = Rollout::new();
    let ok_set = AdapterSet::new(vec![good_adapter("iroh")]);
    rollout.stage(&base_doc(), &ok_set).unwrap();
    rollout.commit().unwrap();

    let mut rev2 = base_doc();
    rev2.revision = 2;
    let reject_all = |_: &id_config::ResolvedConfig| {
        Err(CapabilityFailure {
            adapter: "custom".to_owned(),
            requirement: "peer-constraint",
            detail: "peer offline".to_owned(),
        })
    };
    assert!(matches!(
        rollout.stage(&rev2, &reject_all),
        Err(RolloutError::Capability(ref f)) if f.requirement == "peer-constraint"
    ));
    assert_eq!(rollout.active().unwrap().revision(), 1);
    assert!(rollout.staged().is_none());
}

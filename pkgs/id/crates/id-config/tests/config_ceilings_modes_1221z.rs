//! Integration contract tests for `id-config` schema constants, `Mode`
//! behavioral defaults, and monotonic `Ceilings::narrowed_by` clamping
//! (`Refs #10178`, `Refs #9111`).

use id_config::{
    CONFIG_SCHEMA_VERSION, CeilingOverride, Ceilings, DEADLINE_MS_LIMIT, FIXED_GATE_IDS,
    MAX_HOPS_LIMIT, Mode, PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT, SyncScope, Tier,
};

#[test]
fn config_schema_limits_and_mode_defaults_are_pinned() {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);
    assert_eq!(FIXED_GATE_IDS.len(), 5);

    assert_eq!(Mode::SingleNode.as_str(), "single-node");
    assert_eq!(Mode::HostedTenant.as_str(), "hosted-tenant");
    assert_eq!(Mode::FederatedRelay.as_str(), "federated-relay");

    let single = Mode::SingleNode.defaults();
    assert_eq!(single.max_hops, 1);
    assert_eq!(single.sync_scope, SyncScope::Metadata);
    assert_eq!(single.tier, Tier::Cold);

    let hosted = Mode::HostedTenant.defaults();
    assert_eq!(hosted.max_hops, 3);
    assert_eq!(hosted.sync_scope, SyncScope::Full);
    assert_eq!(hosted.tier, Tier::Warm);

    let relay = Mode::FederatedRelay.defaults();
    assert_eq!(relay.max_hops, 5);
    assert_eq!(relay.sync_scope, SyncScope::Full);
    assert_eq!(relay.tier, Tier::Hot);
}

#[test]
fn ceilings_narrowed_by_never_widens_any_dimension() {
    let base = Ceilings {
        max_hops: 5,
        max_bytes: 1_048_576,
        max_time_ms: 10_000,
        max_fan_out: 8,
    };

    let narrowing = CeilingOverride {
        max_hops: Some(2),
        max_bytes: Some(2_097_152),
        max_time_ms: Some(4_000),
        max_fan_out: None,
    };

    let effective = base.narrowed_by(&narrowing);
    assert_eq!(effective.max_hops, 2);
    assert_eq!(effective.max_bytes, 1_048_576);
    assert_eq!(effective.max_time_ms, 4_000);
    assert_eq!(effective.max_fan_out, 8);
}

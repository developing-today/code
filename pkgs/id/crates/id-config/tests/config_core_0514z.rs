//! Versioned configuration schema and hard-invariant tests for `id-config`.

use id_config::{
    CONFIG_SCHEMA_VERSION, CeilingOverride, Ceilings, DEADLINE_MS_LIMIT, FIXED_GATE_IDS,
    MAX_HOPS_LIMIT, PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT,
};

#[test]
fn hard_ceilings_narrow_monotonically_and_reject_unknown_json_fields()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(CONFIG_SCHEMA_VERSION, 1);
    assert_eq!(MAX_HOPS_LIMIT, 8);
    assert_eq!(DEADLINE_MS_LIMIT, 60_000);
    assert_eq!(PER_PEER_TIMEOUT_MS_LIMIT, 30_000);
    assert_eq!(PEER_BREADTH_LIMIT, 16);
    assert_eq!(FIXED_GATE_IDS.len(), 5);
    for gate in FIXED_GATE_IDS {
        assert!(!gate.is_empty());
    }

    let base = Ceilings {
        max_hops: MAX_HOPS_LIMIT,
        max_bytes: 1_048_576,
        max_time_ms: DEADLINE_MS_LIMIT,
        max_fan_out: PEER_BREADTH_LIMIT,
    };
    let narrowing = CeilingOverride {
        max_hops: Some(4),
        max_bytes: Some(65_536),
        max_time_ms: None,
        max_fan_out: Some(8),
    };
    let narrowed = base.narrowed_by(&narrowing);
    assert_eq!(narrowed.max_hops, 4);
    assert_eq!(narrowed.max_bytes, 65_536);
    assert_eq!(narrowed.max_time_ms, DEADLINE_MS_LIMIT);
    assert_eq!(narrowed.max_fan_out, 8);

    // Round-trip valid Ceilings via JSON.
    let json = serde_json::to_string(&narrowed)?;
    let decoded: Ceilings = serde_json::from_str(&json)?;
    assert_eq!(decoded, narrowed);

    // Unknown fields must fail closed under #[serde(deny_unknown_fields)].
    let unknown_field =
        r#"{"max_hops":4,"max_bytes":1024,"max_time_ms":1000,"max_fan_out":2,"rogue_field":true}"#;
    let err = serde_json::from_str::<Ceilings>(unknown_field);
    assert!(err.is_err());
    Ok(())
}

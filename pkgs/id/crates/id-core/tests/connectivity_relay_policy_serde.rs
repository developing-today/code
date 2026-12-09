#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::connectivity::RelayPolicy;

#[test]
fn relay_policy_default_and_flag_mapping() {
    assert_eq!(RelayPolicy::default(), RelayPolicy::N0);
    assert_eq!(RelayPolicy::from_no_relay(false), RelayPolicy::N0);
    assert_eq!(RelayPolicy::from_no_relay(true), RelayPolicy::Disabled);
}

#[test]
fn relay_policy_deserializes_snake_case_and_rejects_unknown_variants() {
    let n0: RelayPolicy = serde_json::from_str(r#""n0""#).unwrap();
    let disabled: RelayPolicy = serde_json::from_str(r#""disabled""#).unwrap();
    assert_eq!(n0, RelayPolicy::N0);
    assert_eq!(disabled, RelayPolicy::Disabled);

    for bad in [r#""N0""#, r#""Disabled""#, r#""custom""#, "\"\""] {
        assert!(
            serde_json::from_str::<RelayPolicy>(bad).is_err(),
            "{bad} should fail deserialization"
        );
    }
}

use std::time::Duration;

use fleet_secrets::{OpSource, OpTokenRunner};

#[test]
fn op_source_constants_and_from_values_contract() {
    assert_eq!(OpSource::VAULT_ENV, "FLEET_OP_VAULT");
    assert_eq!(OpSource::FIELD_ENV, "FLEET_OP_FIELD");
    assert_eq!(OpSource::DEFAULT_FIELD, "credential");

    assert!(OpSource::from_values(None, None).is_none());
    assert!(OpSource::from_values(Some(""), None).is_none());
    assert!(OpSource::from_values(Some("   "), Some("password")).is_none());
    assert!(OpSource::from_values(Some("FleetVault"), None).is_some());
    assert!(OpSource::from_values(Some("FleetVault"), Some("api_key")).is_some());
}

#[test]
fn op_token_runner_builders_accept_explicit_token_and_timeout() {
    let _without_token = OpTokenRunner::with_token(None).with_timeout(Duration::from_millis(250));
    let _with_token = OpTokenRunner::with_token(Some("ops_synthetic_token".to_string()))
        .with_timeout(Duration::from_secs(2));
}

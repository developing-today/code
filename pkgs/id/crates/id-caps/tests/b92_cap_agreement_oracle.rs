#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_agreement::{
    compare_param, ParamChangeDirection, SilentNarrowingPolicy, SESSION_AGREEMENT_SCHEMA_VERSION,
};
use id_caps::cap_expr::ParamVal;

#[test]
fn compare_param_classifies_http_fetch_max_bytes_monotonicity() {
    let small = ParamVal::Int(1024);
    let large = ParamVal::Int(8192);
    assert_eq!(
        compare_param("http.fetch", "max_bytes", Some(&small), Some(&small)),
        ParamChangeDirection::Unchanged
    );
    assert_eq!(
        compare_param("http.fetch", "max_bytes", Some(&large), Some(&small)),
        ParamChangeDirection::Narrowed
    );
    assert_eq!(
        compare_param("http.fetch", "max_bytes", Some(&small), Some(&large)),
        ParamChangeDirection::Widened
    );
}

#[test]
fn compare_param_fails_closed_on_unknown_capability_or_type_mismatch() {
    let int_val = ParamVal::Int(10);
    let str_val = ParamVal::Str("10".to_owned());
    assert_eq!(
        compare_param("unknown.cap", "limit", Some(&int_val), Some(&str_val)),
        ParamChangeDirection::Sideways
    );
    assert_eq!(
        compare_param("http.fetch", "max_bytes", Some(&int_val), Some(&str_val)),
        ParamChangeDirection::Sideways
    );
}

#[test]
fn silent_narrowing_policy_defaults_are_fail_closed_for_escalations() {
    assert_eq!(SESSION_AGREEMENT_SCHEMA_VERSION, 1);
    let policy = SilentNarrowingPolicy::default();
    assert!(policy.auto_approve_equivalent);
    assert!(policy.auto_approve_strict_narrowing);
    assert!(policy.require_consent_on_new_required_clause);
    assert!(policy.require_consent_on_new_disclosure_class);
}

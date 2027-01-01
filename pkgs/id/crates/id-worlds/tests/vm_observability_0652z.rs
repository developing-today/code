//! Integration tests for id-worlds VM observability budgets and MetricSlug privacy (Refs #31724).

use std::error::Error;

use id_worlds::vm_observability::{
    BudgetClass, FORBIDDEN_COMPOUND_SLUGS, FORBIDDEN_SLUG_TOKENS, MAX_METRIC_SLUG_LEN, MetricSlug,
    ObservabilityError,
};

#[test]
fn budget_class_latency_and_guest_p95_ceilings_are_monotonic() {
    assert!(!FORBIDDEN_SLUG_TOKENS.is_empty());
    assert!(!FORBIDDEN_COMPOUND_SLUGS.is_empty());
    assert_eq!(MAX_METRIC_SLUG_LEN, 64);

    assert!((BudgetClass::Hz60.target_frame_ms() - 16.7).abs() < f64::EPSILON);
    assert!((BudgetClass::Hz60.max_guest_p95_ms() - 10.0).abs() < f64::EPSILON);
    assert!((BudgetClass::Hz30.target_frame_ms() - 33.3).abs() < f64::EPSILON);
    assert!((BudgetClass::Hz30.max_guest_p95_ms() - 20.0).abs() < f64::EPSILON);
    assert!((BudgetClass::Turn.target_frame_ms() - 250.0).abs() < f64::EPSILON);
    assert!((BudgetClass::Turn.max_guest_p95_ms() - 150.0).abs() < f64::EPSILON);

    for class in [BudgetClass::Hz60, BudgetClass::Hz30, BudgetClass::Turn] {
        assert!(class.max_guest_p95_ms() < class.target_frame_ms());
    }
}

#[test]
fn metric_slug_enforces_ascii_length_and_privacy_denylist() -> Result<(), Box<dyn Error>> {
    let valid = MetricSlug::new("vm.frame_time-p95")?;
    let max_len = "a".repeat(MAX_METRIC_SLUG_LEN);
    let _ = MetricSlug::new(&max_len)?;
    assert_eq!(valid, MetricSlug::new("vm.frame_time-p95")?);

    assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));

    let too_long = "a".repeat(MAX_METRIC_SLUG_LEN + 1);
    assert_eq!(
        MetricSlug::new(&too_long),
        Err(ObservabilityError::SlugTooLong {
            len: MAX_METRIC_SLUG_LEN + 1,
        })
    );

    assert_eq!(
        MetricSlug::new("UpperCase"),
        Err(ObservabilityError::InvalidSlugChar { ch: 'U' })
    );
    assert_eq!(
        MetricSlug::new("bad slug"),
        Err(ObservabilityError::InvalidSlugChar { ch: ' ' })
    );

    assert_eq!(
        MetricSlug::new("guest-secret-v1"),
        Err(ObservabilityError::ForbiddenSlugToken { token: "secret" })
    );
    assert_eq!(
        MetricSlug::new("app.token.count"),
        Err(ObservabilityError::ForbiddenSlugToken { token: "token" })
    );
    // "api-key" splits into segments ["api", "key"]; the segment denylist
    // check runs first (vm_observability.rs MetricSlug::new), so the
    // reported token is "key", not the compound "apikey".
    assert_eq!(
        MetricSlug::new("api-key"),
        Err(ObservabilityError::ForbiddenSlugToken { token: "key" })
    );
    assert_eq!(
        MetricSlug::new("save_payload"),
        Err(ObservabilityError::ForbiddenSlugToken { token: "save" })
    );
    assert_eq!(
        MetricSlug::new("rom.bytes"),
        Err(ObservabilityError::ForbiddenSlugToken { token: "rom" })
    );
    Ok(())
}

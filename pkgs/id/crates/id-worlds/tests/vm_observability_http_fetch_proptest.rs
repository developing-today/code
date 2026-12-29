//! Property-based tests for `vm_observability` (`MetricSlug`, `BudgetClass`)
//! and `world::http_fetch` observability invariants
//! (`id-worlds` audit wave 53, Refs #20785).

use id_worlds::vm_observability::{
    BudgetClass, FORBIDDEN_COMPOUND_SLUGS, FORBIDDEN_SLUG_TOKENS, MAX_METRIC_SLUG_LEN, MetricSlug,
    ObservabilityError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn metric_slug_accepts_safe_low_cardinality_slugs_and_json_roundtrips(
        prefix in "metric_[0-9]{1,4}",
        suffix in "[a-z0-9]{1,12}",
    ) {
        let raw = format!("{prefix}.{suffix}");
        prop_assert!(raw.len() <= MAX_METRIC_SLUG_LEN);

        let slug = MetricSlug::new(&raw)
            .map_err(|err| TestCaseError::fail(format!("valid MetricSlug: {err}")))?;
        prop_assert_eq!(slug.as_str(), raw.as_str());

        let encoded = serde_json::to_string(&slug)
            .map_err(|err| TestCaseError::fail(format!("serialize MetricSlug: {err}")))?;
        let decoded: MetricSlug = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize MetricSlug: {err}")))?;
        prop_assert_eq!(decoded, slug);
    }

    #[test]
    fn metric_slug_rejects_empty_oversized_invalid_chars_and_forbidden_tokens(
        extra in 1usize..=16,
        bad_ch in prop_oneof![Just('A'), Just('Z'), Just('/'), Just(' '), Just('@')],
        tok_idx in 0usize..64,
    ) {
        prop_assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));

        let too_long = "a".repeat(MAX_METRIC_SLUG_LEN.saturating_add(extra));
        prop_assert_eq!(
            MetricSlug::new(&too_long),
            Err(ObservabilityError::SlugTooLong { len: too_long.len() })
        );

        let invalid = format!("ok_{bad_ch}_slug");
        prop_assert_eq!(
            MetricSlug::new(&invalid),
            Err(ObservabilityError::InvalidSlugChar { ch: bad_ch })
        );

        if !FORBIDDEN_SLUG_TOKENS.is_empty() {
            let token = FORBIDDEN_SLUG_TOKENS[tok_idx % FORBIDDEN_SLUG_TOKENS.len()];
            let with_token = format!("safe-{token}-metric");
            prop_assert_eq!(
                MetricSlug::new(&with_token),
                Err(ObservabilityError::ForbiddenSlugToken { token })
            );
        }

        if !FORBIDDEN_COMPOUND_SLUGS.is_empty() {
            let compound = FORBIDDEN_COMPOUND_SLUGS[tok_idx % FORBIDDEN_COMPOUND_SLUGS.len()];
            prop_assert!(matches!(
                MetricSlug::new(compound),
                Err(ObservabilityError::ForbiddenSlugToken { .. })
            ), "expected ForbiddenSlugToken");
        }
    }

    #[test]
    fn budget_class_guest_p95_remains_strictly_below_frame_target(
        class in prop_oneof![
            Just(BudgetClass::Hz60),
            Just(BudgetClass::Hz30),
            Just(BudgetClass::Turn),
        ],
    ) {
        prop_assert!(class.max_guest_p95_ms() > 0.0);
        prop_assert!(class.max_guest_p95_ms() < class.target_frame_ms());

        let encoded = serde_json::to_string(&class)
            .map_err(|err| TestCaseError::fail(format!("serialize BudgetClass: {err}")))?;
        let decoded: BudgetClass = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize BudgetClass: {err}")))?;
        prop_assert_eq!(decoded, class);
    }
}

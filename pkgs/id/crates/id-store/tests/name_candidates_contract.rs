#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::name_candidates::{
    ComparisonProfile, MAX_LABEL_BYTES, NAME_CANDIDATE_DOMAIN, NamePath, RECORD_VERSION,
};

#[test]
fn name_path_validates_components_and_builds_profile_comparison_keys() {
    assert!(!NAME_CANDIDATE_DOMAIN.is_empty());
    assert!(RECORD_VERSION >= 1);
    assert!(MAX_LABEL_BYTES >= 64);

    assert!(NamePath::new(Vec::<String>::new(), ComparisonProfile::Exact).is_err());
    assert!(NamePath::new(vec![""], ComparisonProfile::Exact).is_err());

    let exact_upper = NamePath::new(vec!["Docs", "Guide"], ComparisonProfile::Exact).unwrap();
    let exact_lower = NamePath::new(vec!["docs", "guide"], ComparisonProfile::Exact).unwrap();
    assert_eq!(exact_upper.components(), &["Docs", "Guide"]);
    assert_eq!(exact_upper.profile(), ComparisonProfile::Exact);
    assert_ne!(exact_upper.comparison_key(), exact_lower.comparison_key());

    let fold_upper =
        NamePath::new(vec!["Docs", "Guide"], ComparisonProfile::NfkcCaseFold).unwrap();
    let fold_lower =
        NamePath::new(vec!["docs", "guide"], ComparisonProfile::NfkcCaseFold).unwrap();
    assert_eq!(fold_upper.comparison_key(), fold_lower.comparison_key());
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{Access, Encoding, NamespaceRules};

#[test]
fn encoding_display_and_namespace_rules_defaults() {
    assert_eq!(Encoding::Text.to_string(), "text");
    assert_eq!(Encoding::B64.to_string(), "b64");
    assert_eq!(
        Encoding::Extension("zbase32".to_owned()).to_string(),
        "zbase32"
    );

    let rules = NamespaceRules::default();
    assert_eq!(rules.resolve, Access::Anyone);
    assert_eq!(rules.write, Access::Nobody);
    assert!(rules.case_sensitive_paths);
    assert!(rules.query_params.is_empty());
    assert_eq!(rules.max_url_len, None);
    assert_ne!(rules.write, Access::Policy("admins".to_owned()));
}

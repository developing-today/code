#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::array_shorthand::ShorthandError;
use id_core::namespace_definition::NamespaceId;

#[test]
fn shorthand_error_classes_and_display_strings_are_stable() {
    let ns = NamespaceId::new("records").unwrap();

    let missing = ShorthandError::MissingShorthandPolicy {
        namespace: ns.clone(),
    };
    assert_eq!(missing.class(), "missing_shorthand_policy");
    assert_eq!(missing.to_string(), "missing_shorthand_policy: records");
    assert!((&missing as &dyn Error).source().is_none());

    let wrong_core = ShorthandError::ShorthandRequiresArrayCore { namespace: ns };
    assert_eq!(wrong_core.class(), "shorthand_requires_array_core");
    assert_eq!(
        wrong_core.to_string(),
        "shorthand_requires_array_core: records"
    );

    let too_large = ShorthandError::ExpansionTooLarge;
    assert_eq!(too_large.class(), "expansion_too_large");
    assert_eq!(too_large.to_string(), "expansion_too_large");
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, DeclarationError, Encoding, HandlerId, NamespaceDeclaration, NamespaceRules,
};
use id_core::id_uri::MAX_ID_URI_LEN;

#[test]
fn max_url_len_at_global_limit_succeeds_and_above_fails() {
    let ok_rules = NamespaceRules {
        max_url_len: Some(MAX_ID_URI_LEN),
        ..NamespaceRules::default()
    };
    let decl = NamespaceDeclaration::new(
        "notes",
        CoreType::ArrayAddress,
        HandlerId("notes".to_owned()),
        Encoding::Text,
        ok_rules,
    )
    .unwrap();
    assert_eq!(decl.rules().max_url_len, Some(MAX_ID_URI_LEN));

    let too_high = NamespaceRules {
        max_url_len: Some(MAX_ID_URI_LEN + 1),
        ..NamespaceRules::default()
    };
    let err = NamespaceDeclaration::new(
        "notes",
        CoreType::ArrayAddress,
        HandlerId("notes".to_owned()),
        Encoding::Text,
        too_high,
    )
    .unwrap_err();
    assert_eq!(
        err,
        DeclarationError::LimitTooHigh {
            limit: MAX_ID_URI_LEN + 1,
            max: MAX_ID_URI_LEN,
        }
    );
}

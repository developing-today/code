#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::RecoveryCode;

#[test]
fn parse_folds_case_ambiguous_letters_and_strips_separators() {
    let raw = "iloo-abcd efgh-jkmN-pqrs";
    let parsed = RecoveryCode::parse(raw).unwrap();
    assert_eq!(parsed.canonical(), "1100ABCDEFGHJKMNPQRS");
    assert_eq!(parsed.printed().as_str(), "1100-ABCD-EFGH-JKMN-PQRS");

    let reparsed = RecoveryCode::parse(parsed.printed().as_str()).unwrap();
    assert_eq!(reparsed, parsed);

    let lower_spaced = RecoveryCode::parse("  1100 abcd efgh jkmn pqrs  ").unwrap();
    assert_eq!(lower_spaced, parsed);
}

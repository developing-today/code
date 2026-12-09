#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::RecoveryCode;

#[test]
fn parse_folds_case_separators_and_ambiguous_letters() {
    let parsed = RecoveryCode::parse("iLo0-1100 abcd-efgh jkm2").unwrap();
    assert_eq!(parsed.canonical(), "11001100ABCDEFGHJKM2");
    assert_eq!(parsed.printed().as_str(), "1100-1100-ABCD-EFGH-JKM2");
    assert_eq!(format!("{parsed:?}"), "RecoveryCode(<redacted>)");

    let reparsed = RecoveryCode::parse(parsed.printed().as_str()).unwrap();
    assert_eq!(parsed, reparsed);
}

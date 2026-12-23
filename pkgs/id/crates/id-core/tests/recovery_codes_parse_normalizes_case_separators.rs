//! Integration oracle verifying that `RecoveryCode::parse` strips spaces and
//! hyphens, uppercases ASCII letters, and folds `I`/`L` -> `1` and `O` -> `0`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::RecoveryCode;

#[test]
fn parse_folds_ambiguous_letters_case_and_separators() {
    let parsed = RecoveryCode::parse(" iLo0 - 1234 5678 - abcd efgh ")
        .expect("normalized code must parse");
    assert_eq!(parsed.canonical(), "110012345678ABCDEFGH");
}

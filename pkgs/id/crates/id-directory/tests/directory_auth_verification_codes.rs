#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::directory_auth::{DirectoryAuth, Purpose, PurposeKind};

#[test]
fn verification_code_issue_check_and_single_use() {
    let mut auth = DirectoryAuth::default();
    let now = 500_000;
    let purpose = Purpose::Confirm {
        account: "acct-1".to_owned(),
    };
    let code = auth
        .issue_code(purpose.clone(), "alice@example.com", now)
        .unwrap();
    assert!(!code.is_empty());

    // Wrong code fails, wrong purpose kind fails.
    assert!(
        auth.check_code(
            "alice@example.com",
            PurposeKind::Confirm,
            "000000",
            now + 10
        )
        .is_err()
    );
    assert!(
        auth.check_code("alice@example.com", PurposeKind::SignIn, &code, now + 10)
            .is_err()
    );

    // Correct code with surrounding whitespace succeeds once, then is consumed.
    let padded = format!("  {code}  ");
    let matched = auth
        .check_code("alice@example.com", PurposeKind::Confirm, &padded, now + 20)
        .unwrap();
    assert_eq!(matched, purpose);
    assert!(
        auth.check_code("alice@example.com", PurposeKind::Confirm, &code, now + 21)
            .is_err()
    );
}

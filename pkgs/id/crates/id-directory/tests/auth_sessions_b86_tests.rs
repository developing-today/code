#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::directory_auth::{
    DirectoryAuth, Principal, Purpose, PurposeKind, SESSION_TTL_MS,
};

#[test]
fn session_open_lookup_expiry_and_close_lifecycle() {
    let mut auth = DirectoryAuth::default();
    let now = 1_000_000;
    let token = auth
        .open_session(Principal::Account("acct-1".to_owned()), now)
        .expect("open session");
    assert!(token.starts_with("sess."));

    assert_eq!(
        auth.principal(&token, now + 1),
        Some(Principal::Account("acct-1".to_owned()))
    );
    assert_eq!(auth.principal(&token, now + SESSION_TTL_MS), None);

    let admin_tok = auth
        .open_session(Principal::Admin, now)
        .expect("open admin");
    assert_eq!(auth.principal(&admin_tok, now + 50), Some(Principal::Admin));
    auth.close_session(&admin_tok);
    assert_eq!(auth.principal(&admin_tok, now + 50), None);
}

#[test]
fn issue_code_enforces_resend_cooldown_and_verifies_once() {
    let mut auth = DirectoryAuth::default();
    let now = 5_000_000;
    let purpose = Purpose::Confirm {
        account: "acct-2".to_owned(),
    };

    let code = auth
        .issue_code(purpose.clone(), "user@example.com", now)
        .expect("issue first code");
    assert_eq!(code.len(), 6);

    // Immediate resend within cooldown fails
    assert!(
        auth.issue_code(purpose.clone(), "user@example.com", now + 1_000)
            .is_err()
    );

    let verified = auth
        .check_code("user@example.com", PurposeKind::Confirm, &code, now + 2_000)
        .expect("code verifies");
    assert_eq!(verified, purpose);

    // Reusing the same code after consumption fails
    assert!(
        auth.check_code("user@example.com", PurposeKind::Confirm, &code, now + 3_000)
            .is_err()
    );
}

#[test]
fn wrong_purpose_kind_or_wrong_code_is_rejected() {
    let mut auth = DirectoryAuth::default();
    let now = 9_000_000;
    let code = auth
        .issue_code(
            Purpose::SignIn {
                account: "acct-3".to_owned(),
            },
            "signin@example.com",
            now,
        )
        .expect("issue sign-in code");

    assert!(
        auth.check_code("signin@example.com", PurposeKind::Confirm, &code, now + 100)
            .is_err()
    );
    assert!(
        auth.check_code(
            "signin@example.com",
            PurposeKind::SignIn,
            "000000",
            now + 100
        )
        .is_err()
    );
}

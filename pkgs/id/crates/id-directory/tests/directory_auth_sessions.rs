#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::directory_auth::{DirectoryAuth, Principal, SESSION_TTL_MS};

#[test]
fn session_open_lookup_expiry_and_close() {
    let mut auth = DirectoryAuth::default();
    let now = 1_000_000;
    let tok = auth
        .open_session(Principal::Account("alice".to_owned()), now)
        .unwrap();

    assert_eq!(
        auth.principal(&tok, now + 1),
        Some(Principal::Account("alice".to_owned()))
    );
    assert_eq!(auth.principal(&tok, now + SESSION_TTL_MS), None);

    let admin_tok = auth.open_session(Principal::Admin, now).unwrap();
    assert_eq!(auth.principal(&admin_tok, now + 5), Some(Principal::Admin));
    auth.close_session(&admin_tok);
    assert_eq!(auth.principal(&admin_tok, now + 5), None);
}

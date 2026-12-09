#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::session::{
    ACCOUNT_SESSION_COOKIE, SESSION_ESTABLISH_LIMIT, SESSION_ESTABLISH_WINDOW_SECS,
    SESSION_TTL_SECS, SessionStore, session_cookie_header, session_token_from_cookie,
};

#[test]
fn session_constants_and_cookie_round_trip() {
    assert!(!ACCOUNT_SESSION_COOKIE.is_empty());
    assert!(SESSION_TTL_SECS > 0);
    assert!(SESSION_ESTABLISH_LIMIT > 0);
    assert!(SESSION_ESTABLISH_WINDOW_SECS > 0);

    let header = session_cookie_header("tok-123", true);
    assert!(header.contains(ACCOUNT_SESSION_COOKIE));
    assert!(header.contains("tok-123"));
    assert!(header.contains("HttpOnly"));
    assert!(header.contains("Secure"));

    let cookie_val = format!("other=1; {ACCOUNT_SESSION_COOKIE}=tok-123; extra=2");
    assert_eq!(
        session_token_from_cookie(Some(&cookie_val)).as_deref(),
        Some("tok-123")
    );
    assert!(session_token_from_cookie(None).is_none());
    assert!(session_token_from_cookie(Some("other=1")).is_none());
}

#[test]
fn session_store_create_get_and_revoke() {
    let store = SessionStore::new();
    let tok1 = store.create("acct-1", "github:alice");
    let tok2 = store.create_with_factors(
        "acct-1",
        "google:alice",
        vec!["provider:google:alice".to_owned()],
    );
    let tok_other = store.create("acct-2", "github:bob");

    let s1 = store.get(&tok1).unwrap();
    assert_eq!(s1.account_id, "acct-1");
    assert_eq!(s1.identity, "github:alice");

    let s2 = store.get(&tok2).unwrap();
    assert_eq!(s2.account_id, "acct-1");
    assert_eq!(s2.satisfied_factors, vec!["provider:google:alice"]);

    store.revoke(&tok1);
    assert!(store.get(&tok1).is_none());
    assert!(store.get(&tok2).is_some());

    store.revoke_account("acct-1");
    assert!(store.get(&tok2).is_none());
    assert!(store.get(&tok_other).is_some());
}

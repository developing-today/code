#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::audit::AuditLog;

#[test]
fn audit_log_records_and_returns_entries_in_order() {
    let log = AuditLog::open(None).unwrap();
    assert!(log.entries().unwrap().is_empty());

    log.record(
        "/authorize",
        "allow",
        "pkce_ok",
        Some("client-alpha"),
        Some("github:octocat"),
    );
    log.record("/token", "deny", "invalid_grant", None, None);

    let entries = log.entries().unwrap();
    assert_eq!(entries.len(), 2);

    assert_eq!(entries[0].endpoint, "/authorize");
    assert_eq!(entries[0].outcome, "allow");
    assert_eq!(entries[0].reason, "pkce_ok");
    assert_eq!(entries[0].client_id.as_deref(), Some("client-alpha"));
    assert_eq!(entries[0].identity.as_deref(), Some("github:octocat"));
    assert!(entries[0].ts_unix > 0);

    assert_eq!(entries[1].endpoint, "/token");
    assert_eq!(entries[1].outcome, "deny");
    assert_eq!(entries[1].reason, "invalid_grant");
    assert!(entries[1].client_id.is_none());
    assert!(entries[1].identity.is_none());
}

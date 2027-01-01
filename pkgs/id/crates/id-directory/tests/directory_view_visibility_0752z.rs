//! Observability, session-expiry accounting, and viewer-resolution regression
//! tests for `id_directory::directory_auth` and `id_directory::directory_view`.

use id_directory::directory::Directory;
use id_directory::directory_auth::{
    Caller, DirectoryAuth, Principal, SESSION_TTL_MS, SIGNED_WINDOW_MS,
};
use id_directory::directory_view::{DirectoryView, Viewer};

#[test]
fn auth_constants_and_session_lifecycle_metrics_track_expiry() {
    assert_eq!(SESSION_TTL_MS, 12 * 60 * 60 * 1000);
    assert_eq!(SIGNED_WINDOW_MS, 5 * 60 * 1000);

    let mut auth = DirectoryAuth::default();
    assert_eq!(auth.session_count(), 0);
    assert_eq!(auth.active_session_count(1_000), 0);
    assert_eq!(auth.pending_code_count(), 0);

    let token_res = auth.open_session(Principal::Admin, 1_000);
    assert!(token_res.is_ok());
    let token = token_res.unwrap_or_default();
    assert_eq!(auth.session_count(), 1);
    assert_eq!(auth.active_session_count(1_000), 1);

    let active_principal = auth.principal(&token, 1_000 + SESSION_TTL_MS - 1);
    assert_eq!(active_principal, Some(Principal::Admin));
    assert!(active_principal.as_ref().is_some_and(Principal::is_admin));
    assert_eq!(
        active_principal.as_ref().and_then(Principal::account_id),
        None
    );

    // Past SESSION_TTL_MS the session is no longer active.
    let expired_at = 1_000 + SESSION_TTL_MS + 1;
    assert_eq!(auth.active_session_count(expired_at), 0);
    assert_eq!(auth.principal(&token, expired_at), None);

    let second = auth.open_session(Principal::Account(String::from("acct-1")), 5_000);
    assert!(second.is_ok());
    let tok2 = second.unwrap_or_default();
    auth.close_session(&tok2);
    assert_eq!(auth.principal(&tok2, 5_001), None);
}

#[test]
fn viewer_resolve_enforces_admin_session_and_unknown_credential_rules() {
    let dir = Directory::new();
    let mut auth = DirectoryAuth::default();

    let anon = Caller::default();
    assert!(anon.is_anonymous());
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &anon, 100).ok(),
        Some(Viewer::Anonymous)
    );

    let admin_caller = Caller {
        admin: true,
        ..Caller::default()
    };
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &admin_caller, 100).ok(),
        Some(Viewer::Admin)
    );

    let bad_cred = Caller {
        credential: Some(String::from("unknown-cred")),
        ..Caller::default()
    };
    assert!(Viewer::resolve(&dir, &mut auth, &bad_cred, 100).is_err());

    let admin_tok = auth.open_session(Principal::Admin, 100).unwrap_or_default();
    let session_caller = Caller {
        session: Some(admin_tok),
        ..Caller::default()
    };
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &session_caller, 200).ok(),
        Some(Viewer::Admin)
    );
}

#[test]
fn directory_view_omits_empty_observability_vectors_in_json() {
    let view = DirectoryView {
        viewer: String::from("anonymous"),
        accounts: Vec::new(),
        groups: Vec::new(),
        deliveries: Vec::new(),
        waiting: Vec::new(),
        voided: Vec::new(),
        frozen: Vec::new(),
    };

    let serialized = serde_json::to_string(&view);
    assert!(serialized.is_ok());
    let json = serialized.unwrap_or_default();
    assert!(!json.contains("\"deliveries\""));
    assert!(!json.contains("\"waiting\""));
    assert!(!json.contains("\"voided\""));
    assert!(!json.contains("\"frozen\""));

    let decoded: Result<DirectoryView, _> = serde_json::from_str(&json);
    assert_eq!(decoded.ok(), Some(view));
}

//! Integration contract tests for `id_store::login_authorizer` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;

use id_store::login_authorizer::{
    LoginAuthorizer, LoginRoute, MAX_LOGIN_SESSIONS, MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;
use redb::Database;
use tempfile::tempdir;

#[test]
fn route_table_methods_paths_and_limits() {
    assert_eq!(MAX_PENDING_LOGINS, 1024);
    assert_eq!(MAX_LOGIN_SESSIONS, 1024);
    assert_eq!(MAX_PENDING_OIDC_LOGINS, 1024);

    let table = [
        (LoginRoute::EnrolBinding, "POST", "/login/bindings"),
        (LoginRoute::UpdateBinding, "PUT", "/login/bindings"),
        (LoginRoute::ReadBinding, "GET", "/login/bindings"),
        (LoginRoute::IssueChallenge, "POST", "/login/challenges"),
        (
            LoginRoute::VerifyChallenge,
            "POST",
            "/login/challenges/verify",
        ),
        (
            LoginRoute::OpaqueRegistrationStart,
            "POST",
            "/login/opaque/register/start",
        ),
        (
            LoginRoute::OpaqueRegistrationFinish,
            "POST",
            "/login/opaque/register/finish",
        ),
        (
            LoginRoute::OpaqueLoginStart,
            "POST",
            "/login/opaque/login/start",
        ),
        (
            LoginRoute::OpaqueLoginFinish,
            "POST",
            "/login/opaque/login/finish",
        ),
        (LoginRoute::OidcLoginStart, "POST", "/login/oidc/start"),
        (LoginRoute::OidcLoginFinish, "POST", "/login/oidc/finish"),
        (
            LoginRoute::EnrolWithSession,
            "POST",
            "/login/session/bindings",
        ),
    ];
    for (route, method, path) in table {
        assert_eq!(route.method(), method);
        assert_eq!(route.path(), path);
    }
}

#[test]
fn authorizer_constructs_with_binding_store() {
    let dir = tempdir().unwrap();
    let db = Arc::new(Database::create(dir.path().join("auth.redb")).unwrap());
    let store = LoginBindingStore::new(db).unwrap();
    let auth = LoginAuthorizer::new(store, "https://id.example", 300).unwrap();
    assert!(format!("{auth:?}").contains("LoginAuthorizer"));
}

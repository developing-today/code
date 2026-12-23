#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::directory::Directory;
use id_directory::directory_auth::{Caller, DirectoryAuth, Principal};
use id_directory::directory_view::Viewer;

#[test]
fn viewer_resolve_defaults_to_anonymous_and_honors_admin_flag() {
    let dir = Directory::default();
    let mut auth = DirectoryAuth::default();

    let anon = Viewer::resolve(&dir, &mut auth, &Caller::default(), 1_000)
        .expect("anonymous resolves");
    assert_eq!(anon, Viewer::Anonymous);

    let admin_caller = Caller {
        admin: true,
        ..Caller::default()
    };
    let admin = Viewer::resolve(&dir, &mut auth, &admin_caller, 1_000)
        .expect("admin resolves");
    assert_eq!(admin, Viewer::Admin);
}

#[test]
fn viewer_resolve_rejects_unknown_credential_and_expired_session() {
    let dir = Directory::default();
    let mut auth = DirectoryAuth::default();

    let bad_cred = Caller::from_secret("unknown-credential");
    assert!(Viewer::resolve(&dir, &mut auth, &bad_cred, 1_000).is_err());

    let bad_sess = Caller::from_secret("sess.nonexistent");
    assert!(Viewer::resolve(&dir, &mut auth, &bad_sess, 1_000).is_err());
}

#[test]
fn viewer_resolve_accepts_active_admin_session() {
    let dir = Directory::default();
    let mut auth = DirectoryAuth::default();
    let token = auth
        .open_session(Principal::Admin, 1_000)
        .expect("open admin session");

    let caller = Caller::from_secret(&token);
    let viewer = Viewer::resolve(&dir, &mut auth, &caller, 2_000)
        .expect("active admin session resolves");
    assert_eq!(viewer, Viewer::Admin);
}

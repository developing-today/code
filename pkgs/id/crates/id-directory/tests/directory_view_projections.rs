#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::directory::{Directory, Level};
use id_directory::directory_auth::{Caller, DirectoryAuth, Principal};
use id_directory::directory_view::{
    AccountView, DirectoryView, FrozenView, Line, Viewer, VoidedView, WaitingView, account_labels,
    level_name, parse_line, render_text,
};

#[test]
fn viewer_resolution_and_line_parsing() {
    let mut dir = Directory::new();
    let (cred, _) = dir.sign_up("Alice").unwrap();
    let alice = dir.account_for(&cred).unwrap();
    let mut auth = DirectoryAuth::default();

    let anon = Caller::default();
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &anon, 100).unwrap(),
        Viewer::Anonymous
    );

    let by_cred = Caller::from_secret(&cred);
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &by_cred, 100).unwrap(),
        Viewer::Account(alice.clone())
    );

    let sess = auth.open_session(Principal::Admin, 100).unwrap();
    let by_sess = Caller {
        session: Some(sess),
        ..Caller::default()
    };
    assert_eq!(
        Viewer::resolve(&dir, &mut auth, &by_sess, 101).unwrap(),
        Viewer::Admin
    );

    assert!(matches!(parse_line("   ").unwrap(), Line::Blank));
    assert!(matches!(parse_line("help").unwrap(), Line::Help));
    assert!(matches!(parse_line("quit").unwrap(), Line::Quit));
}

#[test]
fn level_names_status_views_and_render_text() {
    assert_eq!(level_name(Level::Access), "access");
    assert_eq!(level_name(Level::Admin), "admin");

    let w = WaitingView::new("ev-1", "dep-0");
    assert_eq!(w.id, "ev-1");
    assert_eq!(w.missing, "dep-0");

    let v = VoidedView::new("ev-2", "rem-1");
    assert_eq!(v.voided_by(), "rem-1");

    let f = FrozenView::new("auth-1", 4, "proof-hash");
    assert_eq!(f.author(), "auth-1");

    let accounts = vec![AccountView {
        id: "acct-1".to_owned(),
        name: "Alice".to_owned(),
        petname: None,
        verified: Some(true),
        keys: None,
        emails: None,
        scopes: None,
        friends: None,
        incoming: None,
        outgoing: None,
    }];
    assert_eq!(account_labels(&accounts).len(), 1);

    let view = DirectoryView {
        viewer: "anonymous".to_owned(),
        accounts,
        groups: Vec::new(),
        deliveries: Vec::new(),
        waiting: vec![w],
        voided: vec![v],
        frozen: vec![f],
    };
    let rendered = render_text(&view);
    assert!(rendered.contains("Alice"));
}

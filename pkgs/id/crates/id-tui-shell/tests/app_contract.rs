#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::app::{App, Input, RECONNECTING, Step};
use id_tui_shell::frames::ModuleIdentity;
use id_tui_shell::keys::Key;

#[test]
fn app_initializes_with_capability_and_optional_module_identity() {
    assert_eq!(RECONNECTING, "reconnecting");

    let app = App::new("cap-alpha");
    assert_eq!(app.capability(), "cap-alpha");
    assert!(app.module_identity().is_none());

    let ident = ModuleIdentity::module("sha256-deadbeef");
    let verified = App::with_module_identity("cap-beta", ident.clone());
    assert_eq!(verified.capability(), "cap-beta");
    assert_eq!(verified.module_identity(), Some(&ident));
}

#[test]
fn app_handles_quit_and_host_closed_inputs() {
    let mut app = App::new("cap-alpha");
    let steps = app.handle(Input::Key(Key::Esc)).unwrap();
    assert_eq!(steps, vec![Step::Quit]);

    let closed_steps = app.handle(Input::HostClosed).unwrap();
    assert!(closed_steps.contains(&Step::Reconnect));
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command,
};
use p2panda_core::Hash;

#[test]
fn thread_text_parse_and_format_roundtrips() {
    assert!(USAGE.contains("propose"));
    assert!(USAGE.contains("resolve"));
    assert!(USAGE.contains("accept"));

    let h = Hash::digest(b"thread-1");
    let no_action_line = format!("resolve {h} no-action");
    let parsed = parse_command(&no_action_line).unwrap();
    let formatted = format_command(&parsed).unwrap();
    assert_eq!(formatted, no_action_line);

    let accept_line = format!("accept {h}");
    let accepted = parse_command(&accept_line).unwrap();
    assert_eq!(accepted, ThreadCommand::Accept { proposal: h });
    assert_eq!(format_command(&accepted).unwrap(), accept_line);
}

#[test]
fn thread_text_rejects_unknown_or_malformed_commands() {
    assert!(matches!(
        parse_command(""),
        Err(ThreadTextError::Syntax(_))
    ));
    assert!(matches!(
        parse_command("resolve"),
        Err(ThreadTextError::Syntax(_))
    ));
    assert!(matches!(
        parse_command("unknown-verb arg"),
        Err(ThreadTextError::Syntax(_))
    ));
}

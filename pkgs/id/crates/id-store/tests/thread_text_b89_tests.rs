#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::thread_resolution::{
    ChatResolution, ThreadAuthority, ThreadEvent, ThreadEventRecord, project_threads,
};
use id_store::thread_text::{
    ThreadCommand, ThreadTextError, USAGE, format_command, parse_command, render_projection,
};
use p2panda_core::Hash;

struct AllowAll;

impl ThreadAuthority for AllowAll {
    fn may_resolve(&self, _thread: &Hash, _author: &[u8; 32]) -> bool {
        true
    }
    fn may_write(&self, _object: &id_store::chat_anchor::ObjectRef, _author: &[u8; 32]) -> bool {
        true
    }
}

#[test]
fn parse_and_format_resolve_no_action_and_withdraw_roundtrip() {
    assert!(USAGE.contains("resolve"));
    let thread = Hash::digest(b"t-1");
    let line = format!("resolve {} no-action", thread.to_hex());
    let cmd = parse_command(&line).unwrap();
    assert_eq!(
        cmd,
        ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(thread)))
    );
    assert_eq!(format_command(&cmd).unwrap(), line);

    let prop = Hash::digest(b"p-1");
    let withdraw_line = format!("withdraw {}", prop.to_hex());
    let withdraw_cmd = parse_command(&withdraw_line).unwrap();
    assert_eq!(format_command(&withdraw_cmd).unwrap(), withdraw_line);

    let accept_line = format!("accept {}", prop.to_hex());
    let accept_cmd = parse_command(&accept_line).unwrap();
    assert_eq!(accept_cmd, ThreadCommand::Accept { proposal: prop });
    assert_eq!(format_command(&accept_cmd).unwrap(), accept_line);
}

#[test]
fn parse_command_rejects_malformed_syntax_and_bad_hex() {
    assert!(matches!(parse_command(""), Err(ThreadTextError::Syntax(_))));
    assert!(matches!(
        parse_command("unknown command"),
        Err(ThreadTextError::Syntax(_))
    ));
    assert!(matches!(
        parse_command("accept not-a-hash"),
        Err(ThreadTextError::Syntax(_))
    ));
}

#[test]
fn render_projection_outputs_resolved_thread_summary() {
    let thread = Hash::digest(b"t-render");
    let proj = project_threads(
        vec![ThreadEventRecord {
            id: Hash::digest(b"ev-render"),
            author: [30u8; 32],
            after: vec![],
            backlink: None,
            event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
        }],
        vec![],
        &AllowAll,
    );
    let rendered = render_projection(&proj, &|_| None);
    assert!(rendered.contains(&thread.to_hex()));
}

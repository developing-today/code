#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::directory::Level;
use id_directory::directory_view::{
    FrozenView, Line, VoidedView, WaitingView, level_name, parse_line,
};

#[test]
fn status_views_format_canonical_reason_strings() {
    let waiting = WaitingView::new("ev-1", "deadbeef");
    assert_eq!(waiting.reason, "waiting: missing deadbeef");

    let voided = VoidedView::new("ev-2", "rem-99");
    assert_eq!(voided.reason, "voided: concurrent with rem-99");
    assert_eq!(voided.voided_by(), "rem-99");
    assert_eq!(voided.authority(), "rem-99");

    let frozen = FrozenView::new("author-a", 42, "fork-hash");
    assert_eq!(frozen.reason, "frozen: fork at seq 42");
    assert_eq!(frozen.author(), "author-a");
}

#[test]
fn parse_line_recognizes_blank_help_and_quit_commands() {
    assert_eq!(parse_line("   ").expect("blank"), Line::Blank);
    assert_eq!(parse_line("help").expect("help"), Line::Help);
    assert_eq!(parse_line("quit").expect("quit"), Line::Quit);
    assert_eq!(parse_line("exit").expect("exit"), Line::Quit);
}

#[test]
fn level_names_cover_every_group_level() {
    assert_eq!(level_name(Level::Access), "access");
    assert_eq!(level_name(Level::Read), "read");
    assert_eq!(level_name(Level::Write), "write");
    assert_eq!(level_name(Level::Manage), "manage");
    assert_eq!(level_name(Level::Moderator), "moderator");
    assert_eq!(level_name(Level::Admin), "admin");
}

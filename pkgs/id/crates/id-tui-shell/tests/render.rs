//! Renderer oracles (issue #12818): the projected panels drawn into
//! ratatui's test backend. The rows checked here are what a terminal of
//! that size shows for the recorded session.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use id_tui_shell::frames;
use id_tui_shell::keys::{Action, Key, Keys};
use id_tui_shell::present::{self, Panels};
use id_tui_shell::render::{self, Focus, Prompt};
use id_tui_shell::session::Session;
use id_tui_shell::term;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::Event;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use serde_json::Value;

fn recorded_panels() -> Panels {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/sessions/tui.jsonl");
    let mut session = Session::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let entry: Value = serde_json::from_str(line).unwrap();
        if entry["from"] == "server" {
            session.apply(&entry["frame"]).unwrap();
        }
    }
    present::project(&session)
}

fn draw(width: u16, height: u16, panels: &Panels, prompt: &Prompt) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| render::draw(frame, panels, prompt))
        .unwrap();
    terminal
}

fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer.cell((x, y)).unwrap().symbol().to_owned())
        .collect()
}

fn rows(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height).map(|y| row(buffer, y)).collect()
}

fn shows(buffer: &Buffer, text: &str) -> bool {
    rows(buffer).iter().any(|row| row.contains(text))
}

#[test]
fn the_layout_splits_into_three_panels_and_an_input_line() {
    let areas = render::areas(Rect::new(0, 0, 80, 24));
    assert_eq!(areas.input, Rect::new(0, 21, 80, 3));
    assert_eq!(areas.selector, Rect::new(0, 0, 20, 21));
    assert_eq!(areas.document.x, 20);
    assert_eq!(areas.chat.x, 20);
    assert_eq!(areas.document.y + areas.document.height, areas.chat.y);
    assert_eq!(areas.chat.y + areas.chat.height, 21);
}

#[test]
fn the_recorded_session_is_drawn_in_its_panels() {
    let panels = recorded_panels();
    let terminal = draw(80, 24, &panels, &Prompt::default());
    let buffer = terminal.backend().buffer();
    for title in [
        render::SELECTOR_TITLE,
        render::DOCUMENT_TITLE,
        render::CHAT_TITLE,
        render::INPUT_TITLE,
    ] {
        assert!(shows(buffer, title), "missing {title:?}");
    }
    for line in panels
        .selector
        .iter()
        .chain(&panels.document)
        .chain(&panels.chat)
        .filter(|line| !line.is_empty())
    {
        assert!(
            shows(buffer, line),
            "missing {line:?}\n{}",
            rows(buffer).join("\n")
        );
    }
    let areas = render::areas(buffer.area);
    assert!(row(buffer, areas.selector.y + 1).contains("room/lobby  Lobby"));
    assert!(row(buffer, areas.document.y + 1).contains("Ship the update?"));
    assert!(row(buffer, areas.chat.y + 1).contains("[5] ann sent input (1 byte)"));
    assert!(row(buffer, areas.input.y + 1).contains(render::PROMPT.trim_end()));
}

#[test]
fn a_short_chat_panel_keeps_the_newest_line() {
    let panels = Panels {
        selector: vec![],
        document: vec![],
        chat: (1..=30).map(|n| format!("[{n}] line {n}")).collect(),
        form_field_count: 0,
    };
    let terminal = draw(60, 16, &panels, &Prompt::default());
    let buffer = terminal.backend().buffer();
    assert!(shows(buffer, "[30] line 30"));
    assert!(!shows(buffer, "[1] line 1 "));
}

#[test]
fn the_cursor_follows_the_typed_text() {
    let prompt = Prompt {
        text: "hey".to_owned(),
        ..Prompt::default()
    };
    let mut terminal = draw(60, 16, &Panels::default(), &prompt);
    let areas = render::areas(Rect::new(0, 0, 60, 16));
    assert!(row(terminal.backend().buffer(), areas.input.y + 1).contains("> hey"));
    let cursor = terminal.get_cursor_position().unwrap();
    assert_eq!(
        cursor,
        Position::new(areas.input.x + 1 + 5, areas.input.y + 1)
    );
}

#[test]
fn typed_and_status_text_are_escape_free() {
    let prompt = Prompt {
        text: "a\u{1b}[2Jb".to_owned(),
        focus: Focus::Chat,
        status: Some("reconnecting\u{7}".to_owned()),
    };
    let terminal = draw(60, 16, &Panels::default(), &prompt);
    let buffer = terminal.backend().buffer();
    assert!(shows(buffer, "> a\u{fffd}[2Jb"));
    assert!(shows(buffer, "reconnecting\u{fffd}"));
    for row in rows(buffer) {
        assert!(!row.chars().any(char::is_control), "control in {row:?}");
    }
}

#[test]
fn the_focused_panel_has_a_bold_border() {
    let prompt = Prompt {
        focus: Focus::Selector,
        ..Prompt::default()
    };
    let terminal = draw(60, 16, &Panels::default(), &prompt);
    let buffer = terminal.backend().buffer();
    let areas = render::areas(buffer.area);
    let corner = |rect: Rect| buffer.cell((rect.x, rect.y)).unwrap().modifier;
    assert!(corner(areas.selector).contains(Modifier::BOLD));
    assert!(!corner(areas.chat).contains(Modifier::BOLD));
    assert!(!corner(areas.input).contains(Modifier::BOLD));
}

/// Oracle: after each focus switch the selected content gets the whole
/// narrow terminal, and control hints are visible below the input.
#[test]
fn compact_terminals_show_the_focused_panel_and_navigation() {
    let panels = Panels {
        selector: vec!["room/across-the-harbor".into()],
        document: vec!["full-width document".into()],
        chat: vec!["full-width message".into()],
        form_field_count: 0,
    };
    for (focus, visible) in [
        (Focus::Selector, "room/across-the-harbor"),
        (Focus::Document, "full-width document"),
        (Focus::Chat, "full-width message"),
    ] {
        let prompt = Prompt {
            focus,
            ..Prompt::default()
        };
        let terminal = draw(36, 9, &panels, &prompt);
        assert!(shows(terminal.backend().buffer(), visible));
        assert!(shows(terminal.backend().buffer(), "Tab"));
    }
}

/// Oracle: the visible draft is a complete grapheme suffix, followed
/// by a spare cursor cell inside the prompt even on tiny viewports.
#[test]
fn long_unicode_drafts_scroll_without_splitting_characters() {
    let prompt = Prompt {
        text: format!("{}界e\u{301}!", "x".repeat(150)),
        ..Prompt::default()
    };
    for width in 5..=72 {
        let mut terminal = draw(width, 10, &Panels::default(), &prompt);
        let cursor = terminal.get_cursor_position().unwrap();
        assert_eq!(cursor.y, 8);
        assert!((1..width - 1).contains(&cursor.x));
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer.cell(cursor).unwrap().symbol(), " ");
        if width >= 9 {
            assert!(shows(buffer, "界"));
            assert!(shows(buffer, "e\u{301}!"));
        }
    }
    for height in 1..=3 {
        for width in 1..=4 {
            draw(width, height, &Panels::default(), &prompt);
        }
    }
}

#[test]
fn test_a_joined_emoji_enters_the_visible_draft_as_one_grapheme() {
    let emoji = "👩\u{200D}💻";
    let prompt = Prompt {
        text: format!("{}{}!", "x".repeat(64), emoji),
        focus: Focus::Chat,
        ..Prompt::default()
    };
    let panels = Panels::default();
    let mut narrow = draw(7, 10, &panels, &prompt);
    let cursor = narrow.get_cursor_position().unwrap();
    let narrow = narrow.backend().buffer();
    assert_eq!(cursor, Position::new(4, 8));
    assert_eq!(narrow.cell(Position::new(3, 8)).unwrap().symbol(), "!");
    assert_eq!(narrow.cell(cursor).unwrap().symbol(), " ");
    assert!(!shows(narrow, "👩"));
    assert!(!shows(narrow, "💻"));

    let mut wider = draw(8, 10, &panels, &prompt);
    let cursor = wider.get_cursor_position().unwrap();
    let wider = wider.backend().buffer();
    assert_eq!(cursor, Position::new(6, 8));
    assert_eq!(wider.cell(Position::new(3, 8)).unwrap().symbol(), emoji);
    assert_eq!(wider.cell(Position::new(5, 8)).unwrap().symbol(), "!");
    assert_eq!(wider.cell(cursor).unwrap().symbol(), " ");
}

#[test]
fn a_live_resize_preserves_the_draft_and_reflows_the_chat_tail() {
    let mut keys = Keys::new("tui-capability");
    let panels = Panels {
        chat: (1..=30).map(|n| format!("message {n:02}")).collect(),
        ..Panels::default()
    };
    let mut terminal = draw(80, 24, &panels, &keys.prompt);
    for c in "meet at".chars() {
        assert_eq!(keys.handle(Key::Char(c)).unwrap(), Action::Redraw);
    }

    for (width, height, draft, cursor_column) in [(36, 9, "meet at", 10), (80, 24, "meet at 7", 12)]
    {
        terminal.backend_mut().resize(width, height);
        let event = term::key(&Event::Resize(width, height)).unwrap();
        assert_eq!(
            keys.handle(event).unwrap(),
            Action::Send(frames::resize(width, height).unwrap())
        );
        assert_eq!(keys.prompt.text, draft);
        assert_eq!(keys.prompt.focus, Focus::Chat);

        terminal
            .draw(|frame| render::draw(frame, &panels, &keys.prompt))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer.area, Rect::new(0, 0, width, height));
        let input_row = height - 2;
        assert!(row(buffer, input_row).contains(&format!("> {draft}")));
        assert!(shows(buffer, "message 30"));
        assert!(!shows(buffer, "message 01"));
        assert_eq!(shows(buffer, "message 26"), width == 80);
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            Position::new(cursor_column, input_row)
        );

        if width == 36 {
            for c in " 7".chars() {
                assert_eq!(keys.handle(Key::Char(c)).unwrap(), Action::Redraw);
            }
        }
    }
    assert_eq!(
        keys.handle(Key::Enter).unwrap(),
        Action::Send(frames::chat("meet at 7", None).unwrap())
    );
}

#[test]
fn deleting_a_clipped_grapheme_preserves_the_wire_draft() {
    let panels = Panels::default();
    let mut keys = Keys::new("tui-capability");
    let emoji = "👩\u{200D}💻";
    for c in "hello".chars().chain(emoji.chars()) {
        assert_eq!(keys.handle(Key::Char(c)).unwrap(), Action::Redraw);
    }
    let mut terminal = draw(8, 10, &panels, &keys.prompt);
    assert!(shows(terminal.backend().buffer(), emoji));

    terminal.backend_mut().resize(6, 10);
    let resized = term::key(&Event::Resize(6, 10)).unwrap();
    assert_eq!(
        keys.handle(resized).unwrap(),
        Action::Send(frames::resize(6, 10).unwrap())
    );
    terminal
        .draw(|frame| render::draw(frame, &panels, &keys.prompt))
        .unwrap();
    assert!(!shows(terminal.backend().buffer(), "👩"));
    assert!(!shows(terminal.backend().buffer(), "💻"));
    assert_eq!(keys.prompt.text, format!("hello{emoji}"));

    assert_eq!(keys.handle(Key::Backspace).unwrap(), Action::Redraw);
    terminal
        .draw(|frame| render::draw(frame, &panels, &keys.prompt))
        .unwrap();
    let cursor = terminal.get_cursor_position().unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(cursor, Position::new(4, 8));
    assert_eq!(buffer.cell(Position::new(3, 8)).unwrap().symbol(), "o");
    assert_eq!(buffer.cell(cursor).unwrap().symbol(), " ");
    assert_eq!(
        keys.handle(Key::Enter).unwrap(),
        Action::Send(frames::chat("hello", None).unwrap())
    );
}

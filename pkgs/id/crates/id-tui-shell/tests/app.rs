//! Session loop oracles (issue #12818): the recorded sessions under
//! `contract/sessions/` drive [`App`] the way the binary does, so the
//! join, read, act and reconnect workflow is checked without a
//! terminal or a network.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use id_tui_shell::app::{App, Input, RECONNECTING, Step};
use id_tui_shell::frames::{self, ModuleIdentity};
use id_tui_shell::keys::Key;
use id_tui_shell::render::Focus;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::{Value, json};

const CAPABILITY: &str = "tui-capability";

/// The recorded frames of one session, split by who sent them.
fn recorded(name: &str) -> (Vec<Value>, Vec<Value>) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/sessions")
        .join(name);
    let mut client = Vec::new();
    let mut server = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let entry: Value = serde_json::from_str(line).unwrap();
        let frame = entry["frame"].clone();
        match entry["from"].as_str().unwrap() {
            "client" => client.push(frame),
            "server" => server.push(frame),
            other => panic!("unexpected sender {other}"),
        }
    }
    (client, server)
}

fn host(app: &mut App, frame: &Value) {
    assert_eq!(app.handle(Input::Host(frame.clone())), None);
}

fn key(app: &mut App, key: Key) -> Option<Step> {
    app.handle(Input::Key(key))
}

#[test]
fn opening_frames_join_size_the_screen_and_ask_for_rooms() {
    let (client, _) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    let opening = app.opening_frames(80, 24).unwrap();
    assert_eq!(opening.len(), 3);
    assert_eq!(opening[0], client[0], "the recorded fresh join");
    assert_eq!(opening[1]["type"], json!("resize"));
    assert_eq!(opening[1]["width"], json!(80));
    assert_eq!(opening[1]["height"], json!(24));
    assert_eq!(opening[2], client[1], "the recorded records request");
}

#[test]
fn an_oversize_terminal_is_clamped_into_the_contract() {
    let mut app = App::new(CAPABILITY);
    let opening = app.opening_frames(u16::MAX, 0).unwrap();
    assert_eq!(opening[1]["width"], json!(500));
    assert_eq!(opening[1]["height"], json!(1));
}

#[test]
fn the_recorded_session_folds_and_keys_send_its_client_frames() {
    let (client, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    for frame in &server[..3] {
        host(&mut app, frame);
    }
    assert_eq!(app.session().last_sequence(), 4);
    assert_eq!(app.session().resume_token(), Some("r4"));

    assert_eq!(key(&mut app, Key::BackTab), None);
    assert_eq!(app.keys().prompt.focus, Focus::FormField(0));
    assert_eq!(key(&mut app, Key::BackTab), None);
    assert_eq!(app.keys().prompt.focus, Focus::Document);
    assert_eq!(
        key(&mut app, Key::Char('l')),
        Some(Step::Send(client[2].clone()))
    );
    host(&mut app, &server[3]);

    assert_eq!(key(&mut app, Key::Tab), None);
    assert_eq!(app.keys().prompt.focus, Focus::FormField(0));
    assert_eq!(key(&mut app, Key::Tab), None);
    assert_eq!(app.keys().prompt.focus, Focus::Chat);
    for c in "hello".chars() {
        assert_eq!(key(&mut app, Key::Char(c)), None);
    }
    assert_eq!(
        key(&mut app, Key::Enter),
        Some(Step::Send(client[3].clone()))
    );
    host(&mut app, &server[4]);
    assert_eq!(app.session().last_sequence(), 6);

    let answer = r#"{"action":"submit","values":{"when":"now"}}"#;
    assert_eq!(key(&mut app, Key::Paste(answer.to_owned())), None);
    assert_eq!(
        key(&mut app, Key::Enter),
        Some(Step::Send(client[4].clone()))
    );
    assert!(app.keys().prompt.text.is_empty());
    host(&mut app, &server[5]);
    assert!(
        id_tui_shell::form::active(app.session()).is_none(),
        "an accepted form is no longer in force"
    );

    let chat = app.panels().chat.join("\n");
    assert!(chat.contains("ann: hello"), "{chat}");
}

#[test]
fn a_closed_stream_reconnects_with_the_recorded_resume() {
    let (_, server) = recorded("tui.jsonl");
    let (client, replay) = recorded("tui-reconnect.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    for frame in &server {
        host(&mut app, frame);
    }

    assert_eq!(app.handle(Input::HostClosed), Some(Step::Reconnect));
    assert_eq!(app.keys().prompt.status.as_deref(), Some(RECONNECTING));
    assert_eq!(app.join_frame().unwrap(), client[0]);
    assert_eq!(app.opening_frames(80, 24).unwrap()[0], client[0]);

    host(&mut app, &replay[0]);
    assert_eq!(
        app.keys().prompt.status,
        None,
        "the next host frame clears it"
    );
    host(&mut app, &replay[1]);
    assert_eq!(app.session().resume_token(), Some("r7"));
    assert!(!app.session().diverged());

    for c in "back".chars() {
        key(&mut app, Key::Char(c));
    }
    assert_eq!(
        key(&mut app, Key::Enter),
        Some(Step::Send(client[1].clone()))
    );
}

#[test]
fn a_refusal_ends_the_session() {
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    let step = app.handle(Input::Host(
        json!({"type": "error", "message": "admin denied"}),
    ));
    assert_eq!(step, Some(Step::End("admin denied".to_owned())));
}

#[test]
fn a_frame_the_contract_rejects_shows_as_status_and_keeps_going() {
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    assert_eq!(app.handle(Input::Host(json!({"type": "nonsense"}))), None);
    assert!(app.keys().prompt.status.is_some());
}

#[test]
fn ctrl_c_quits() {
    let mut app = App::new(CAPABILITY);
    assert_eq!(key(&mut app, Key::CtrlC), Some(Step::Quit));
}

#[test]
fn a_module_bound_app_presents_its_identity_on_every_join() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::with_module_identity(CAPABILITY, ModuleIdentity::module("m1"));
    let fresh = app.opening_frames(80, 24).unwrap();
    assert_eq!(fresh[0]["expected_module_hash"], json!("m1"));
    assert!(fresh[0]["after"].is_null());
    for frame in &server {
        host(&mut app, frame);
    }

    assert_eq!(app.handle(Input::HostClosed), Some(Step::Reconnect));
    let resume = app.join_frame().unwrap();
    assert_eq!(resume["expected_module_hash"], json!("m1"));
    assert!(resume["after"].is_u64(), "a reconnect resumes: {resume}");
}

#[test]
fn replacing_or_clearing_the_identity_changes_the_next_join() {
    let (_, server) = recorded("tui.jsonl");
    let first = ModuleIdentity::module("m1");
    let second = ModuleIdentity {
        module_hash: "m2".to_owned(),
        release_identity: Some("r2".to_owned()),
    };
    let mut app = App::with_module_identity(CAPABILITY, first);
    let fresh = app.opening_frames(80, 24).unwrap();
    assert_eq!(fresh[0]["expected_module_hash"], json!("m1"));
    assert!(fresh[0]["expected_release_identity"].is_null());
    for frame in &server {
        host(&mut app, frame);
    }

    app.set_module_identity(Some(second.clone()));
    assert_eq!(app.module_identity(), Some(&second));
    assert_eq!(app.handle(Input::HostClosed), Some(Step::Reconnect));
    let replaced = app.join_frame().unwrap();
    assert_eq!(replaced["expected_module_hash"], json!("m2"));
    assert_eq!(replaced["expected_release_identity"], json!("r2"));
    assert!(
        replaced["after"].is_u64(),
        "a reconnect resumes: {replaced}"
    );

    app.set_module_identity(None);
    assert_eq!(app.module_identity(), None);
    let cleared = app.join_frame().unwrap();
    assert!(cleared["expected_module_hash"].is_null(), "{cleared}");
    assert!(cleared["expected_release_identity"].is_null(), "{cleared}");
    assert!(cleared["after"].is_u64(), "a reconnect resumes: {cleared}");
}

/// Oracle: only the host cursor changes between page requests and a
/// refresh always asks for the original first page.
#[test]
fn rooms_follow_the_host_cursor_without_touching_the_draft() {
    let mut app = App::new(CAPABILITY);
    let first = app.opening_frames(40, 12).unwrap()[2].clone();
    key(&mut app, Key::Char('x'));
    key(&mut app, Key::Tab);
    let mut page = json!({
        "type": "records", "sequence": 4, "records": {"room/a": "A"}, "next_after": "room/a"
    });
    host(&mut app, &page);
    let mut second = first.clone();
    second["after"] = json!("room/a");
    assert_eq!(key(&mut app, Key::Enter), Some(Step::Send(second)));
    page["records"] = json!({"room/b": "B"});
    page["next_after"] = Value::Null;
    host(&mut app, &page);
    assert_eq!(app.panels().selector, ["room/b  B"]);
    assert_eq!(key(&mut app, Key::Right), None);
    assert_eq!(key(&mut app, Key::CtrlR), Some(Step::Send(first)));
    assert_eq!(app.keys().prompt.text, "x");
}

/// Oracle: divergence is resolved only by an unresumed join and a
/// fresh snapshot. Even an old form with a matching ID is invalid.
#[test]
fn a_gap_forces_a_fresh_join_and_discards_stale_presentation_state() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    let original = app.opening_frames(80, 24).unwrap()[0].clone();
    for frame in &server {
        host(&mut app, frame);
    }
    key(&mut app, Key::Char('d'));
    assert_eq!(app.handle(Input::HostClosed), Some(Step::Reconnect));
    let mut gap = server[4].clone();
    gap["event"]["sequence"] = json!(9);
    assert_eq!(app.handle(Input::Host(gap)), Some(Step::Reconnect));
    assert_eq!(app.opening_frames(80, 24).unwrap()[0], original);
    assert!(app.session().diverged());
    assert!(app.session().view().is_none());
    assert!(app.session().resume_token().is_none());
    assert!(app.session().records().is_none());
    assert!(app.session().last_form_status().is_none());
    assert!(app.session().participants().is_empty());
    host(&mut app, &server[0]);
    host(&mut app, &server[1]);
    assert!(!app.session().diverged());
    assert!(id_tui_shell::form::active(app.session()).is_some());
    assert_eq!(app.keys().prompt.text, "d");
}

/// Oracle: a long stream preserves exactly the ordered suffix and
/// resumes from its high-water mark regardless of display eviction.
#[test]
fn live_history_stays_bounded_across_thousands_of_events() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    for frame in &server[..2] {
        host(&mut app, frame);
    }
    let mut event = server[4].clone();
    for seq in 5..=4096 {
        event["event"]["sequence"] = json!(seq);
        host(&mut app, &event);
        assert!(app.session().events().len() <= 512);
    }
    let events = app.session().events();
    assert!(events.len() >= 385);
    for (offset, event) in events.iter().rev().enumerate() {
        assert_eq!(event["sequence"], json!(4096 - offset));
    }
    assert_eq!(app.handle(Input::HostClosed), Some(Step::Reconnect));
    assert_eq!(app.join_frame().unwrap()["after"], json!(4096));
}

/// Oracle: the first visible record follows the selector, and the
/// next host reply always resets it to the top of the new page.
#[test]
fn room_scrolling_reaches_records_below_the_fold_and_resets_on_reply() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new(CAPABILITY);
    let page = json!({
        "type": "records", "sequence": 4, "records": {
            "room/a": "A", "room/b": "B", "room/c": "C"
        }, "next_after": null
    });
    host(&mut app, &page);
    key(&mut app, Key::Tab);
    let mut terminal = Terminal::new(TestBackend::new(36, 6)).unwrap();
    let mut top = |app: &App| {
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (1..=6)
            .map(|x| buffer.cell((x, 1)).unwrap().symbol())
            .collect::<String>()
    };
    assert_eq!(top(&app), "room/a");
    for _ in 0..5 {
        key(&mut app, Key::Down);
    }
    assert_eq!(top(&app), "room/c");
    key(&mut app, Key::Up);
    assert_eq!(top(&app), "room/b");
    host(&mut app, &page);
    assert_eq!(top(&app), "room/a");
}

#[test]
fn chat_scroll_survives_resize_and_clamps_at_oldest_history() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    for frame in &server[..3] {
        host(&mut app, frame);
    }
    let chat_event = |n: u64| {
        json!({
            "type": "event",
            "event": {
                "sequence": 4 + n,
                "participant_id": 1,
                "kind": { "kind": "chat", "data": format!("message {n:02}") }
            }
        })
    };
    for n in 1..=30 {
        host(&mut app, &chat_event(n));
    }

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let screen = |terminal: &mut Terminal<TestBackend>, app: &App| {
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer.cell((x, y)).unwrap().symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(screen(&mut terminal, &app).contains("message 30"));
    assert_eq!(key(&mut app, Key::Paste("still typing".to_owned())), None);
    for _ in 0..5 {
        assert_eq!(key(&mut app, Key::Up), None);
    }
    let wide = screen(&mut terminal, &app);
    assert!(wide.contains("message 25"));
    assert!(!wide.contains("message 26"));
    assert!(wide.contains("still typing"));

    terminal.backend_mut().resize(36, 9);
    assert_eq!(
        key(&mut app, Key::Resize(36, 9)),
        Some(Step::Send(frames::resize(36, 9).unwrap()))
    );
    let compact = screen(&mut terminal, &app);
    assert!(compact.contains("message 25"));
    assert!(!compact.contains("message 26"));
    assert!(!compact.contains("message 21"));
    assert!(compact.contains("still typing"));
    host(&mut app, &chat_event(31));
    assert!(screen(&mut terminal, &app).contains("message 25"));
    assert!(!screen(&mut terminal, &app).contains("message 26"));

    for _ in 0..40 {
        assert_eq!(key(&mut app, Key::Up), None);
    }
    assert!(screen(&mut terminal, &app).contains("message 01"));
    terminal.backend_mut().resize(80, 24);
    assert_eq!(
        key(&mut app, Key::Resize(80, 24)),
        Some(Step::Send(frames::resize(80, 24).unwrap()))
    );
    assert!(screen(&mut terminal, &app).contains("message 01"));
    assert_eq!(key(&mut app, Key::Down), None);
    assert!(!screen(&mut terminal, &app).contains("message 01"));
    assert_eq!(
        key(&mut app, Key::Enter),
        Some(Step::Send(frames::chat("still typing", None).unwrap()))
    );
}

#[test]
fn wrapped_chat_can_scroll_to_its_start_and_hold_position_during_arrival() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(24, 7).unwrap();
    for frame in &server[..3] {
        host(&mut app, frame);
    }
    let event = |sequence: u64, data: String| {
        json!({
            "type": "event",
            "event": {
                "sequence": sequence,
                "participant_id": 1,
                "kind": {"kind": "chat", "data": data},
            }
        })
    };
    host(
        &mut app,
        &event(5, format!("START {} END", "界".repeat(28))),
    );
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(24, 7)).unwrap();
    let mut chat = |app: &App| {
        terminal.draw(|frame| app.draw(frame)).unwrap();
        (1..=2)
            .flat_map(|y| (1..23).map(move |x| (x, y)))
            .map(|point| terminal.backend().buffer().cell(point).unwrap().symbol())
            .collect::<String>()
    };

    let tail = chat(&app);
    assert!(tail.contains("END"));
    assert!(!tail.contains("START"));
    for _ in 0..6 {
        key(&mut app, Key::Up);
    }
    let before = chat(&app);
    assert!(before.contains("START"));
    assert!(!before.contains("END"));

    host(
        &mut app,
        &event(6, format!("NEW {} NEWEND", "a".repeat(64))),
    );
    assert_eq!(chat(&app), before);
    for _ in 0..12 {
        key(&mut app, Key::Down);
    }
    assert!(chat(&app).contains("NEWEND"));
}

#[test]
fn narrowing_a_scrolled_chat_keeps_the_same_bottom_message() {
    let (_, server) = recorded("tui.jsonl");
    let mut app = App::new(CAPABILITY);
    app.opening_frames(80, 24).unwrap();
    for frame in &server[..3] {
        host(&mut app, frame);
    }
    let send = |app: &mut App, sequence: u64, data: String| {
        host(
            app,
            &json!({
                "type": "event",
                "event": {
                    "sequence": sequence,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": data},
                }
            }),
        );
    };
    for seq in 5..17 {
        send(&mut app, seq, format!("previous {seq}"));
    }
    send(&mut app, 17, "KEEP THIS".to_owned());
    send(&mut app, 18, "LATER ".repeat(14));
    for _ in 0..2 {
        key(&mut app, Key::Up);
    }

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    let screen = |terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>, app: &App| {
        terminal.draw(|frame| app.draw(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .map(|point| buffer.cell(point).unwrap().symbol())
            .collect::<String>()
    };
    let wide = screen(&mut terminal, &app);
    assert!(wide.contains("KEEP THIS"));
    assert!(!wide.contains("LATER"));
    terminal.backend_mut().resize(24, 8);
    assert_eq!(
        key(&mut app, Key::Resize(24, 8)),
        Some(Step::Send(frames::resize(24, 8).unwrap()))
    );
    let narrow = screen(&mut terminal, &app);
    assert!(narrow.contains("KEEP THIS"));
    assert!(!narrow.contains("LATER"));
    key(&mut app, Key::Down);
    assert!(screen(&mut terminal, &app).contains("LATER"));
}

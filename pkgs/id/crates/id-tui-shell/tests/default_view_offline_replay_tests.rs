//! Offline-replay verification tests for [`id_tui_shell::default_view`]
//! (Refs #12818).
//!
//! These tests exercise deterministic key/line command replay, `restarts=0`
//! session preservation, strict `ID_DISPLAY` fail-closed parsing, ANSI/ESC
//! stripping in text and semantic projections, `apply_surface` empty-input
//! retention, `sync_live_sessions` ID collision behavior, and zero-area
//! responsive layout solving without spawning a terminal or host.

use std::collections::BTreeMap;

use id::world_presentation::{SemanticElement, SemanticNode, SemanticSurface, WorldSurface};
use id_tui_shell::default_view::{
    DefaultLiveSession, DefaultStreamEntry, DefaultViewAction, DefaultViewPage, DefaultViewState,
    TuiBreakpoint, TuiDisplayMode, UNKNOWN_DISPLAY_MODE_MSG, compute_areas,
};
use id_tui_shell::keys::Key;
use ratatui::layout::Rect;

fn replay_script(state: &mut DefaultViewState) {
    assert_eq!(state.handle_key(&Key::Char('2')), DefaultViewAction::Redraw);
    assert_eq!(state.handle_key(&Key::Tab), DefaultViewAction::Redraw);
    assert_eq!(state.handle_key(&Key::BackTab), DefaultViewAction::Redraw);
    assert_eq!(state.handle_key(&Key::Resize(96, 30)), DefaultViewAction::Redraw);
    assert_eq!(state.handle_key(&Key::Char('d')), DefaultViewAction::Redraw);
    assert_eq!(state.handle_key(&Key::Char('l')), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("page 4"), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("launch notes"), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("tick"), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("resize 72 24"), DefaultViewAction::Redraw);
}

#[test]
fn key_and_line_replay_determinism_preserves_zero_restarts() {
    let mut state_a = DefaultViewState::new();
    let mut state_b = DefaultViewState::new();

    replay_script(&mut state_a);
    replay_script(&mut state_b);

    assert_eq!(state_a, state_b);
    assert_eq!(state_a.restarts, 0);
    assert_eq!(state_a.active_page, DefaultViewPage::Apps);
    assert_eq!(state_a.cols, 72);
    assert_eq!(state_a.rows, 24);
    assert_eq!(state_a.sessions.len(), 3);
    assert!(state_a.sessions.iter().all(|s| s.restart_count == 0));
    assert!(state_a.sessions.iter().all(|s| s.counter == 2));
}

#[test]
fn display_mode_parse_and_render_fail_closed_without_echoing_untrusted_input() {
    assert_eq!(TuiDisplayMode::parse("auto"), Ok(TuiDisplayMode::Auto));
    assert_eq!(
        TuiDisplayMode::parse("alternate"),
        Ok(TuiDisplayMode::Alternate)
    );
    assert_eq!(TuiDisplayMode::parse("primary"), Ok(TuiDisplayMode::Primary));
    assert_eq!(TuiDisplayMode::parse("text"), Ok(TuiDisplayMode::Text));
    assert!(TuiDisplayMode::Text.is_escape_free());
    assert!(!TuiDisplayMode::Auto.is_escape_free());

    let state = DefaultViewState::new();
    for bad in ["TEXT", " text ", "auto\n", "\x1b[31mattack\x1b[0m", ""] {
        let parsed = TuiDisplayMode::parse(bad);
        assert!(parsed.is_err());
        if let Err(err) = parsed {
            assert_eq!(err.message, UNKNOWN_DISPLAY_MODE_MSG);
            assert!(!err.message.contains('\x1b'));
        }
        let rendered = state.render_display_mode(bad, 120);
        assert!(rendered.is_err());
    }
}

#[test]
fn text_mode_and_semantic_surface_strip_ansi_escape_sequences() {
    let mut state = DefaultViewState::new();
    state.qotd = "\x1b[31mRed Quote\x1b[0m".to_owned();
    state.explorer_lines = vec!["\x1b]0;spoof-title\x07Explorer Line".to_owned()];
    state.discover_lines = vec!["\x1b[2JDiscover Item".to_owned()];
    state.stream_entries.push(DefaultStreamEntry {
        id: "st-esc".to_owned(),
        kind: "chat".to_owned(),
        author: "mallory".to_owned(),
        body: "\x1b[1;31mInjected\x1b[0m".to_owned(),
    });
    let launched = state.launch_app("\x1b[32mapp-x\x1b[0m");
    assert!(!launched.app_id.contains('\x1b'));

    let text = state.render_text_mode(120);
    assert!(!text.as_bytes().contains(&0x1B));

    let semantic = state.to_semantic_surface();
    let projected = semantic.text_projection();
    assert!(!projected.as_bytes().contains(&0x1B));
}

#[test]
fn apply_surface_retains_prior_explorer_lines_when_new_surface_sanitizes_empty() {
    let mut state = DefaultViewState::new();
    let initial = state.explorer_lines.clone();

    let empty_surface = WorldSurface::Semantic(SemanticSurface {
        version: 1,
        title: String::new(),
        root: SemanticNode::Element(SemanticElement {
            kind: "page".to_owned(),
            attrs: BTreeMap::new(),
            text: Some("\x1b[31m\x1b[0m".to_owned()),
            children: Vec::new(),
        }),
        actions: Vec::new(),
    });
    state.apply_surface(&empty_surface);
    // Current behavior: empty sanitized projection preserves prior explorer_lines.
    assert_eq!(state.explorer_lines, initial);

    let populated_surface = WorldSurface::Semantic(SemanticSurface {
        version: 1,
        title: "Fresh".to_owned(),
        root: SemanticNode::Element(SemanticElement {
            kind: "page".to_owned(),
            attrs: BTreeMap::new(),
            text: Some("\x1b[32mNode A\x1b[0m".to_owned()),
            children: Vec::new(),
        }),
        actions: Vec::new(),
    });
    state.apply_surface(&populated_surface);
    assert!(!state.explorer_lines.is_empty());
    assert!(state.explorer_lines.iter().all(|l| !l.contains('\x1b')));
}

#[test]
fn sync_live_sessions_then_launch_app_locks_current_session_id_collision_behavior() {
    let mut state = DefaultViewState::new();
    state.sync_live_sessions(
        vec![DefaultLiveSession {
            session_id: "sess-live-2".to_owned(),
            slot_id: "slot-2".to_owned(),
            app_id: "imported-app".to_owned(),
            counter: 7,
            restart_count: 0,
        }],
        0,
    );

    // Current behavior: `sync_live_sessions` does not advance `next_session_num`,
    // so the next `launch_app` emits a duplicate `sess-live-2` / `slot-2`.
    let launched = state.launch_app("decks");
    assert_eq!(launched.session_id, "sess-live-2");
    assert_eq!(launched.slot_id, "slot-2");
    assert_eq!(state.sessions.len(), 2);
}

#[test]
fn breakpoint_boundaries_and_zero_area_compute_areas_never_panic() {
    assert_eq!(TuiBreakpoint::from_cols(0), TuiBreakpoint::Sm);
    assert_eq!(TuiBreakpoint::from_cols(59), TuiBreakpoint::Sm);
    assert_eq!(TuiBreakpoint::from_cols(60), TuiBreakpoint::Md);
    assert_eq!(TuiBreakpoint::from_cols(89), TuiBreakpoint::Md);
    assert_eq!(TuiBreakpoint::from_cols(90), TuiBreakpoint::Lg);
    assert_eq!(TuiBreakpoint::from_cols(119), TuiBreakpoint::Lg);
    assert_eq!(TuiBreakpoint::from_cols(120), TuiBreakpoint::Xl);
    assert_eq!(TuiBreakpoint::from_cols(u16::MAX), TuiBreakpoint::Xl);

    assert!(TuiBreakpoint::Xl.shows_all_regions());
    assert!(!TuiBreakpoint::Lg.shows_all_regions());
    assert!(TuiBreakpoint::Sm.is_single_page());
    assert!(!TuiBreakpoint::Md.is_single_page());

    let state = DefaultViewState::new();
    let zero_areas = compute_areas(Rect::new(0, 0, 0, 0), &state);
    assert_eq!(zero_areas.breakpoint, Some(TuiBreakpoint::Sm));

    let xl_areas = compute_areas(Rect::new(0, 0, 120, 36), &state);
    assert_eq!(xl_areas.breakpoint, Some(TuiBreakpoint::Xl));
    assert!(xl_areas.explore_graph.width > xl_areas.stream.width);

    let lg_closed = compute_areas(Rect::new(0, 0, 100, 30), &state);
    assert_eq!(lg_closed.breakpoint, Some(TuiBreakpoint::Lg));
    assert_eq!(lg_closed.discover.width, 0);
}

#[test]
fn page_navigation_tokens_and_cyclic_wraps_are_exact() {
    for (idx, page) in DefaultViewPage::ALL.iter().copied().enumerate() {
        assert_eq!(page.index(), idx);
        assert_eq!(DefaultViewPage::from_key_char(page.shortcut()), Some(page));
        assert_eq!(DefaultViewPage::from_token(page.id()), Some(page));
    }
    assert_eq!(
        DefaultViewPage::from_token("  EXPLORE "),
        Some(DefaultViewPage::ExploreGraph)
    );
    assert_eq!(DefaultViewPage::from_token("BG"), Some(DefaultViewPage::Apps));
    assert_eq!(DefaultViewPage::from_token("unknown"), None);
    assert_eq!(DefaultViewPage::Qotd.next(), DefaultViewPage::ExploreGraph);
    assert_eq!(DefaultViewPage::ExploreGraph.prev(), DefaultViewPage::Qotd);
}

#[test]
fn handle_line_quit_and_edge_commands_are_fail_safe() {
    let mut state = DefaultViewState::new();
    assert_eq!(state.handle_line("   "), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("unknown_cmd 123"), DefaultViewAction::Redraw);
    assert_eq!(state.handle_line("resize bad vals"), DefaultViewAction::Redraw);
    assert_eq!(state.cols, 120);
    assert_eq!(state.rows, 36);

    // Partial resize updates cols while preserving rows.
    assert_eq!(state.handle_line("resize 70"), DefaultViewAction::Redraw);
    assert_eq!(state.cols, 70);
    assert_eq!(state.rows, 36);

    // Zero-dimension resize is accepted cleanly.
    assert_eq!(state.handle_line("resize 0 0"), DefaultViewAction::Redraw);
    assert_eq!(state.cols, 0);
    assert_eq!(state.rows, 0);

    assert_eq!(state.handle_line("quit"), DefaultViewAction::Quit);
    assert_eq!(state.handle_line("EXIT"), DefaultViewAction::Quit);
    assert_eq!(state.handle_key(&Key::CtrlC), DefaultViewAction::Quit);
}

#[test]
fn semantic_surface_round_trip_and_render_text_mode_consistency() {
    let mut state = DefaultViewState::new();
    let surface = state.to_semantic_surface();
    match &surface {
        WorldSurface::Semantic(sem) => {
            assert_eq!(sem.version, 1);
            assert_eq!(sem.actions.len(), DefaultViewPage::ALL.len());
        }
        other => assert!(
            matches!(other, WorldSurface::Semantic(_)),
            "expected semantic surface"
        ),
    }

    state.apply_surface(&surface);
    let rendered_1 = state.render_text_mode(120);
    let rendered_2 = state.render_text_mode(120);
    assert_eq!(rendered_1, rendered_2);
    assert!(!rendered_1.as_bytes().contains(&0x1B));
    assert!(rendered_1.contains("restarts=0"));
}

//! Real-WASM integration tests for live concurrent `WorldHub` child pane
//! multiplexing in `id-tui-shell`.

#![cfg(feature = "world-mux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_caps::composition_purity::{CapabilityProfile, ISOLATION_BOUNDARY_VIOLATION};
use id_caps::world_limits::MAX_WORLD_MODULE_BYTES;
use id_core::layout::{
    EmbedMode, IntrospectionTier, LayoutError, SessionStatus, SplitDir, collect_slots,
};
use id_core::world_presentation::{ScreenCell, ScreenSurface, StyleToken, WorldSurface};
use id_tui_shell::default_view::{
    DefaultViewAction, DefaultViewPage, DefaultViewState, REGION_APPS, REGION_DISCOVER,
    REGION_EXPLORE_GRAPH, REGION_QOTD, REGION_STREAM,
};
use id_tui_shell::keys::Key;
use id_tui_shell::world_mux::{
    AppCatalog, AppCatalogEntry, DefaultViewMuxSession, InputTarget, WorldPaneMux,
    draw_default_view_with_mux, render_screen_surface, sanitize_world_slug,
};
use id_worlds::world_hub::{MAX_WORLD_NAME_BYTES, validate_world_name};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

const TIC_TAC_TOE_WASM: &[u8] =
    include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm");
const ROC_SCREEN_WASM: &[u8] = include_bytes!("../../../examples/roc-screen/roc-screen.wasm");
const TEXT_COUNTER_WASM: &[u8] =
    include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn assert_ttt_view(lines: &[String], header: &str, grid: &str) {
    let rendered = lines.join("\n");
    assert_eq!(
        rendered.lines().next(),
        Some(header),
        "unexpected tic-tac-toe header line: {rendered:?}"
    );
    assert!(
        rendered.contains(grid),
        "tic-tac-toe view missing rendered grid {grid:?}: {rendered:?}"
    );
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "id-tui-shell-world-mux-{prefix}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn assert_escape_and_control_free(label: &str, text: &str) {
    assert!(
        !text.as_bytes().contains(&0x1b),
        "{label}: output must not contain ESC (0x1B)"
    );
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{label}: output must not contain C0/DEL/C1 control characters other than '\\n'"
    );
}

fn built_in_catalog() -> AppCatalog {
    let mut catalog = AppCatalog::empty();
    catalog.register_bytes("tic-tac-toe", "Tic-Tac-Toe", TIC_TAC_TOE_WASM, true);
    catalog.register_bytes("roc-screen", "Roc Screen", ROC_SCREEN_WASM, true);
    catalog.register_bytes("text-counter", "Text Counter", TEXT_COUNTER_WASM, true);
    catalog
}

fn repo_apps_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps")
}

fn load_optional_app_wasm(app_id: &str) -> Option<Vec<u8>> {
    let path = repo_apps_root()
        .join(app_id)
        .join("program")
        .join(format!("{app_id}.wasm"));
    if path.is_file() {
        return Some(fs::read(&path).unwrap());
    }
    assert!(
        std::env::var("ID_REQUIRE_ALL_APP_WASMS").as_deref() != Ok("1"),
        "ID_REQUIRE_ALL_APP_WASMS=1 set, but required WASM binary is missing at {}",
        path.display()
    );
    None
}

fn draw_to_string(session: &DefaultViewMuxSession, width: u16, height: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| draw_default_view_with_mux(frame, &session.state, &session.mux))
        .unwrap();
    let rendered = buffer_text(&term);
    assert_escape_and_control_free("TestBackend frame", &rendered);
    rendered
}

#[tokio::test]
async fn concurrent_live_multi_pane_wasm_renders_screen_text_and_plain_simultaneously() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    session.mux.set_explorer_open(false);
    let vp = (100, 34);
    session.mux.switch_preset("quarters", vp).await.unwrap();

    let s_ttt = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    let s_scr = session
        .mux
        .launch_app("roc-screen", None, vp)
        .await
        .unwrap();
    let s_cnt = session
        .mux
        .launch_app("text-counter", None, vp)
        .await
        .unwrap();
    session.sync_state();

    assert_eq!(session.mux.open_world_count(), 3);
    assert_eq!(session.mux.session_count(), 3);
    assert!(matches!(
        session.mux.session(&s_scr).unwrap().last_surface,
        Some(WorldSurface::Screen(_))
    ));
    assert_eq!(
        session.mux.session(&s_cnt).unwrap().last_lines.join("\n"),
        "count=0"
    );

    let mut term = Terminal::new(TestBackend::new(140, 40)).unwrap();
    term.draw(|frame| draw_default_view_with_mux(frame, &session.state, &session.mux))
        .unwrap();
    let frame_str = buffer_text(&term);
    assert_escape_and_control_free("concurrent multi-pane frame", &frame_str);

    for needle in [
        REGION_EXPLORE_GRAPH,
        REGION_STREAM,
        REGION_DISCOVER,
        REGION_APPS,
        REGION_QOTD,
        "tic-tac-toe",
        "roc-screen",
        "text-counter",
        "---------  plays=0 next=X",
        "count=0",
        "restarts=0",
    ] {
        assert!(frame_str.contains(needle), "missing `{needle}` in frame");
    }

    // Verify real non-default styling from `roc-screen` cells or bold borders rendered.
    let buf = term.backend().buffer();
    let has_styled_cell = (0..buf.area.height).any(|y| {
        (0..buf.area.width).any(|x| {
            let cell = &buf[(x, y)];
            cell.fg != Color::Reset
                || cell.bg != Color::Reset
                || cell.modifier.contains(Modifier::BOLD)
        })
    });
    assert!(has_styled_cell, "expected styled cells in concurrent frame");

    assert_eq!(session.mux.session(&s_ttt).unwrap().restart_count, 0);
    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

#[tokio::test]
async fn isolated_focused_input_mutates_each_live_wasm_pane_independently() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    let vp = (100, 34);
    session.mux.switch_preset("quarters", vp).await.unwrap();
    let s_ttt = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    let s_scr = session
        .mux
        .launch_app("roc-screen", None, vp)
        .await
        .unwrap();
    let s_cnt = session
        .mux
        .launch_app("text-counter", None, vp)
        .await
        .unwrap();
    session.sync_state();

    let scr_before = session.mux.session(&s_scr).unwrap().last_raw_view.clone();
    let cnt_before = session.mux.session(&s_cnt).unwrap().last_raw_view.clone();

    // Focus tic-tac-toe, enter ChildPane mode via 'i', send '0' and '4', escape with Ctrl-G.
    session.mux.focus_slot(&s_ttt).unwrap();
    assert_eq!(
        session.handle_key_async(&Key::Char('i')).await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert_eq!(
        session.mux.input_target(),
        &InputTarget::ChildPane(s_ttt.clone())
    );
    // Pressing 'q' while inside ChildPane must forward to the child app, NOT quit the shell!
    assert_eq!(
        session.handle_key_async(&Key::Char('q')).await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert_eq!(
        session.handle_key_async(&Key::Char('0')).await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert_eq!(
        session.handle_key_async(&Key::Char('4')).await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert_eq!(
        session.handle_key_async(&Key::CtrlG).await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert_eq!(session.mux.input_target(), &InputTarget::Shell);

    assert_ttt_view(
        &session.mux.session(&s_ttt).unwrap().last_lines,
        "X---O----  plays=2 next=X",
        "X | - | -\n- | O | -\n- | - | -",
    );
    assert_eq!(
        session.mux.session(&s_scr).unwrap().last_raw_view,
        scr_before
    );
    assert_eq!(
        session.mux.session(&s_cnt).unwrap().last_raw_view,
        cnt_before
    );

    // Mutate roc-screen ("+") and text-counter ("inc") independently.
    session.mux.send_input_str(&s_scr, "+", vp).await.unwrap();
    session.mux.send_input_str(&s_cnt, "inc", vp).await.unwrap();

    assert_ne!(
        session.mux.session(&s_scr).unwrap().last_raw_view,
        scr_before
    );
    assert_ne!(
        session.mux.session(&s_cnt).unwrap().last_raw_view,
        cnt_before
    );
    assert_ttt_view(
        &session.mux.session(&s_ttt).unwrap().last_lines,
        "X---O----  plays=2 next=X",
        "X | - | -\n- | O | -\n- | - | -",
    );

    session.mux.shutdown_all().await;
}

#[tokio::test]
async fn zero_restart_state_preservation_across_presets_pages_and_breakpoints() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    session.mux.set_explorer_open(false);
    let vp = (100, 34);
    session.mux.switch_preset("split_h", vp).await.unwrap();
    let s_ttt = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    let s_scr = session
        .mux
        .launch_app("roc-screen", None, vp)
        .await
        .unwrap();

    session.mux.send_input_str(&s_ttt, "0", vp).await.unwrap();
    session.mux.send_input_str(&s_ttt, "4", vp).await.unwrap();
    session.mux.send_input_str(&s_scr, "+", vp).await.unwrap();
    let scr_mutated = session.mux.session(&s_scr).unwrap().last_raw_view.clone();

    // Sweep presets including single (overflows s_scr to Background with live WorldLease).
    session.mux.switch_preset("single", vp).await.unwrap();
    session.sync_state();
    assert_eq!(
        session.mux.session(&s_scr).unwrap().status,
        SessionStatus::Background
    );
    assert!(session.mux.session(&s_scr).unwrap().slot_id.is_none());
    let single_frame = draw_to_string(&session, 140, 40);
    assert!(single_frame.contains("[BG] roc-screen"));

    for preset_name in ["split_h", "split_v", "quarters", "1m3", "2m3", "split_h"] {
        session.mux.switch_preset(preset_name, vp).await.unwrap();
    }

    // Sweep breakpoints XL -> LG -> MD -> SM -> XL and pages 1..5 -> 1.
    for (cols, rows) in [(140, 40), (100, 30), (72, 24), (48, 20), (140, 40)] {
        session
            .handle_key_async(&Key::Resize(cols, rows))
            .await
            .unwrap();
        for ch in ['1', '2', '3', '4', '5', '1'] {
            session.handle_key_async(&Key::Char(ch)).await.unwrap();
        }
    }

    assert_eq!(session.mux.restarts(), 0);
    assert_eq!(session.state.restarts, 0);
    assert_eq!(session.mux.open_world_count(), 2);
    assert_eq!(session.mux.session(&s_ttt).unwrap().restart_count, 0);
    assert_eq!(session.mux.session(&s_scr).unwrap().restart_count, 0);
    assert_ttt_view(
        &session.mux.session(&s_ttt).unwrap().last_lines,
        "X---O----  plays=2 next=X",
        "X | - | -\n- | O | -\n- | - | -",
    );
    assert_eq!(
        session.mux.session(&s_scr).unwrap().last_raw_view,
        scr_mutated
    );

    let restored = draw_to_string(&session, 140, 40);
    assert!(restored.contains("X---O----  plays=2 next=X"));
    session.mux.shutdown_all().await;
}

#[tokio::test]
async fn real_repo_multi_app_suite_chess_qotd_default_view_and_tic_tac_toe() {
    let (Some(chess_wasm), Some(qotd_wasm), Some(dv_wasm)) = (
        load_optional_app_wasm("chess"),
        load_optional_app_wasm("qotd"),
        load_optional_app_wasm("default-view"),
    ) else {
        return;
    };

    let mut catalog = AppCatalog::empty();
    catalog.register_bytes("chess", "Chess", chess_wasm, false);
    catalog.register_bytes("qotd", "Quote of the Day", qotd_wasm, true);
    catalog.register_bytes("default-view", "Default View", dv_wasm, true);
    catalog.register_bytes("tic-tac-toe", "Tic-Tac-Toe", TIC_TAC_TOE_WASM, true);

    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(catalog).with_seed(7),
    );
    session.mux.set_explorer_open(false);
    let vp = (120, 40);
    session.mux.switch_preset("quarters", vp).await.unwrap();

    let s_chess = session.mux.launch_app("chess", None, vp).await.unwrap();
    let s_qotd = session.mux.launch_app("qotd", None, vp).await.unwrap();
    let s_dv = session
        .mux
        .launch_app("default-view", None, vp)
        .await
        .unwrap();
    let s_ttt = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    session.sync_state();
    assert_eq!(session.mux.open_world_count(), 4);

    assert_chess_and_qotd_live(&mut session, &s_chess, &s_qotd, vp).await;
    assert_default_view_and_ttt_live(&mut session, &s_dv, &s_ttt, vp).await;

    let rendered = draw_to_string(&session, 160, 48);
    for needle in [
        "CHESS  WHITE 16  BLACK 16",
        "Quote of the Day",
        "id Default View",
        "X---O----  plays=2 next=X",
        "restarts=0",
    ] {
        assert!(
            rendered.contains(needle),
            "missing `{needle}` in 4-pane frame"
        );
    }

    let text_mode = session.render_text_mode_with_mux(140);
    assert_escape_and_control_free("4-app text mode", &text_mode);
    assert!(text_mode.contains("Alan Perlis"));

    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

async fn assert_chess_and_qotd_live(
    session: &mut DefaultViewMuxSession,
    s_chess: &str,
    s_qotd: &str,
    vp: (u16, u16),
) {
    assert!(matches!(
        session.mux.session(s_chess).unwrap().last_surface,
        Some(WorldSurface::Screen(_))
    ));
    assert!(matches!(
        session.mux.session(s_qotd).unwrap().last_surface,
        Some(WorldSurface::Semantic(_))
    ));

    // Drive chess e2 -> e4 via cursor keys & Enter so black AI immediately replies.
    session.mux.focus_slot(s_chess).unwrap();
    session.handle_key_async(&Key::Char('i')).await.unwrap();
    for key in [Key::Enter, Key::Up, Key::Up, Key::Enter, Key::CtrlG] {
        session.handle_key_async(&key).await.unwrap();
    }
    let chess_text = session.mux.session(s_chess).unwrap().last_lines.join("\n");
    assert!(
        chess_text.contains("your move: white to play"),
        "{chess_text}"
    );
    assert!(chess_text.contains("W:p1  B:AI"), "{chess_text}");
    assert!(
        chess_text.contains("4     .     . [P] .     ."),
        "{chess_text}"
    );

    // Drive qotd SemanticSurface ("next" / "prev" + viewport status bar).
    let qotd_init = session.mux.session(s_qotd).unwrap().last_lines.join("\n");
    assert!(qotd_init.contains("Alan Perlis"), "{qotd_init}");
    assert!(qotd_init.contains("vp="), "{qotd_init}");
    session
        .mux
        .send_input_str(s_qotd, "next", vp)
        .await
        .unwrap();
    assert!(
        session
            .mux
            .session(s_qotd)
            .unwrap()
            .last_lines
            .join("\n")
            .contains("Rob Pike")
    );
    session
        .mux
        .send_input_str(s_qotd, "prev", vp)
        .await
        .unwrap();
    assert!(
        session
            .mux
            .session(s_qotd)
            .unwrap()
            .last_lines
            .join("\n")
            .contains("Alan Perlis")
    );
}

async fn assert_default_view_and_ttt_live(
    session: &mut DefaultViewMuxSession,
    s_dv: &str,
    s_ttt: &str,
    vp: (u16, u16),
) {
    assert!(matches!(
        session.mux.session(s_dv).unwrap().last_surface,
        Some(WorldSurface::Semantic(_))
    ));
    session.mux.send_input_str(s_dv, "2", vp).await.unwrap();
    assert!(
        session
            .mux
            .session(s_dv)
            .unwrap()
            .last_lines
            .join("\n")
            .contains("PAGE: stream")
    );
    session
        .mux
        .send_input_str(s_dv, "launch chess", vp)
        .await
        .unwrap();
    assert!(
        session
            .mux
            .session(s_dv)
            .unwrap()
            .last_lines
            .join("\n")
            .contains("Background (2)")
    );

    // Verify responsive breakpoint adaptation on default-view layout(w, h).
    session
        .mux
        .session_mut(s_dv)
        .unwrap()
        .refresh_view((50, 20), 99)
        .await
        .unwrap();
    assert!(
        session
            .mux
            .session(s_dv)
            .unwrap()
            .last_lines
            .join("\n")
            .contains("bp=sm")
    );

    session.mux.send_input_str(s_ttt, "0", vp).await.unwrap();
    session.mux.send_input_str(s_ttt, "4", vp).await.unwrap();
    session.sync_state();
}

#[tokio::test]
async fn embed_isolation_purity_and_tier0_to_tier3_introspection_redaction() {
    let mut catalog = built_in_catalog();
    catalog.register_entry(AppCatalogEntry {
        app_id: "impure-game".to_owned(),
        name: "Impure Game".to_owned(),
        description: "Test impure game".to_owned(),
        wasm_path: None,
        app_dir: None,
        wasm_bytes: Some(TIC_TAC_TOE_WASM.into()),
        is_pure: false,
        default_mode: EmbedMode::Embed,
        requested_caps: vec!["players".to_owned()],
        supported_platforms: vec!["roc-world".to_owned()],
    });

    let mut mux = WorldPaneMux::new(catalog);
    let vp = (100, 34);
    mux.switch_preset("split_h", vp).await.unwrap();
    let s_pure = mux.launch_app("tic-tac-toe", None, vp).await.unwrap();
    let s_impure = mux.launch_app("impure-game", None, vp).await.unwrap();
    let s_bg = mux.launch_app("text-counter", None, vp).await.unwrap();
    mux.background_session(&s_bg).unwrap();
    mux.session_mut(&s_bg).unwrap().escalated = true;

    let refusal = mux
        .check_pane_ipc(&s_pure, &s_impure, "state.write")
        .unwrap_err();
    assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);

    let parent_pure = CapabilityProfile::empty_pure();
    let outcome = mux.evaluate_pane_purity(&parent_pure, &s_impure).unwrap();
    assert!(outcome.parent_effective.is_pure());
    assert!(!outcome.child_effective.is_pure());
    assert!(!outcome.allow_direct_ipc);

    let t0 = mux
        .inspect_layout(&s_pure, IntrospectionTier::SelfOnly, &["layout.self"])
        .unwrap();
    assert_eq!(t0.self_session.as_ref().unwrap().session_id, s_pure);
    assert!(t0.self_session.as_ref().unwrap().tick_count.is_none());
    assert!(t0.slots.is_none() && t0.pages.is_none() && t0.background.is_none());
    assert!(matches!(
        mux.inspect_layout(&s_pure, IntrospectionTier::Page, &["layout.self"]),
        Err(LayoutError::IntrospectionDenied { .. })
    ));

    let t1 = mux
        .inspect_layout(&s_pure, IntrospectionTier::Page, &["layout.inspect.page"])
        .unwrap();
    assert_eq!(t1.slots.as_ref().unwrap().len(), 2);
    assert!(t1.background.is_none());

    let t2 = mux
        .inspect_layout(&s_pure, IntrospectionTier::Pages, &["*"])
        .unwrap();
    assert!(t2.pages.is_some());
    assert!(t2.background.is_none());
    assert!(matches!(
        mux.inspect_layout(&s_pure, IntrospectionTier::Background, &["*"]),
        Err(LayoutError::IntrospectionDenied { .. })
    ));

    let t3 = mux
        .inspect_layout(
            &s_pure,
            IntrospectionTier::Background,
            &["layout.inspect.background"],
        )
        .unwrap();
    let bg = t3.background.as_ref().unwrap();
    assert_eq!(bg.len(), 1);
    assert_eq!(bg[0].session_id, s_bg);
    assert!(bg[0].tick_count.is_some());
    assert_eq!(t3.escalated.as_ref().unwrap().len(), 1);

    mux.shutdown_all().await;
}

#[tokio::test]
async fn text_mode_emits_zero_esc_or_c1_and_handles_all_line_commands() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );

    assert_eq!(
        session.handle_line_async("catalog").await.unwrap(),
        DefaultViewAction::Redraw
    );
    assert!(session.mux.is_explorer_open());

    session
        .handle_line_async("launch tic-tac-toe")
        .await
        .unwrap();
    session
        .handle_line_async("split h text-counter")
        .await
        .unwrap();
    assert_eq!(session.mux.session_count(), 2);

    let ttt_sid = session.mux.session_order()[0].clone();
    let cnt_sid = session.mux.session_order()[1].clone();

    session
        .handle_line_async(&format!("focus {ttt_sid}"))
        .await
        .unwrap();
    session.handle_line_async("send 0").await.unwrap();
    session.handle_line_async("send 4").await.unwrap();
    session.handle_line_async("preset quarters").await.unwrap();
    session
        .handle_line_async(&format!("bg {cnt_sid}"))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&cnt_sid).unwrap().status,
        SessionStatus::Background
    );

    let txt = session.render_text_mode_with_mux(120);
    assert_escape_and_control_free("render_text_mode_with_mux", &txt);
    for needle in [
        REGION_QOTD,
        REGION_EXPLORE_GRAPH,
        REGION_STREAM,
        REGION_DISCOVER,
        REGION_APPS,
        "X---O----  plays=2 next=X",
        "status=BG",
        "restarts=0",
    ] {
        assert!(
            txt.contains(needle),
            "missing `{needle}` in text mode:\n{txt}"
        );
    }

    session
        .handle_line_async(&format!("fg {cnt_sid} top_left"))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&cnt_sid).unwrap().status,
        SessionStatus::Foreground
    );
    session.handle_line_async("page 4").await.unwrap();
    assert_eq!(session.state.active_page, DefaultViewPage::Apps);
    session.handle_line_async("page 1").await.unwrap();
    session.handle_line_async("resize 100 30").await.unwrap();
    session.handle_line_async("tick").await.unwrap();
    session
        .handle_line_async(&format!("close {cnt_sid}"))
        .await
        .unwrap();
    assert_eq!(session.mux.open_world_count(), 1);

    assert_eq!(
        session.handle_line_async("quit").await.unwrap(),
        DefaultViewAction::Quit
    );
    assert_eq!(session.mux.open_world_count(), 0);
}

#[test]
fn app_catalog_discovers_repo_apps_and_rejects_symlink_escapes_and_oversized_wasm() {
    // Lanes add apps every few hours, so pin the floor counted on
    // 2026-12-17 instead of an exact total that each new app breaks.
    let catalog = AppCatalog::discover(repo_apps_root());
    let pure_count = catalog.entries().iter().filter(|e| e.is_pure).count();
    let impure_count = catalog.entries().iter().filter(|e| !e.is_pure).count();
    assert_eq!(pure_count + impure_count, catalog.len());
    assert!(
        catalog.len() >= 260,
        "expected at least 260 repo apps, found {}",
        catalog.len()
    );
    assert!(
        pure_count >= 197,
        "expected at least 197 pure apps, found {pure_count}"
    );
    assert!(
        impure_count >= 63,
        "expected at least 63 impure apps, found {impure_count}"
    );

    let ttt = catalog.get("tic-tac-toe").unwrap();
    assert!(ttt.wasm_path.is_some());
    assert_eq!(catalog.load_wasm("tic-tac-toe").unwrap(), TIC_TAC_TOE_WASM);

    for entry in catalog.entries() {
        if let (Some(dir), Some(wasm)) = (&entry.app_dir, &entry.wasm_path) {
            assert!(wasm.starts_with(dir));
            assert!(fs::metadata(wasm).unwrap().len() <= MAX_WORLD_MODULE_BYTES as u64);
        }
    }

    let tmp = TempDirGuard::new("confinement");
    let apps_dir = tmp.path().join("apps");
    let outside_dir = tmp.path().join("outside");
    fs::create_dir_all(&apps_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();
    let outside_wasm = outside_dir.join("stolen.wasm");
    fs::write(&outside_wasm, TIC_TAC_TOE_WASM).unwrap();

    let outside_app = outside_dir.join("escaped-dir");
    fs::create_dir_all(&outside_app).unwrap();
    write_minimal_manifest(&outside_app, "escaped-dir");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside_app, apps_dir.join("escaped-dir")).unwrap();

    let evil_app = apps_dir.join("evil-wasm");
    fs::create_dir_all(evil_app.join("program")).unwrap();
    write_minimal_manifest(&evil_app, "evil-wasm");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside_wasm, evil_app.join("program/evil-wasm.wasm")).unwrap();

    let big_app = apps_dir.join("huge-wasm");
    fs::create_dir_all(big_app.join("program")).unwrap();
    write_minimal_manifest(&big_app, "huge-wasm");
    let big_file = fs::File::create(big_app.join("program/huge-wasm.wasm")).unwrap();
    big_file
        .set_len(u64::try_from(MAX_WORLD_MODULE_BYTES + 1).unwrap())
        .unwrap();

    let checked = AppCatalog::discover(&apps_dir);
    #[cfg(unix)]
    {
        assert!(checked.get("escaped-dir").is_none());
        assert!(checked.get("evil-wasm").unwrap().wasm_path.is_none());
        assert!(checked.load_wasm("evil-wasm").is_err());
        assert!(
            checked
                .errors()
                .iter()
                .any(|e| e.contains("evil-wasm") && e.contains("escapes"))
        );
    }
    assert!(checked.load_wasm("huge-wasm").is_err());
}

fn write_minimal_manifest(app_dir: &Path, id: &str) {
    let toml = format!(
        "[app]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n\n\
         [interfaces.web]\nmode = \"adapter\"\nroute = \"/{id}\"\n\n\
         [platforms]\nsupported = [\"roc-world\"]\npurity = \"pure\"\n"
    );
    fs::write(app_dir.join("app.toml"), toml).unwrap();
}

#[tokio::test]
async fn edge_case_slug_sanitization_and_max_depth_split_refusal() {
    let long_id = "a".repeat(80);
    let mut slug_catalog = AppCatalog::empty();
    for id in [
        "tic-tac-toe",
        "sticky-didit",
        "../My Upper! App",
        long_id.as_str(),
        "..",
    ] {
        let slug = sanitize_world_slug(id);
        let world_name = format!("pane-{slug}-99");
        assert!(world_name.len() <= MAX_WORLD_NAME_BYTES);
        validate_world_name(&world_name).unwrap();
        slug_catalog.register_bytes(id, id, TIC_TAC_TOE_WASM, true);
    }
    let mut slug_mux = WorldPaneMux::new(slug_catalog);
    for id in [
        "tic-tac-toe",
        "sticky-didit",
        "../My Upper! App",
        long_id.as_str(),
    ] {
        let sid = slug_mux.launch_app(id, None, (80, 24)).await.unwrap();
        assert!(validate_world_name(&slug_mux.session(&sid).unwrap().world_name).is_ok());
    }
    slug_mux.shutdown_all().await;
    assert_eq!(slug_mux.open_world_count(), 0);
    slug_mux.shutdown_all().await;
    assert_eq!(slug_mux.session_count(), 0);

    // MAX_DEPTH (64): 63 recursive splits reach depth 63; 64th fails cleanly without leaking worlds.
    let mut depth_mux = WorldPaneMux::new(built_in_catalog());
    for _ in 0..63 {
        depth_mux
            .split_slot(SplitDir::Horizontal, None, (120, 40))
            .await
            .unwrap();
    }
    let tree_before = depth_mux.workspace_tree().clone();
    let overflow = depth_mux
        .split_slot(SplitDir::Horizontal, Some("tic-tac-toe"), (120, 40))
        .await
        .unwrap_err();
    assert_eq!(
        overflow.downcast_ref::<LayoutError>(),
        Some(&LayoutError::MaxDepthExceeded)
    );
    assert_eq!(depth_mux.workspace_tree(), &tree_before);
    assert_eq!(depth_mux.open_world_count(), 0);
}

#[tokio::test]
async fn edge_case_tiny_terminals_screen_surface_and_escape_sanitization() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    session.state.qotd = "\x1b[31mEvil\x07\u{009b}2J\u{009d}0;x\u{009c}".to_owned();
    let _ = session
        .mux
        .launch_app("roc-screen", None, (80, 24))
        .await
        .unwrap();
    let _ = session
        .mux
        .launch_app("text-counter", None, (80, 24))
        .await
        .unwrap();
    session.sync_state();

    for (w, h) in [(10, 5), (1, 1), (0, 0)] {
        let _ = draw_to_string(&session, w, h);
    }
    let clean_txt = session.render_text_mode_with_mux(60);
    assert_escape_and_control_free("adversarial text mode", &clean_txt);

    // Direct ScreenSurface cell check: StyleToken override, wide-glyph continuation skip, 0x0 guard.
    let (tok_fg, tok_bold) = StyleToken::Warning.ansi_style();
    let valid_screen = ScreenSurface::from_cells(
        3,
        1,
        vec![
            ScreenCell {
                symbol: "漢".to_owned(),
                fg: tok_fg,
                bg: 20,
                bold: tok_bold,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 2,
                token: Some(StyleToken::Warning),
            },
            ScreenCell {
                symbol: String::new(),
                fg: tok_fg,
                bg: 20,
                bold: tok_bold,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 0,
                token: Some(StyleToken::Warning),
            },
            ScreenCell {
                symbol: "X".to_owned(),
                fg: 0,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: None,
            },
        ],
    )
    .unwrap();
    let adversarial_screen = ScreenSurface {
        version: 1,
        width: 2,
        height: 1,
        cells: vec![
            ScreenCell {
                symbol: "\x1b\u{009b}".to_owned(),
                fg: 10,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: Some(StyleToken::Warning),
            },
            ScreenCell {
                symbol: "\x07!".to_owned(),
                fg: 0,
                bg: 0,
                bold: false,
                italic: false,
                strike: false,
                dim: false,
                opacity: None,
                columns: 1,
                token: None,
            },
        ],
    };
    let mut term = Terminal::new(TestBackend::new(4, 2)).unwrap();
    term.draw(|f| {
        render_screen_surface(f, Rect::new(0, 0, 0, 0), &valid_screen);
        render_screen_surface(f, Rect::new(0, 0, 3, 1), &valid_screen);
        render_screen_surface(f, Rect::new(0, 1, 2, 1), &adversarial_screen);
    })
    .unwrap();
    let cell0 = &term.backend().buffer()[(0, 0)];
    assert_eq!(cell0.fg, Color::Indexed(tok_fg));
    assert_eq!(cell0.bg, Color::Indexed(20));
    assert_eq!(cell0.modifier.contains(Modifier::BOLD), tok_bold);
    let override_cell = &term.backend().buffer()[(0, 1)];
    assert_eq!(override_cell.fg, Color::Indexed(tok_fg));
    assert_eq!(override_cell.modifier.contains(Modifier::BOLD), tok_bold);
    assert_escape_and_control_free("screen surface sanitized", &buffer_text(&term));

    session.mux.shutdown_all().await;
}

#[tokio::test]
async fn edge_case_background_close_reforeground_and_idempotent_shutdown() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    let s1 = session
        .mux
        .launch_app("roc-screen", None, (80, 24))
        .await
        .unwrap();
    let s2 = session
        .mux
        .launch_app("text-counter", None, (80, 24))
        .await
        .unwrap();

    // Backgrounding the only foreground pane resets input_target to Shell & keeps WorldLease live.
    session.mux.switch_preset("single", (80, 24)).await.unwrap();
    session.mux.focus_slot(&s1).unwrap();
    assert!(session.mux.enter_pane_input());
    session.mux.background_session(&s1).unwrap();
    assert_eq!(session.mux.input_target(), &InputTarget::Shell);
    assert_eq!(session.mux.open_world_count(), 2);
    assert_eq!(session.mux.session(&s1).unwrap().restart_count, 0);
    let _ = draw_to_string(&session, 100, 30);

    // Re-foregrounding an already-foreground session into the same slot is idempotent.
    let single_slot = collect_slots(session.mux.workspace_tree())[0]
        .slot_id
        .clone();
    session
        .mux
        .foreground_session(&s1, Some(&single_slot), (80, 24))
        .await
        .unwrap();
    session
        .mux
        .foreground_session(&s1, Some(&single_slot), (80, 24))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&s1).unwrap().status,
        SessionStatus::Foreground
    );

    // Re-foregrounding s2 into occupied slot demotes s1 to Background with restart_count == 0.
    session
        .mux
        .foreground_session(&s2, Some(&single_slot), (80, 24))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&s2).unwrap().status,
        SessionStatus::Foreground
    );
    assert_eq!(
        session.mux.session(&s1).unwrap().status,
        SessionStatus::Background
    );
    assert_eq!(session.mux.session(&s1).unwrap().restart_count, 0);
    assert_eq!(session.mux.session(&s2).unwrap().restart_count, 0);

    // Closing focused pane decrements open_world_count immediately; unknown close returns Ok(false).
    assert!(session.mux.enter_pane_input());
    assert!(session.mux.close_session(&s2).await.unwrap());
    assert_eq!(session.mux.input_target(), &InputTarget::Shell);
    assert_eq!(session.mux.open_world_count(), 1);
    assert!(!session.mux.close_session("nonexistent").await.unwrap());

    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

/// Validated zero-import Plaza ABI v1 WASM whose `plaza_init` and `plaza_view`
/// succeed (passing `install_wasm`) while `plaza_layout` traps (`unreachable`).
const TRAP_LAYOUT_WASM: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x23, 0x06, 0x60, 0x01, 0x7f, 0x01, 0x7f,
    0x60, 0x02, 0x7f, 0x7f, 0x00, 0x60, 0x01, 0x7e, 0x01, 0x7f, 0x60, 0x04, 0x7f, 0x7f, 0x7f, 0x7f,
    0x01, 0x7f, 0x60, 0x03, 0x7f, 0x7e, 0x7e, 0x01, 0x7f, 0x60, 0x00, 0x01, 0x7f, 0x03, 0x08, 0x07,
    0x00, 0x01, 0x02, 0x03, 0x00, 0x04, 0x05, 0x05, 0x04, 0x01, 0x01, 0x01, 0x01, 0x07, 0x6d, 0x08,
    0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x00, 0x0b, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f,
    0x61, 0x6c, 0x6c, 0x6f, 0x63, 0x00, 0x00, 0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x66, 0x72,
    0x65, 0x65, 0x00, 0x01, 0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x69, 0x6e, 0x69, 0x74, 0x00,
    0x02, 0x0c, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x00, 0x03,
    0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x76, 0x69, 0x65, 0x77, 0x00, 0x04, 0x0c, 0x70, 0x6c,
    0x61, 0x7a, 0x61, 0x5f, 0x6c, 0x61, 0x79, 0x6f, 0x75, 0x74, 0x00, 0x05, 0x0d, 0x70, 0x6c, 0x61,
    0x7a, 0x61, 0x5f, 0x6f, 0x75, 0x74, 0x5f, 0x6c, 0x65, 0x6e, 0x00, 0x06, 0x0a, 0x21, 0x07, 0x04,
    0x00, 0x41, 0x00, 0x0b, 0x02, 0x00, 0x0b, 0x04, 0x00, 0x41, 0x00, 0x0b, 0x04, 0x00, 0x20, 0x00,
    0x0b, 0x04, 0x00, 0x41, 0x20, 0x0b, 0x03, 0x00, 0x00, 0x0b, 0x04, 0x00, 0x41, 0x02, 0x0b, 0x0b,
    0x08, 0x01, 0x00, 0x41, 0x20, 0x0b, 0x02, 0x6f, 0x6b,
];

#[tokio::test]
async fn launch_app_trapping_plaza_layout_rolls_back_atomically_with_zero_world_leak() {
    let mut catalog = built_in_catalog();
    catalog.register_bytes("trap-layout", "Trap Layout", TRAP_LAYOUT_WASM, true);
    let mut mux = WorldPaneMux::new(catalog);
    let vp = (120, 36);

    let s_ttt = mux
        .launch_app("tic-tac-toe", Some("main"), vp)
        .await
        .unwrap();
    mux.send_input_str(&s_ttt, "0", vp).await.unwrap();
    assert!(mux.enter_pane_input());

    let tree_before = mux.workspace_tree().clone();
    let focus_before = mux.focused_slot_id().map(str::to_owned);
    let input_before = mux.input_target().clone();

    // 1. Overwriting occupied slot must fail cleanly without leaking world or demoting occupant.
    assert!(
        mux.launch_app("trap-layout", Some("main"), vp)
            .await
            .is_err()
    );
    assert_eq!(mux.open_world_count(), 1);
    assert_eq!(mux.session_count(), 1);
    assert_eq!(mux.workspace_tree(), &tree_before);
    assert_eq!(mux.focused_slot_id(), focus_before.as_deref());
    assert_eq!(mux.input_target(), &input_before);
    let healthy = mux.session(&s_ttt).unwrap();
    assert_eq!(healthy.status, SessionStatus::Foreground);
    assert_eq!(healthy.slot_id.as_deref(), Some("main"));
    assert_ttt_view(
        &healthy.last_lines,
        "X--------  plays=1 next=O",
        "X | - | -\n- | - | -\n- | - | -",
    );

    // 2. AutoSplit path (`target_slot = None`) and `split_slot` path also roll back cleanly.
    assert!(mux.launch_app("trap-layout", None, vp).await.is_err());
    assert_eq!(mux.open_world_count(), 1);
    assert_eq!(mux.workspace_tree(), &tree_before);
    assert!(
        mux.split_slot(SplitDir::Horizontal, Some("trap-layout"), vp)
            .await
            .is_err()
    );
    assert_eq!(mux.open_world_count(), 1);
    assert_eq!(mux.workspace_tree(), &tree_before);
    assert_eq!(mux.focused_slot_id(), focus_before.as_deref());
    assert_eq!(mux.input_target(), &input_before);

    mux.shutdown_all().await;
    assert_eq!(mux.open_world_count(), 0);
}

#[test]
fn confinement_rejects_toctou_app_dir_swap_missing_app_dir_dir_wasm_and_purity_spoofing() {
    let tmp = TempDirGuard::new("confinement-it2");
    let apps_dir = tmp.path().join("apps");
    let outside_dir = tmp.path().join("outside");
    fs::create_dir_all(&apps_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();

    // 1. Directory masquerading as `program/<id>.wasm` must report "not a regular file".
    let dir_app = apps_dir.join("dir-wasm");
    fs::create_dir_all(dir_app.join("program/dir-wasm.wasm")).unwrap();
    write_minimal_manifest(&dir_app, "dir-wasm");

    // 2. Manifest claiming `purity = "pure"` alongside impure caps must fail closed.
    let spoof_app = apps_dir.join("spoof-pure");
    fs::create_dir_all(&spoof_app).unwrap();
    fs::write(
        spoof_app.join("app.toml"),
        "[app]\nid = \"spoof-pure\"\nname = \"Spoof\"\nversion = \"0.1.0\"\npurity = \"pure\"\n\
         [capabilities]\nrequest = [\"players\"]\n\
         [interfaces.web]\nmode = \"adapter\"\nroute = \"/spoof-pure\"\n\
         [platforms]\nsupported = [\"roc-world\"]\npurity = \"pure\"\npermissions = [\"*\"]\n",
    )
    .unwrap();

    // 3. Legitimate app whose directory is swapped for an outside symlink after discover().
    let toctou_app = apps_dir.join("toctou-app");
    fs::create_dir_all(toctou_app.join("program")).unwrap();
    write_minimal_manifest(&toctou_app, "toctou-app");
    let legit_wasm = toctou_app.join("program/toctou-app.wasm");
    fs::write(&legit_wasm, TIC_TAC_TOE_WASM).unwrap();

    let catalog = AppCatalog::discover(&apps_dir);
    assert!(catalog.get("dir-wasm").unwrap().wasm_path.is_none());
    assert!(
        catalog
            .errors()
            .iter()
            .any(|e| e.contains("dir-wasm") && e.contains("not a regular file"))
    );
    assert!(!catalog.get("spoof-pure").unwrap().is_pure);
    assert!(
        catalog
            .errors()
            .iter()
            .any(|e| e.contains("spoof-pure") && e.contains("impure"))
    );

    // Disk-backed entry with `app_dir: None` must fail closed.
    let mut manual = AppCatalog::empty();
    manual.register_entry(AppCatalogEntry {
        app_id: "unpinned".to_owned(),
        name: "Unpinned".to_owned(),
        description: String::new(),
        wasm_path: Some(legit_wasm),
        app_dir: None,
        wasm_bytes: None,
        is_pure: true,
        default_mode: EmbedMode::Embed,
        requested_caps: Vec::new(),
        supported_platforms: vec!["roc-world".to_owned()],
    });
    assert!(
        manual
            .load_wasm("unpinned")
            .unwrap_err()
            .to_string()
            .contains("confinement")
    );

    #[cfg(unix)]
    {
        let evil_target = outside_dir.join("evil-app");
        fs::create_dir_all(evil_target.join("program")).unwrap();
        fs::write(
            evil_target.join("program/toctou-app.wasm"),
            b"STOLEN_OUTSIDE_WASM",
        )
        .unwrap();
        fs::rename(&toctou_app, apps_dir.join("toctou-app.bak")).unwrap();
        std::os::unix::fs::symlink(&evil_target, &toctou_app).unwrap();
        assert!(catalog.load_wasm("toctou-app").is_err());

        let rel_app = apps_dir.join("rel-escape");
        fs::create_dir_all(rel_app.join("program")).unwrap();
        write_minimal_manifest(&rel_app, "rel-escape");
        std::os::unix::fs::symlink(
            "../../../outside/evil-app/program/toctou-app.wasm",
            rel_app.join("program/rel-escape.wasm"),
        )
        .unwrap();
        let rel_cat = AppCatalog::discover(&apps_dir);
        assert!(rel_cat.get("rel-escape").unwrap().wasm_path.is_none());
        assert!(
            rel_cat
                .errors()
                .iter()
                .any(|e| e.contains("rel-escape") && e.contains("escapes"))
        );
    }
}

#[tokio::test]
async fn tabbed_preset_switches_active_tab_and_preserves_real_viewport() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    session.mux.set_explorer_open(false);
    let vp = (120, 36);
    session.mux.switch_preset("tabbed", vp).await.unwrap();

    let s_ttt = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    let s_cnt = session
        .mux
        .launch_app("text-counter", None, vp)
        .await
        .unwrap();
    let s_scr = session
        .mux
        .launch_app("roc-screen", None, vp)
        .await
        .unwrap();
    session.mux.send_input_str(&s_ttt, "0", vp).await.unwrap();
    session.mux.send_input_str(&s_cnt, "inc", vp).await.unwrap();
    session.sync_state();

    // Focus tab_2 directly via focus_slot and verify Tabs::active_idx updated.
    session.mux.focus_slot("tab_2").unwrap();
    let solved = session.mux.solve_workspace(Rect::new(0, 0, 100, 30));
    let tab1 = solved.iter().find(|s| s.slot_id == "tab_1").unwrap();
    let tab2 = solved.iter().find(|s| s.slot_id == "tab_2").unwrap();
    assert!(!tab1.active);
    assert!(tab2.active && tab2.rect.width > 10 && tab2.rect.height > 5);

    session.mux.send_input_str(&s_cnt, "inc", vp).await.unwrap();
    let cnt_vp = session.mux.session(&s_cnt).unwrap().last_viewport;
    assert!(
        cnt_vp.0 > 1 && cnt_vp.1 > 1,
        "tab_2 viewport collapsed: {cnt_vp:?}"
    );

    let frame_tab2 = draw_to_string(&session, 140, 40);
    assert!(
        frame_tab2.contains("count=2"),
        "tab_2 content missing:\n{frame_tab2}"
    );

    // Cycle focus via ']' to tab_3 (`roc-screen`) and verify it activates & renders.
    session.handle_key_async(&Key::Char(']')).await.unwrap();
    assert_eq!(session.mux.focused_slot_id(), Some("tab_3"));
    let scr_vp = session.mux.session(&s_scr).unwrap().last_viewport;
    assert!(
        scr_vp.0 > 1 && scr_vp.1 > 1,
        "tab_3 viewport collapsed: {scr_vp:?}"
    );

    // Line command `focus tab_1` switches back to tab_1 cleanly.
    session.handle_line_async("focus tab_1").await.unwrap();
    assert_eq!(session.mux.focused_slot_id(), Some("tab_1"));
    let frame_tab1 = draw_to_string(&session, 140, 40);
    assert!(frame_tab1.contains("X--------  plays=1 next=O"));

    session.mux.shutdown_all().await;
}

#[tokio::test]
async fn close_unrelated_preserves_focus_and_focus_syncs_input_target() {
    let mut mux = WorldPaneMux::new(built_in_catalog());
    let vp = (120, 36);
    mux.switch_preset("quarters", vp).await.unwrap();
    let s1 = mux.launch_app("tic-tac-toe", None, vp).await.unwrap();
    let s2 = mux.launch_app("text-counter", None, vp).await.unwrap();
    let s3 = mux.launch_app("roc-screen", None, vp).await.unwrap();
    mux.background_session(&s3).unwrap();

    // Focus s2 (`top_right`) and enter ChildPane mode.
    mux.focus_slot(&s2).unwrap();
    assert!(mux.enter_pane_input());
    assert_eq!(mux.focused_slot_id(), Some("top_right"));
    assert_eq!(mux.input_target(), &InputTarget::ChildPane(s2.clone()));

    // Closing backgrounded s3 must NOT hijack focus or desync input_target.
    assert!(mux.close_session(&s3).await.unwrap());
    assert_eq!(mux.focused_slot_id(), Some("top_right"));
    assert_eq!(mux.input_target(), &InputTarget::ChildPane(s2.clone()));
    assert_eq!(mux.open_world_count(), 2);

    // Moving focus to s1 (`top_left`) while in ChildPane must synchronize input_target to s1.
    mux.focus_slot(&s1).unwrap();
    assert_eq!(mux.focused_slot_id(), Some("top_left"));
    assert_eq!(mux.input_target(), &InputTarget::ChildPane(s1.clone()));
    assert_eq!(mux.focused_session_id(), Some(s1.as_str()));

    // Closing unfocused mounted s2 must preserve focus on s1 (`top_left`).
    assert!(mux.close_session(&s2).await.unwrap());
    assert_eq!(mux.focused_slot_id(), Some("top_left"));
    assert_eq!(mux.input_target(), &InputTarget::ChildPane(s1.clone()));

    // Focusing an empty slot resets InputTarget::ChildPane cleanly back to Shell.
    mux.focus_slot("bottom_left").unwrap();
    assert_eq!(mux.focused_slot_id(), Some("bottom_left"));
    assert_eq!(mux.input_target(), &InputTarget::Shell);

    mux.shutdown_all().await;
}

#[tokio::test]
async fn sm_non_explore_preset_switch_preserves_mounted_panes_over_backgrounded() {
    let mut session = DefaultViewMuxSession::new(
        DefaultViewState::new(),
        WorldPaneMux::new(built_in_catalog()),
    );
    let vp = (120, 36);
    session.mux.switch_preset("split_h", vp).await.unwrap();
    let s1 = session
        .mux
        .launch_app("tic-tac-toe", None, vp)
        .await
        .unwrap();
    let s2 = session
        .mux
        .launch_app("roc-screen", None, vp)
        .await
        .unwrap();
    session.mux.background_session(&s1).unwrap();
    let s3 = session
        .mux
        .launch_app("text-counter", None, vp)
        .await
        .unwrap();
    session.sync_state();

    // Switch to SM Page 2 (Stream), then change preset to split_v while ExploreGraph is hidden.
    session
        .handle_key_async(&Key::Resize(48, 20))
        .await
        .unwrap();
    session.handle_key_async(&Key::Char('2')).await.unwrap();
    session.handle_line_async("preset split_v").await.unwrap();

    // Return to XL Page 1 (ExploreGraph): mounted s2 & s3 stay mounted; s1 stays backgrounded.
    session
        .handle_key_async(&Key::Resize(140, 40))
        .await
        .unwrap();
    session.handle_key_async(&Key::Char('1')).await.unwrap();
    assert_eq!(
        session.mux.session(&s1).unwrap().status,
        SessionStatus::Background
    );
    assert!(session.mux.session(&s1).unwrap().slot_id.is_none());
    assert_eq!(
        session.mux.session(&s2).unwrap().status,
        SessionStatus::Foreground
    );
    assert!(session.mux.session(&s2).unwrap().slot_id.is_some());
    assert_eq!(
        session.mux.session(&s3).unwrap().status,
        SessionStatus::Foreground
    );
    assert!(session.mux.session(&s3).unwrap().slot_id.is_some());
    assert_eq!(session.mux.restarts(), 0);

    // LG drawer toggle ('d') cleanly updates drawer_open and keeps panes alive.
    session
        .handle_key_async(&Key::Resize(100, 30))
        .await
        .unwrap();
    assert!(!session.state.drawer_open);
    session.handle_key_async(&Key::Char('d')).await.unwrap();
    assert!(session.state.drawer_open);

    session.mux.shutdown_all().await;
}

#[tokio::test]
async fn render_screen_surface_guards_malformed_surfaces_and_sidebar_scrolls_to_selection() {
    let degenerate_zero = ScreenSurface {
        version: 1,
        width: 0,
        height: 0,
        cells: Vec::new(),
    };
    let degenerate_empty = ScreenSurface {
        version: 1,
        width: 4,
        height: 2,
        cells: Vec::new(),
    };
    let degenerate_short = ScreenSurface {
        version: 1,
        width: 4,
        height: 2,
        cells: vec![ScreenCell {
            symbol: "A".to_owned(),
            fg: 0,
            bg: 0,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
            columns: 1,
            token: None,
        }],
    };
    let mut term = Terminal::new(TestBackend::new(10, 5)).unwrap();
    term.draw(|f| {
        render_screen_surface(f, Rect::new(0, 0, 10, 5), &degenerate_zero);
        render_screen_surface(f, Rect::new(0, 0, 10, 5), &degenerate_empty);
        render_screen_surface(f, Rect::new(0, 0, 10, 5), &degenerate_short);
    })
    .unwrap();

    // Explorer sidebar scrolls vertically so selected entry past visible rows stays rendered.
    let mut catalog = AppCatalog::empty();
    for idx in 0..30 {
        catalog.register_bytes(
            format!("app-{idx:02}"),
            format!("App {idx}"),
            TEXT_COUNTER_WASM,
            true,
        );
    }
    let mut session =
        DefaultViewMuxSession::new(DefaultViewState::new(), WorldPaneMux::new(catalog));
    assert!(session.mux.select_catalog_app("app-25"));
    let frame = draw_to_string(&session, 130, 16);
    assert!(
        frame.contains("> [P] app-25"),
        "scrolled selection missing:\n{frame}"
    );
    session.mux.shutdown_all().await;
}

/// Validated zero-import Plaza ABI v1 WASM whose `plaza_layout(model, w, h)`
/// returns `"ok"` when `w >= 50` and executes `unreachable` when `w < 50`.
const TRAP_NARROW_WASM: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x23, 0x06, 0x60, 0x01, 0x7f, 0x01, 0x7f,
    0x60, 0x02, 0x7f, 0x7f, 0x00, 0x60, 0x01, 0x7e, 0x01, 0x7f, 0x60, 0x04, 0x7f, 0x7f, 0x7f, 0x7f,
    0x01, 0x7f, 0x60, 0x03, 0x7f, 0x7e, 0x7e, 0x01, 0x7f, 0x60, 0x00, 0x01, 0x7f, 0x03, 0x08, 0x07,
    0x00, 0x01, 0x02, 0x03, 0x00, 0x04, 0x05, 0x05, 0x04, 0x01, 0x01, 0x01, 0x01, 0x07, 0x6d, 0x08,
    0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x00, 0x0b, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f,
    0x61, 0x6c, 0x6c, 0x6f, 0x63, 0x00, 0x00, 0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x66, 0x72,
    0x65, 0x65, 0x00, 0x01, 0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x69, 0x6e, 0x69, 0x74, 0x00,
    0x02, 0x0c, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x00, 0x03,
    0x0a, 0x70, 0x6c, 0x61, 0x7a, 0x61, 0x5f, 0x76, 0x69, 0x65, 0x77, 0x00, 0x04, 0x0c, 0x70, 0x6c,
    0x61, 0x7a, 0x61, 0x5f, 0x6c, 0x61, 0x79, 0x6f, 0x75, 0x74, 0x00, 0x05, 0x0d, 0x70, 0x6c, 0x61,
    0x7a, 0x61, 0x5f, 0x6f, 0x75, 0x74, 0x5f, 0x6c, 0x65, 0x6e, 0x00, 0x06, 0x0a, 0x2b, 0x07, 0x04,
    0x00, 0x41, 0x00, 0x0b, 0x02, 0x00, 0x0b, 0x04, 0x00, 0x41, 0x00, 0x0b, 0x04, 0x00, 0x20, 0x00,
    0x0b, 0x04, 0x00, 0x41, 0x20, 0x0b, 0x0d, 0x00, 0x20, 0x01, 0x42, 0x32, 0x54, 0x04, 0x40, 0x00,
    0x0b, 0x41, 0x20, 0x0b, 0x04, 0x00, 0x41, 0x02, 0x0b, 0x0b, 0x08, 0x01, 0x00, 0x41, 0x20, 0x0b,
    0x02, 0x6f, 0x6b,
];

#[cfg(unix)]
#[tokio::test]
async fn toctou_fifo_swap_rejects_immediately_without_blocking() {
    use std::process::Command;
    use std::time::Duration;

    let tmp = TempDirGuard::new("toctou-fifo");
    let apps_dir = tmp.path().join("apps");
    let fifo_pkg = apps_dir.join("toctou-fifo");
    fs::create_dir_all(fifo_pkg.join("program")).unwrap();
    write_minimal_manifest(&fifo_pkg, "toctou-fifo");
    let wasm_path = fifo_pkg.join("program/toctou-fifo.wasm");
    fs::write(&wasm_path, TIC_TAC_TOE_WASM).unwrap();

    let catalog = AppCatalog::discover(&apps_dir);
    assert!(catalog.get("toctou-fifo").unwrap().wasm_path.is_some());

    // Replace regular WASM file with a real POSIX FIFO after discover().
    fs::remove_file(&wasm_path).unwrap();
    let status = Command::new("mkfifo").arg(&wasm_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    // Must fail immediately with "not a regular file" and NEVER hang in openat().
    let load_res = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::task::spawn_blocking(move || catalog.load_wasm("toctou-fifo")),
    )
    .await
    .expect("load_wasm hung on TOCTOU FIFO swap")
    .expect("spawn_blocking panicked");
    let err = load_res.unwrap_err().to_string();
    assert!(
        err.contains("not a regular file"),
        "expected 'not a regular file' error, got: {err}"
    );

    // Direct discovery on a pre-existing FIFO must also reject cleanly without blocking.
    let rediscovered = AppCatalog::discover(&apps_dir);
    assert!(rediscovered.get("toctou-fifo").unwrap().wasm_path.is_none());
    assert!(
        rediscovered
            .errors()
            .iter()
            .any(|e| e.contains("toctou-fifo") && e.contains("not a regular file"))
    );
}

#[tokio::test]
async fn sibling_narrow_trap_isolates_fault_and_preserves_launch_atomicity() {
    let mut catalog = built_in_catalog();
    catalog.register_bytes("trap-narrow", "Trap Narrow", TRAP_NARROW_WASM, true);
    catalog.register_bytes("trap-layout", "Trap Layout", TRAP_LAYOUT_WASM, true);
    let mut session =
        DefaultViewMuxSession::new(DefaultViewState::new(), WorldPaneMux::new(catalog));
    session.mux.set_explorer_open(false);

    // Launch narrow-sensitive sibling at wide viewport (>= 50 cols -> succeeds cleanly).
    let s_narrow = session
        .mux
        .launch_app("trap-narrow", Some("main"), (120, 36))
        .await
        .unwrap();
    assert!(session.mux.session(&s_narrow).unwrap().last_error.is_none());
    session
        .handle_key_async(&Key::Resize(80, 24))
        .await
        .unwrap();

    // Auto-split launch `tic-tac-toe` at (80, 24): narrows `trap-narrow` below 50 cols,
    // triggering a sibling refresh trap that must be isolated onto `s_narrow.last_error`.
    let action = session
        .handle_line_async("launch tic-tac-toe")
        .await
        .unwrap();
    assert_eq!(action, DefaultViewAction::Redraw);
    assert_eq!(session.mux.session_count(), 2);
    assert_eq!(session.mux.open_world_count(), 2);
    assert_eq!(session.state.sessions.len(), 2);

    let narrow_err = session
        .mux
        .session(&s_narrow)
        .unwrap()
        .last_error
        .as_deref()
        .expect("narrow-trapping sibling must record isolated last_error");
    assert_escape_and_control_free("isolated sibling error", narrow_err);

    let s_ttt = session.mux.focused_session_id().unwrap().to_owned();
    assert_eq!(session.mux.session(&s_ttt).unwrap().app_id, "tic-tac-toe");
    let ttt_ticks_before = session.mux.session(&s_ttt).unwrap().tick_count;

    // Resize to (70, 20): misbehaving sibling must NOT starve healthy `tic-tac-toe`.
    session
        .handle_key_async(&Key::Resize(70, 20))
        .await
        .unwrap();
    assert!(session.mux.session(&s_ttt).unwrap().tick_count > ttt_ticks_before);
    session
        .mux
        .send_input_str(&s_ttt, "0", (70, 20))
        .await
        .unwrap();
    assert_ttt_view(
        &session.mux.session(&s_ttt).unwrap().last_lines,
        "X--------  plays=1 next=O",
        "X | - | -\n- | - | -\n- | - | -",
    );

    // Widening back to single full pane clears the recovered sibling's stale `last_error`.
    session
        .mux
        .switch_preset("single", (120, 36))
        .await
        .unwrap();
    assert!(session.mux.session(&s_narrow).unwrap().last_error.is_none());

    // Broken launching app (`trap-layout`) still fails closed and rolls back atomically.
    assert!(
        session
            .handle_line_async("launch trap-layout")
            .await
            .is_err()
    );
    assert_eq!(session.mux.open_world_count(), 2);
    assert_eq!(session.mux.session_count(), 2);
    assert_eq!(session.state.sessions.len(), 2);

    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

#[tokio::test]
async fn inactive_tab_viewport_catalog_refresh_and_sidebar_purity_badge() {
    let mut catalog = built_in_catalog();
    catalog.register_entry(AppCatalogEntry {
        app_id: "spoof-mem".to_owned(),
        name: "Spoof In-Memory".to_owned(),
        description: String::new(),
        wasm_path: None,
        app_dir: None,
        wasm_bytes: Some(std::sync::Arc::from(TEXT_COUNTER_WASM)),
        is_pure: true,
        default_mode: EmbedMode::Embed,
        requested_caps: vec!["players".to_owned()],
        supported_platforms: vec!["roc-world".to_owned()],
    });
    let mut session =
        DefaultViewMuxSession::new(DefaultViewState::new(), WorldPaneMux::new(catalog));

    // 1. Contradictory in-memory entry displays `[I]` consistently with launch_app.
    let sidebar_frame = draw_to_string(&session, 130, 30);
    assert!(
        sidebar_frame.contains("[I] spoof-mem"),
        "sidebar badge mismatch:\n{sidebar_frame}"
    );
    assert!(!sidebar_frame.contains("[P] spoof-mem"));
    assert!(sidebar_frame.contains("[P] tic-tac-toe"));

    // 2. `"catalog"` line command refreshes visible panes to the narrower sidebar-open viewport.
    session.mux.set_explorer_open(false);
    session
        .handle_key_async(&Key::Resize(100, 30))
        .await
        .unwrap();
    let vp_initial = session.workspace_viewport();
    let s_cnt = session
        .mux
        .launch_app("text-counter", Some("main"), vp_initial)
        .await
        .unwrap();
    session.sync_state();
    let vp_before = session.mux.session(&s_cnt).unwrap().last_viewport;
    let ticks_before = session.mux.session(&s_cnt).unwrap().tick_count;
    session.handle_line_async("catalog").await.unwrap();
    assert!(session.mux.is_explorer_open());
    let cnt_after = session.mux.session(&s_cnt).unwrap();
    assert!(
        cnt_after.tick_count > ticks_before,
        "catalog command did not refresh visible pane"
    );
    assert!(
        cnt_after.last_viewport.0 < vp_before.0,
        "viewport did not narrow for sidebar"
    );

    // 3. Direct `send_input_str` on an inactive tab preserves real viewport (never collapses to 1x1).
    session
        .mux
        .switch_preset("tabbed", (100, 30))
        .await
        .unwrap();
    let s_tab2 = session
        .mux
        .launch_app("roc-screen", Some("tab_2"), (100, 30))
        .await
        .unwrap();
    session.mux.focus_slot("tab_1").unwrap();
    session
        .mux
        .send_input_str(&s_tab2, "x", (100, 30))
        .await
        .unwrap();
    let tab2_vp = session.mux.session(&s_tab2).unwrap().last_viewport;
    assert_eq!(
        tab2_vp,
        (100, 30),
        "inactive tab send collapsed viewport: {tab2_vp:?}"
    );

    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

#[tokio::test]
async fn input_fault_is_contained_faulted_and_restart_recovers() {
    // Design #21484, slice 1 (issue #21732), Verified-when items 1-2:
    // a world fault on the input path is contained — the pane goes
    // Faulted, the host call returns Ok, siblings are untouched —
    // and an explicit restart reopens the world and remounts it.
    let mut catalog = built_in_catalog();
    catalog.register_bytes("trap-narrow", "Trap Narrow", TRAP_NARROW_WASM, true);
    let mut session =
        DefaultViewMuxSession::new(DefaultViewState::new(), WorldPaneMux::new(catalog));
    session.mux.set_explorer_open(false);

    let s_narrow = session
        .mux
        .launch_app("trap-narrow", Some("main"), (120, 36))
        .await
        .unwrap();
    assert!(session.mux.session(&s_narrow).unwrap().last_error.is_none());

    // Auto-split launch narrows trap-narrow below its 50-column trap.
    let action = session
        .handle_line_async("launch tic-tac-toe")
        .await
        .unwrap();
    assert_eq!(action, DefaultViewAction::Redraw);
    let s_ttt = session.mux.focused_session_id().unwrap().to_owned();

    // The faulting keypress is contained: Ok from the host call, the
    // pane is Faulted with a host-drawn placeholder, and the fault
    // is recorded on that pane only.
    session
        .mux
        .send_input_str(&s_narrow, "x", (80, 24))
        .await
        .unwrap();
    let narrow = session.mux.session(&s_narrow).unwrap();
    assert_eq!(narrow.status, SessionStatus::Faulted);
    assert!(narrow.last_error.is_some());
    assert_eq!(narrow.restart_count, 0);
    assert!(
        narrow.last_lines.join("\n").contains("Trap Narrow"),
        "placeholder must name the part: {:?}",
        narrow.last_lines
    );
    assert!(
        narrow.last_lines.join("\n").contains("faulted"),
        "placeholder must carry the fault: {:?}",
        narrow.last_lines
    );

    // Further input to the faulted pane is dropped, still Ok.
    session
        .mux
        .send_input_str(&s_narrow, "y", (80, 24))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&s_narrow).unwrap().status,
        SessionStatus::Faulted
    );

    // The sibling is untouched and still advances on its own input.
    session
        .mux
        .send_input_str(&s_ttt, "0", (80, 24))
        .await
        .unwrap();
    assert_ttt_view(
        &session.mux.session(&s_ttt).unwrap().last_lines,
        "X--------  plays=1 next=O",
        "X | - | -\n- | - | -\n- | - | -",
    );
    assert_eq!(
        session.mux.session(&s_ttt).unwrap().status,
        SessionStatus::Foreground
    );

    // Restarting a pane that is not faulted is an error.
    assert!(
        session
            .mux
            .restart_faulted_pane(&s_ttt, (80, 24))
            .await
            .is_err()
    );

    // Widen back, then restart the faulted pane through the hub:
    // it remounts live, restart_count counts the fault restart.
    session
        .mux
        .switch_preset("single", (120, 36))
        .await
        .unwrap();
    assert_eq!(
        session.mux.session(&s_narrow).unwrap().status,
        SessionStatus::Faulted,
        "layout changes must not resurrect a faulted pane"
    );
    session
        .mux
        .restart_faulted_pane(&s_narrow, (120, 36))
        .await
        .unwrap();
    let narrow = session.mux.session(&s_narrow).unwrap();
    assert_ne!(narrow.status, SessionStatus::Faulted);
    assert_eq!(narrow.restart_count, 1);
    assert!(narrow.last_error.is_none());

    session.mux.shutdown_all().await;
    assert_eq!(session.mux.open_world_count(), 0);
}

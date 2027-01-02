//! Default `id` 5-region Layout View for the TUI shell.
//!
//! Coordinates the five default workspace regions across responsive terminal
//! column breakpoints (`XL >= 120`, `LG >= 90`, `MD >= 60`, `SM < 60`):
//!
//! 1. `[1:Explore+Graph]` (`explore_graph`) — Explorer + D5 polar graph (widest at XL)
//! 2. `[2:Stream]` (`stream`) — Global All-`id` interactive stream
//! 3. `[3:Discover]` (`discover`) — Merged Recent + Recommendations + Live Activity
//! 4. `[4:Apps/BG]` (`apps`) — Open app tabs & live background sessions
//! 5. `[5:QOTD]` (`qotd`) — Daily quote banner
//!
//! Keys `'1'`..`'5'` switch pages with `restarts=0` (live sessions are never
//! destroyed or restarted across resizes or page switches). Supports
//! [`WorldSurface::Semantic`] projection and strict `ID_DISPLAY=text`
//! zero-ESC line output.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use id::world_presentation::{
    SemanticAction, SemanticElement, SemanticNode, SemanticSurface, WorldSurface,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Paragraph, Wrap};
use serde_json::Value;

use crate::keys::Key;
use crate::present::escape_free;

/// Canonical region header for region 1 (Explore + Graph).
pub const REGION_EXPLORE_GRAPH: &str = "[1:Explore+Graph]";
/// Canonical region header for region 2 (Global Stream).
pub const REGION_STREAM: &str = "[2:Stream]";
/// Canonical region header for region 3 (Discover).
pub const REGION_DISCOVER: &str = "[3:Discover]";
/// Canonical region header for region 4 (Open Apps / Background).
pub const REGION_APPS: &str = "[4:Apps/BG]";
/// Canonical region header for region 5 (Quote of the Day).
pub const REGION_QOTD: &str = "[5:QOTD]";

/// Canonical refusal message for an unknown `ID_DISPLAY` value.
pub const UNKNOWN_DISPLAY_MODE_MSG: &str =
    "ID_DISPLAY must be one of: auto, alternate, primary, text";

/// One of the 5 switchable default-view pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DefaultViewPage {
    /// Center primary pane: Explorer + D5 polar radial graph.
    #[default]
    ExploreGraph,
    /// Left pane: Global All-`id` interactive stream.
    Stream,
    /// Right pane (collapsible drawer at LG): Recent + Recommendations + Live Activity.
    Discover,
    /// Bottom bar: Open app tabs & background sessions.
    Apps,
    /// Top banner: Daily Quote of the Day.
    Qotd,
}

impl DefaultViewPage {
    /// All 5 pages in canonical numeric key order (`'1'`..`'5'`).
    pub const ALL: [Self; 5] = [
        Self::ExploreGraph,
        Self::Stream,
        Self::Discover,
        Self::Apps,
        Self::Qotd,
    ];

    /// Stable machine identifier emitted in `PAGE: <id>` lines.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::ExploreGraph => "explore_graph",
            Self::Stream => "stream",
            Self::Discover => "discover",
            Self::Apps => "apps",
            Self::Qotd => "qotd",
        }
    }

    /// Canonical `[N:Label]` region title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExploreGraph => REGION_EXPLORE_GRAPH,
            Self::Stream => REGION_STREAM,
            Self::Discover => REGION_DISCOVER,
            Self::Apps => REGION_APPS,
            Self::Qotd => REGION_QOTD,
        }
    }

    /// Numeric shortcut key (`'1'`..`'5'`).
    #[must_use]
    pub const fn shortcut(self) -> char {
        match self {
            Self::ExploreGraph => '1',
            Self::Stream => '2',
            Self::Discover => '3',
            Self::Apps => '4',
            Self::Qotd => '5',
        }
    }

    /// Parse a numeric shortcut (`'1'`..`'5'`).
    #[must_use]
    pub const fn from_key_char(ch: char) -> Option<Self> {
        match ch {
            '1' => Some(Self::ExploreGraph),
            '2' => Some(Self::Stream),
            '3' => Some(Self::Discover),
            '4' => Some(Self::Apps),
            '5' => Some(Self::Qotd),
            _ => None,
        }
    }

    /// Parse a page name or shortcut string (`"1"`..`"5"`, `"explore_graph"`, etc.).
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "1" | "explore_graph" | "explore" | "center" => Some(Self::ExploreGraph),
            "2" | "stream" => Some(Self::Stream),
            "3" | "discover" => Some(Self::Discover),
            "4" | "apps" | "bg" => Some(Self::Apps),
            "5" | "qotd" => Some(Self::Qotd),
            _ => None,
        }
    }

    /// Zero-based index of this page within [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::ExploreGraph => 0,
            Self::Stream => 1,
            Self::Discover => 2,
            Self::Apps => 3,
            Self::Qotd => 4,
        }
    }

    /// Next page in cyclic `'1'`..`'5'` order.
    #[must_use]
    pub const fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    /// Previous page in cyclic `'1'`..`'5'` order.
    #[must_use]
    pub const fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Responsive terminal column breakpoint for the Default View.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TuiBreakpoint {
    /// Extra-large (`>= 120` cols): full 5-region layout with widest center pane.
    Xl,
    /// Large (`90..=119` cols): 2-column primary + collapsible Discover drawer.
    Lg,
    /// Medium (`60..=89` cols): adaptive single-column primary + switchable side panels.
    Md,
    /// Small (`< 60` cols): 5 individually switchable pages.
    Sm,
}

impl TuiBreakpoint {
    /// Classify a terminal width in columns into XL / LG / MD / SM.
    #[must_use]
    pub const fn from_cols(cols: u16) -> Self {
        if cols >= 120 {
            Self::Xl
        } else if cols >= 90 {
            Self::Lg
        } else if cols >= 60 {
            Self::Md
        } else {
            Self::Sm
        }
    }

    /// Canonical lowercase label (`"xl"`, `"lg"`, `"md"`, `"sm"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Xl => "xl",
            Self::Lg => "lg",
            Self::Md => "md",
            Self::Sm => "sm",
        }
    }

    /// Whether all five default workspace regions are simultaneously visible.
    #[must_use]
    pub const fn shows_all_regions(self) -> bool {
        matches!(self, Self::Xl)
    }

    /// Whether the viewport collapses to one switchable page at a time.
    #[must_use]
    pub const fn is_single_page(self) -> bool {
        matches!(self, Self::Sm)
    }
}

/// Supported `ID_DISPLAY` mode values for Default View rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TuiDisplayMode {
    /// Automatic capability detection.
    #[default]
    Auto,
    /// Full alternate-screen TUI.
    Alternate,
    /// Primary-screen TUI without alternate screen buffer.
    Primary,
    /// Escape-free plain text line mode (`0x1B` strictly forbidden).
    Text,
}

/// Error returned when parsing an unknown `ID_DISPLAY` value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayModeError {
    /// Canonical error message (never echoes untrusted input).
    pub message: &'static str,
}

impl std::fmt::Display for DisplayModeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for DisplayModeError {}

impl TuiDisplayMode {
    /// Parse an `ID_DISPLAY` value strictly (case-sensitive, matching `id-worlds`).
    ///
    /// # Errors
    ///
    /// Returns [`DisplayModeError`] with [`UNKNOWN_DISPLAY_MODE_MSG`] for any
    /// unrecognised mode string.
    pub fn parse(raw: &str) -> Result<Self, DisplayModeError> {
        match raw {
            "auto" => Ok(Self::Auto),
            "alternate" => Ok(Self::Alternate),
            "primary" => Ok(Self::Primary),
            "text" => Ok(Self::Text),
            _ => Err(DisplayModeError {
                message: UNKNOWN_DISPLAY_MODE_MSG,
            }),
        }
    }

    /// Canonical lowercase `ID_DISPLAY` token (`"auto"`, `"alternate"`, `"primary"`, `"text"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Alternate => "alternate",
            Self::Primary => "primary",
            Self::Text => "text",
        }
    }

    /// Whether this mode enforces escape-free plain text output (`0x1B` forbidden).
    #[must_use]
    pub const fn is_escape_free(self) -> bool {
        matches!(self, Self::Text)
    }
}

/// One entry in the Global All-`id` stream panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultStreamEntry {
    /// Stable entry identifier (e.g., `"st-1"`).
    pub id: String,
    /// Entry kind (`"chat"`, `"forums"`, `"microblog"`, `"app_result"`).
    pub kind: String,
    /// Author display name.
    pub author: String,
    /// Message text (always sanitized before display).
    pub body: String,
}

/// One live session tracked in the bottom `[4:Apps/BG]` pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultLiveSession {
    /// Stable session identifier preserved across resizes and page switches.
    pub session_id: String,
    /// Slot identifier hosting this session.
    pub slot_id: String,
    /// Hosted app identifier.
    pub app_id: String,
    /// Live state counter incremented on ticks.
    pub counter: u64,
    /// Number of forced restarts (invariant: stays `0` across resizes/switches).
    pub restart_count: u64,
}

/// Action returned by [`DefaultViewState::handle_key`] and [`DefaultViewState::handle_line`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultViewAction {
    /// State updated (or no-op); redraw the frame.
    Redraw,
    /// Exit the default view session.
    Quit,
}

/// State of the TUI Default `id` Layout View.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultViewState {
    /// Currently selected page (`'1'`..`'5'`).
    pub active_page: DefaultViewPage,
    /// Current terminal width in columns.
    pub cols: u16,
    /// Current terminal height in rows.
    pub rows: u16,
    /// Whether the collapsible Discover drawer is open at LG.
    pub drawer_open: bool,
    /// Quote of the Day banner text.
    pub qotd: String,
    /// Global stream entries.
    pub stream_entries: Vec<DefaultStreamEntry>,
    /// Center Explore + Graph lines (may be updated from [`WorldSurface::Semantic`]).
    pub explorer_lines: Vec<String>,
    /// Merged Discover items (Recent + Recommendations + Live Activity).
    pub discover_lines: Vec<String>,
    /// Live background/foreground sessions preserved across resizes & switches.
    pub sessions: Vec<DefaultLiveSession>,
    /// Cumulative session restart counter (invariant: `0`).
    pub restarts: u64,
    /// Next numeric suffix for launched sessions.
    next_session_num: u64,
}

impl Default for DefaultViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl DefaultViewState {
    /// Construct the default 5-region workspace state with one live initial session.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_page: DefaultViewPage::ExploreGraph,
            cols: 120,
            rows: 36,
            drawer_open: false,
            qotd: "Simplicity is prerequisite for reliability. — Edsger Dijkstra".to_owned(),
            stream_entries: vec![
                DefaultStreamEntry {
                    id: "st-1".to_owned(),
                    kind: "chat".to_owned(),
                    author: "alice".to_owned(),
                    body: "Welcome to the unified ID stream!".to_owned(),
                },
                DefaultStreamEntry {
                    id: "st-2".to_owned(),
                    kind: "forums".to_owned(),
                    author: "bob".to_owned(),
                    body: "Thread: Architecture notes for default view.".to_owned(),
                },
                DefaultStreamEntry {
                    id: "st-3".to_owned(),
                    kind: "microblog".to_owned(),
                    author: "carol".to_owned(),
                    body: "Deterministic polar radial graphs shipped!".to_owned(),
                },
                DefaultStreamEntry {
                    id: "st-4".to_owned(),
                    kind: "app_result".to_owned(),
                    author: "dave".to_owned(),
                    body: "chess match 1-0".to_owned(),
                },
            ],
            explorer_lines: vec![
                "D5 Polar Graph: obj-root (ring=0, angle=0)".to_owned(),
                "  <- reply: obj-reply-1 (ring=1)".to_owned(),
                "  -> quote: obj-quote-1 (ring=1)".to_owned(),
                "Files: architecture.md | roadmap.deck".to_owned(),
            ],
            discover_lines: vec![
                "Recent: Architecture Guide, D5 Graph Spec".to_owned(),
                "Recommendations: Spec Excerpt (graph-neighbor)".to_owned(),
                "Live Activity: bob replied to Root Design Note".to_owned(),
            ],
            sessions: vec![DefaultLiveSession {
                session_id: "sess-initial-1".to_owned(),
                slot_id: "slot-1".to_owned(),
                app_id: "docs-viewer".to_owned(),
                counter: 1,
                restart_count: 0,
            }],
            restarts: 0,
            next_session_num: 2,
        }
    }

    /// Active responsive breakpoint for the current column width.
    #[must_use]
    pub const fn breakpoint(&self) -> TuiBreakpoint {
        TuiBreakpoint::from_cols(self.cols)
    }

    /// Switch active page while preserving all live sessions (`restarts` untouched).
    pub const fn select_page(&mut self, page: DefaultViewPage) {
        self.active_page = page;
    }

    /// Resize the viewport while preserving all live sessions (`restarts` untouched).
    pub const fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows = rows;
    }

    /// Launch a new live session in the `[4:Apps/BG]` pool without restarting existing ones.
    pub fn launch_app(&mut self, app_id: &str) -> &DefaultLiveSession {
        let num = self.next_session_num;
        self.next_session_num = self.next_session_num.saturating_add(1);
        self.sessions.push(DefaultLiveSession {
            session_id: format!("sess-live-{num}"),
            slot_id: format!("slot-{num}"),
            app_id: escape_free(app_id),
            counter: 1,
            restart_count: 0,
        });
        // `push` just added an element so `last` is guaranteed; fall back safely anyway.
        let idx = self.sessions.len().saturating_sub(1);
        &self.sessions[idx]
    }

    /// Tick all live background/foreground sessions in place.
    pub fn tick_sessions(&mut self) {
        for session in &mut self.sessions {
            session.counter = session.counter.saturating_add(1);
        }
    }

    /// Synchronize live session summaries and cumulative restart count from an
    /// external multiplexer without disturbing other workspace panels.
    pub fn sync_live_sessions(&mut self, sessions: Vec<DefaultLiveSession>, restarts: u64) {
        self.sessions = sessions;
        self.restarts = restarts;
    }

    /// Handle a terminal [`Key`] event (`'1'`..`'5'` switches pages with `restarts=0`).
    pub fn handle_key(&mut self, key: &Key) -> DefaultViewAction {
        match key {
            Key::Esc | Key::CtrlC | Key::Char('q' | 'Q') => DefaultViewAction::Quit,
            Key::Char(ch) => {
                if let Some(page) = DefaultViewPage::from_key_char(*ch) {
                    self.select_page(page);
                } else if matches!(ch, 'd' | 'D') {
                    self.drawer_open = !self.drawer_open;
                } else if matches!(ch, 'l' | 'L') {
                    let _ = self.launch_app("decks");
                }
                DefaultViewAction::Redraw
            }
            Key::Resize(cols, rows) => {
                self.resize(*cols, *rows);
                DefaultViewAction::Redraw
            }
            Key::Tab => {
                let next_idx = (self.active_page as usize + 1) % DefaultViewPage::ALL.len();
                self.active_page = DefaultViewPage::ALL[next_idx];
                DefaultViewAction::Redraw
            }
            Key::BackTab => {
                let prev_idx = (self.active_page as usize + DefaultViewPage::ALL.len() - 1)
                    % DefaultViewPage::ALL.len();
                self.active_page = DefaultViewPage::ALL[prev_idx];
                DefaultViewAction::Redraw
            }
            _ => DefaultViewAction::Redraw,
        }
    }

    /// Handle one line-oriented command (for `ID_DISPLAY=text` / stdio loops).
    pub fn handle_line(&mut self, raw_line: &str) -> DefaultViewAction {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            return DefaultViewAction::Redraw;
        }
        if trimmed.eq_ignore_ascii_case("quit") || trimmed.eq_ignore_ascii_case("exit") {
            return DefaultViewAction::Quit;
        }
        if let Some(page) = DefaultViewPage::from_token(trimmed) {
            self.select_page(page);
            return DefaultViewAction::Redraw;
        }
        let mut parts = trimmed.split_whitespace();
        match parts.next().map(str::to_ascii_lowercase).as_deref() {
            Some("page") => {
                if let Some(page) = parts.next().and_then(DefaultViewPage::from_token) {
                    self.select_page(page);
                }
            }
            Some("drawer") => {
                self.drawer_open = !self.drawer_open;
            }
            Some("launch") => {
                let app = parts.next().unwrap_or("decks");
                let _ = self.launch_app(app);
            }
            Some("tick") => {
                self.tick_sessions();
            }
            Some("resize") => {
                if let Some(cols) = parts.next().and_then(|s| s.parse::<u16>().ok()) {
                    let rows = parts
                        .next()
                        .and_then(|s| s.parse::<u16>().ok())
                        .unwrap_or(self.rows);
                    self.resize(cols, rows);
                }
            }
            _ => {}
        }
        DefaultViewAction::Redraw
    }

    /// Project a [`WorldSurface`] (including [`WorldSurface::Semantic`]) into the
    /// center Explorer+Graph region, stripping all control/ESC characters.
    pub fn apply_surface(&mut self, surface: &WorldSurface) {
        let projected = surface.text_projection();
        let lines: Vec<String> = projected
            .lines()
            .map(escape_free)
            .filter(|line| !line.is_empty())
            .collect();
        if !lines.is_empty() {
            self.explorer_lines = lines;
        }
    }

    /// Build a canonical [`WorldSurface::Semantic`] representation of all 5 regions.
    #[must_use]
    pub fn to_semantic_surface(&self) -> WorldSurface {
        let region_panel = |title: &str, lines: Vec<String>| -> SemanticNode {
            let children = lines
                .into_iter()
                .map(|line| {
                    SemanticNode::Element(SemanticElement {
                        kind: "text".to_owned(),
                        attrs: BTreeMap::new(),
                        text: Some(escape_free(&line)),
                        children: Vec::new(),
                    })
                })
                .collect();
            SemanticNode::Element(SemanticElement {
                kind: "panel".to_owned(),
                attrs: BTreeMap::from([("title".to_owned(), Value::String(title.to_owned()))]),
                text: None,
                children,
            })
        };

        let stream_lines: Vec<String> = self
            .stream_entries
            .iter()
            .map(|e| format!("[{}] {}: {}", e.kind, e.author, e.body))
            .collect();
        let app_lines: Vec<String> = self
            .sessions
            .iter()
            .map(|s| {
                format!(
                    "{} ({}@{} #{}) restarts={}",
                    s.app_id, s.session_id, s.slot_id, s.counter, s.restart_count
                )
            })
            .collect();

        let status = format!(
            "PAGE: {} bp={} Background ({}) restarts={}",
            self.active_page.id(),
            self.breakpoint().as_str(),
            self.sessions.len(),
            self.restarts
        );

        let root = SemanticNode::Element(SemanticElement {
            kind: "page".to_owned(),
            attrs: BTreeMap::from([(
                "title".to_owned(),
                Value::String("id Default View".to_owned()),
            )]),
            text: None,
            children: vec![
                SemanticNode::Element(SemanticElement {
                    kind: "status-bar".to_owned(),
                    attrs: BTreeMap::from([(
                        "title".to_owned(),
                        Value::String("Status".to_owned()),
                    )]),
                    text: Some(escape_free(&status)),
                    children: Vec::new(),
                }),
                region_panel(REGION_QOTD, vec![self.qotd.clone()]),
                region_panel(REGION_EXPLORE_GRAPH, self.explorer_lines.clone()),
                region_panel(REGION_STREAM, stream_lines),
                region_panel(REGION_DISCOVER, self.discover_lines.clone()),
                region_panel(REGION_APPS, app_lines),
            ],
        });

        let actions = DefaultViewPage::ALL
            .iter()
            .map(|p| SemanticAction {
                id: format!("page_{}", p.shortcut()),
                action: p.shortcut().to_string(),
                label: p.label().to_owned(),
            })
            .collect();

        WorldSurface::Semantic(SemanticSurface {
            version: 1,
            title: "id Default View".to_owned(),
            root,
            actions,
        })
    }

    /// Render strictly escape-free (`0x1B`-free) plain-text output for
    /// `ID_DISPLAY=text` / line-oriented stdio sessions.
    #[must_use]
    pub fn render_text_mode(&self, cols: u16) -> String {
        let bp = TuiBreakpoint::from_cols(cols);
        let mut out = String::with_capacity(512);
        let _ = writeln!(
            out,
            "ID DEFAULT VIEW bp={} cols={} restarts={}",
            bp.as_str(),
            cols,
            self.restarts
        );
        let _ = writeln!(out, "PAGE: {}", self.active_page.id());
        let _ = writeln!(out, "{REGION_QOTD} {}", escape_free(&self.qotd));
        let _ = writeln!(
            out,
            "{REGION_EXPLORE_GRAPH} {}",
            escape_free(
                self.explorer_lines
                    .first()
                    .map_or("Explorer + D5 Polar Graph", String::as_str)
            )
        );
        let _ = writeln!(
            out,
            "{REGION_STREAM} entries={} latest={}",
            self.stream_entries.len(),
            escape_free(self.stream_entries.last().map_or("", |e| e.body.as_str()))
        );
        let _ = writeln!(
            out,
            "{REGION_DISCOVER} {}",
            escape_free(
                self.discover_lines
                    .first()
                    .map_or("Recent + Recommendations + Activity", String::as_str)
            )
        );
        let _ = writeln!(
            out,
            "{REGION_APPS} Background ({}) mode=embed restarts={}",
            self.sessions.len(),
            self.restarts
        );
        out
    }

    /// Render the view according to `ID_DISPLAY` (`auto`, `alternate`, `primary`, `text`),
    /// failing closed on unknown display modes without echoing client input.
    ///
    /// # Errors
    ///
    /// Returns [`DisplayModeError`] when `display_mode` is not one of the four
    /// canonical values.
    pub fn render_display_mode(
        &self,
        display_mode: &str,
        cols: u16,
    ) -> Result<String, DisplayModeError> {
        let mode = TuiDisplayMode::parse(display_mode)?;
        match mode {
            TuiDisplayMode::Text
            | TuiDisplayMode::Primary
            | TuiDisplayMode::Auto
            | TuiDisplayMode::Alternate => Ok(self.render_text_mode(cols)),
        }
    }
}

/// Solved ratatui screen rectangles for the 5 regions at a given viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefaultViewAreas {
    /// Active responsive breakpoint.
    pub breakpoint: Option<TuiBreakpoint>,
    /// Top `[5:QOTD]` banner rect (zero-sized when hidden on SM).
    pub qotd: Rect,
    /// Optional page navigation bar (used on MD/SM).
    pub nav: Rect,
    /// Left `[2:Stream]` rect.
    pub stream: Rect,
    /// Center `[1:Explore+Graph]` rect (strictly widest at XL).
    pub explore_graph: Rect,
    /// Right `[3:Discover]` rect (hidden inside closed drawer at LG).
    pub discover: Rect,
    /// Bottom `[4:Apps/BG]` bar rect.
    pub apps: Rect,
}

/// Compute responsive rectangles for all 5 regions from `area` and `state`.
#[must_use]
pub fn compute_areas(area: Rect, state: &DefaultViewState) -> DefaultViewAreas {
    let bp = TuiBreakpoint::from_cols(area.width);
    let mut result = DefaultViewAreas {
        breakpoint: Some(bp),
        ..DefaultViewAreas::default()
    };

    match bp {
        TuiBreakpoint::Xl => {
            let [qotd, middle, apps] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Fill(1),
                Constraint::Length(3),
            ])
            .areas(area);
            let [stream, explore_graph, discover] = Layout::horizontal([
                Constraint::Percentage(24),
                Constraint::Percentage(52),
                Constraint::Percentage(24),
            ])
            .areas(middle);
            result.qotd = qotd;
            result.stream = stream;
            result.explore_graph = explore_graph;
            result.discover = discover;
            result.apps = apps;
        }
        TuiBreakpoint::Lg => {
            let [qotd, middle, apps] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Fill(1),
                Constraint::Length(3),
            ])
            .areas(area);
            if state.drawer_open {
                let [primary, drawer] =
                    Layout::vertical([Constraint::Percentage(68), Constraint::Fill(1)])
                        .areas(middle);
                let [stream, explore_graph] =
                    Layout::horizontal([Constraint::Percentage(34), Constraint::Fill(1)])
                        .areas(primary);
                result.stream = stream;
                result.explore_graph = explore_graph;
                result.discover = drawer;
            } else {
                let [stream, explore_graph] =
                    Layout::horizontal([Constraint::Percentage(34), Constraint::Fill(1)])
                        .areas(middle);
                result.stream = stream;
                result.explore_graph = explore_graph;
            }
            result.qotd = qotd;
            result.apps = apps;
        }
        TuiBreakpoint::Md => {
            let [qotd, nav, main_slot, apps] = Layout::vertical([
                Constraint::Length(3),
                Constraint::Length(1),
                Constraint::Fill(1),
                Constraint::Length(3),
            ])
            .areas(area);
            result.qotd = qotd;
            result.nav = nav;
            result.apps = apps;
            match state.active_page {
                DefaultViewPage::Stream => result.stream = main_slot,
                DefaultViewPage::Discover => result.discover = main_slot,
                _ => result.explore_graph = main_slot,
            }
        }
        TuiBreakpoint::Sm => {
            let [nav, page_slot] =
                Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
            result.nav = nav;
            match state.active_page {
                DefaultViewPage::ExploreGraph => result.explore_graph = page_slot,
                DefaultViewPage::Stream => result.stream = page_slot,
                DefaultViewPage::Discover => result.discover = page_slot,
                DefaultViewPage::Apps => result.apps = page_slot,
                DefaultViewPage::Qotd => result.qotd = page_slot,
            }
        }
    }

    result
}

pub(crate) fn region_block(title: &str, active: bool) -> Block<'_> {
    let block = Block::bordered().title(title);
    if active {
        block.border_style(Style::new().add_modifier(Modifier::BOLD))
    } else {
        block
    }
}

pub(crate) fn lines_text(lines: &[String]) -> Text<'_> {
    Text::from(
        lines
            .iter()
            .map(|l| Line::raw(escape_free(l)))
            .collect::<Vec<_>>(),
    )
}

// The compact labels are ASCII, so their byte length equals terminal columns.
fn narrow_navigation(cols: u16) -> String {
    const LABELS: [&str; 5] = ["1:Graph", "2:Feed", "3:New", "4:App", "5:Q"];
    let width = usize::from(cols);
    let full = LABELS.join(" ");
    if full.len() <= width {
        return full;
    }
    if width == 0 {
        return String::new();
    }

    // Keep complete shortcuts in priority order and reserve one cell for ….
    let mut line = String::new();
    for label in LABELS {
        let separator = if line.is_empty() { 0 } else { 1 };
        if line.len() + separator + label.len() >= width {
            break;
        }
        if separator != 0 {
            line.push(' ');
        }
        line.push_str(label);
    }
    line.push('…');
    line
}

/// Draw the outer chrome regions (`nav`, `qotd`, `stream`, `discover`) shared
/// by [`draw_default_view`] and the live multiplexer renderer.
pub(crate) fn draw_chrome_regions(
    frame: &mut Frame<'_>,
    areas: DefaultViewAreas,
    state: &DefaultViewState,
) {
    if areas.nav.width > 0 && areas.nav.height > 0 {
        let nav_line = if areas.nav.width < 40 {
            narrow_navigation(areas.nav.width)
        } else {
            format!(
                "{REGION_EXPLORE_GRAPH} {REGION_STREAM} {REGION_DISCOVER} {REGION_APPS} {REGION_QOTD} | PAGE: {} restarts={}",
                state.active_page.id(),
                state.restarts
            )
        };
        frame.render_widget(Paragraph::new(Line::raw(escape_free(&nav_line))), areas.nav);
    }

    if areas.qotd.width > 0 && areas.qotd.height > 0 {
        let qotd_lines = vec![state.qotd.clone()];
        frame.render_widget(
            Paragraph::new(lines_text(&qotd_lines))
                .wrap(Wrap { trim: false })
                .block(region_block(
                    REGION_QOTD,
                    state.active_page == DefaultViewPage::Qotd,
                )),
            areas.qotd,
        );
    }

    if areas.stream.width > 0 && areas.stream.height > 0 {
        let stream_lines: Vec<String> = state
            .stream_entries
            .iter()
            .map(|e| format!("[{}] {}: {}", e.kind, e.author, e.body))
            .collect();
        frame.render_widget(
            Paragraph::new(lines_text(&stream_lines))
                .wrap(Wrap { trim: false })
                .block(region_block(
                    REGION_STREAM,
                    state.active_page == DefaultViewPage::Stream,
                )),
            areas.stream,
        );
    }

    if areas.discover.width > 0 && areas.discover.height > 0 {
        frame.render_widget(
            Paragraph::new(lines_text(&state.discover_lines))
                .wrap(Wrap { trim: false })
                .block(region_block(
                    REGION_DISCOVER,
                    state.active_page == DefaultViewPage::Discover,
                )),
            areas.discover,
        );
    }
}

/// Render the 5-region Default `id` Layout View into a ratatui [`Frame`].
pub fn draw_default_view(frame: &mut Frame<'_>, state: &DefaultViewState) {
    let areas = compute_areas(frame.area(), state);
    draw_chrome_regions(frame, areas, state);

    if areas.explore_graph.width > 0 && areas.explore_graph.height > 0 {
        frame.render_widget(
            Paragraph::new(lines_text(&state.explorer_lines))
                .wrap(Wrap { trim: false })
                .block(region_block(
                    REGION_EXPLORE_GRAPH,
                    state.active_page == DefaultViewPage::ExploreGraph,
                )),
            areas.explore_graph,
        );
    }

    if areas.apps.width > 0 && areas.apps.height > 0 {
        let tabs: Vec<String> = state
            .sessions
            .iter()
            .map(|s| format!("{} ({} #{})", s.app_id, s.session_id, s.counter))
            .collect();
        let line = format!(
            "{} | Background ({}) | restarts={}",
            tabs.join(" | "),
            state.sessions.len(),
            state.restarts
        );
        frame.render_widget(
            Paragraph::new(Line::raw(escape_free(&line))).block(region_block(
                REGION_APPS,
                state.active_page == DefaultViewPage::Apps,
            )),
            areas.apps,
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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

    #[test]
    fn narrow_navigation_renders_all_keys_at_30_and_39_columns() {
        let mut state = DefaultViewState::new();
        for width in [30, 39] {
            let mut term = Terminal::new(TestBackend::new(width, 12)).unwrap();
            for page in DefaultViewPage::ALL {
                state.select_page(page);
                let areas = compute_areas(Rect::new(0, 0, width, 12), &state);
                let main = match page {
                    DefaultViewPage::ExploreGraph => areas.explore_graph,
                    DefaultViewPage::Stream => areas.stream,
                    DefaultViewPage::Discover => areas.discover,
                    DefaultViewPage::Apps => areas.apps,
                    DefaultViewPage::Qotd => areas.qotd,
                };
                assert_eq!(areas.nav, Rect::new(0, 0, width, 1));
                assert_eq!(main, Rect::new(0, 1, width, 11));
                term.draw(|f| draw_default_view(f, &state)).unwrap();
                let screen = buffer_text(&term);
                assert_eq!(
                    screen.lines().next().unwrap().trim_end(),
                    "1:Graph 2:Feed 3:New 4:App 5:Q"
                );
            }
        }
    }

    #[test]
    fn narrow_navigation_drops_whole_labels_before_the_ellipsis() {
        assert_eq!(narrow_navigation(0), "");
        assert_eq!(narrow_navigation(1), "…");
        assert_eq!(narrow_navigation(15), "1:Graph 2:Feed…");
    }

    #[test]
    fn column_breakpoints_classify_xl_lg_md_sm_thresholds() {
        assert_eq!(TuiBreakpoint::from_cols(140), TuiBreakpoint::Xl);
        assert_eq!(TuiBreakpoint::from_cols(120), TuiBreakpoint::Xl);
        assert_eq!(TuiBreakpoint::from_cols(119), TuiBreakpoint::Lg);
        assert_eq!(TuiBreakpoint::from_cols(90), TuiBreakpoint::Lg);
        assert_eq!(TuiBreakpoint::from_cols(89), TuiBreakpoint::Md);
        assert_eq!(TuiBreakpoint::from_cols(60), TuiBreakpoint::Md);
        assert_eq!(TuiBreakpoint::from_cols(59), TuiBreakpoint::Sm);
        assert_eq!(TuiBreakpoint::from_cols(36), TuiBreakpoint::Sm);
    }

    #[test]
    fn keys_1_through_5_switch_pages_with_zero_restarts_and_preserved_sessions() {
        let mut state = DefaultViewState::new();
        let _ = state.launch_app("chess");
        state.tick_sessions();
        let snapshot_before = state.sessions.clone();

        for (ch, expected) in [
            ('1', DefaultViewPage::ExploreGraph),
            ('2', DefaultViewPage::Stream),
            ('3', DefaultViewPage::Discover),
            ('4', DefaultViewPage::Apps),
            ('5', DefaultViewPage::Qotd),
        ] {
            assert_eq!(state.handle_key(&Key::Char(ch)), DefaultViewAction::Redraw);
            assert_eq!(state.active_page, expected);
            let txt = state.render_text_mode(120);
            assert!(txt.contains(&format!("PAGE: {}", expected.id())));
            assert!(txt.contains("restarts=0"));
            assert!(!txt.as_bytes().contains(&0x1b));
        }

        // Breakpoint sweep XL -> LG -> MD -> SM -> XL preserves sessions verbatim.
        for (cols, rows) in [(140, 40), (100, 30), (72, 24), (48, 20), (140, 40)] {
            assert_eq!(
                state.handle_key(&Key::Resize(cols, rows)),
                DefaultViewAction::Redraw
            );
        }
        assert_eq!(state.restarts, 0);
        assert_eq!(state.sessions, snapshot_before);
    }

    #[test]
    fn text_mode_renders_all_five_regions_and_strips_adversarial_esc_bytes() {
        let mut state = DefaultViewState::new();
        state.qotd = "\x1b[31mEvil\x1b[0m quote".to_owned();
        state.stream_entries.push(DefaultStreamEntry {
            id: "st-99".to_owned(),
            kind: "chat".to_owned(),
            author: "mallory".to_owned(),
            body: "\x1b]0;title\x07safe".to_owned(),
        });

        let rendered = state.render_display_mode("text", 120).unwrap();
        assert!(
            !rendered.as_bytes().contains(&0x1b),
            "must emit zero ESC bytes"
        );
        for region in [
            REGION_EXPLORE_GRAPH,
            REGION_STREAM,
            REGION_DISCOVER,
            REGION_APPS,
            REGION_QOTD,
        ] {
            assert!(rendered.contains(region), "missing {region}");
        }
        assert!(rendered.contains("restarts=0"));

        let err = state.render_display_mode("bogus_mode", 120).unwrap_err();
        assert_eq!(err.message, UNKNOWN_DISPLAY_MODE_MSG);
        assert!(!err.to_string().contains("bogus_mode"));
    }

    #[test]
    fn world_surface_semantic_projection_roundtrips_cleanly_without_esc() {
        let mut state = DefaultViewState::new();
        let surface = state.to_semantic_surface();
        assert!(matches!(surface, WorldSurface::Semantic(_)));
        let projection = surface.text_projection();
        assert!(!projection.as_bytes().contains(&0x1b));
        assert!(projection.contains(REGION_EXPLORE_GRAPH));
        assert!(projection.contains(REGION_STREAM));
        assert!(projection.contains(REGION_DISCOVER));
        assert!(projection.contains(REGION_APPS));
        assert!(projection.contains(REGION_QOTD));

        state.apply_surface(&surface);
        assert!(!state.explorer_lines.is_empty());
        assert!(
            state
                .explorer_lines
                .iter()
                .all(|l| !l.as_bytes().contains(&0x1b))
        );
    }

    #[test]
    fn ratatui_xl_layout_shows_all_five_regions_with_widest_center_and_lg_drawer_toggles() {
        let mut state = DefaultViewState::new();
        // XL (140x36): center strictly wider than left & right sidebars
        let xl_areas = compute_areas(Rect::new(0, 0, 140, 36), &state);
        assert_eq!(xl_areas.breakpoint, Some(TuiBreakpoint::Xl));
        assert!(xl_areas.explore_graph.width > xl_areas.stream.width);
        assert!(xl_areas.explore_graph.width > xl_areas.discover.width);
        assert!(xl_areas.qotd.height > 0 && xl_areas.apps.height > 0);

        let mut term = Terminal::new(TestBackend::new(140, 36)).unwrap();
        term.draw(|f| draw_default_view(f, &state)).unwrap();
        let screen = buffer_text(&term);
        for region in [
            REGION_EXPLORE_GRAPH,
            REGION_STREAM,
            REGION_DISCOVER,
            REGION_APPS,
            REGION_QOTD,
        ] {
            assert!(screen.contains(region), "XL frame missing {region}");
        }

        // LG (100x30): discover hidden until drawer opens
        let lg_closed = compute_areas(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(lg_closed.breakpoint, Some(TuiBreakpoint::Lg));
        assert_eq!(lg_closed.discover.width, 0);
        state.handle_key(&Key::Char('d'));
        let lg_open = compute_areas(Rect::new(0, 0, 100, 30), &state);
        assert!(lg_open.discover.width > 0 && lg_open.discover.height > 0);

        // SM (48x20): strictly one active page visible at a time
        for page in DefaultViewPage::ALL {
            state.select_page(page);
            let sm = compute_areas(Rect::new(0, 0, 48, 20), &state);
            assert_eq!(sm.breakpoint, Some(TuiBreakpoint::Sm));
            let visible_count = [sm.explore_graph, sm.stream, sm.discover, sm.apps, sm.qotd]
                .iter()
                .filter(|r| r.width > 0 && r.height > 0)
                .count();
            assert_eq!(
                visible_count, 1,
                "SM page {page:?} must show exactly 1 region"
            );
        }
    }

    #[test]
    fn line_commands_switch_pages_and_quit_cleanly() {
        let mut state = DefaultViewState::new();
        assert_eq!(state.handle_line("2"), DefaultViewAction::Redraw);
        assert_eq!(state.active_page, DefaultViewPage::Stream);
        assert_eq!(state.handle_line("page qotd"), DefaultViewAction::Redraw);
        assert_eq!(state.active_page, DefaultViewPage::Qotd);
        assert_eq!(state.handle_line("launch chess"), DefaultViewAction::Redraw);
        assert_eq!(state.sessions.len(), 2);
        assert_eq!(state.restarts, 0);
        assert_eq!(state.handle_line("quit"), DefaultViewAction::Quit);
    }

    #[test]
    fn page_cycling_breakpoint_predicates_and_display_mode_roundtrip() {
        for (idx, page) in DefaultViewPage::ALL.iter().copied().enumerate() {
            assert_eq!(page.index(), idx);
            assert_eq!(page.next().prev(), page);
            assert_eq!(page.prev().next(), page);
        }
        assert_eq!(DefaultViewPage::Qotd.next(), DefaultViewPage::ExploreGraph);
        assert_eq!(DefaultViewPage::ExploreGraph.prev(), DefaultViewPage::Qotd);

        assert!(TuiBreakpoint::Xl.shows_all_regions());
        assert!(!TuiBreakpoint::Lg.shows_all_regions());
        assert!(TuiBreakpoint::Sm.is_single_page());
        assert!(!TuiBreakpoint::Md.is_single_page());

        for mode in [
            TuiDisplayMode::Auto,
            TuiDisplayMode::Alternate,
            TuiDisplayMode::Primary,
            TuiDisplayMode::Text,
        ] {
            assert_eq!(TuiDisplayMode::parse(mode.as_str()).unwrap(), mode);
            assert_eq!(mode.is_escape_free(), mode == TuiDisplayMode::Text);
        }
    }
}

//! ratatui renderer for the TUI shell's three panels (#12818, #1071).
//!
//! [`draw`] lays out the [`Panels`] the session projects
//! ([`crate::present::project`]) and the input line into one terminal
//! frame:
//!
//! ```text
//! ┌ Rooms ──┐┌ Document ─────────────┐
//! │ room/…  ││ view text             │
//! │         │└───────────────────────┘
//! │         │┌ Chat ─────────────────┐
//! │         ││ [6] ann: hello        │
//! └─────────┘└───────────────────────┘
//! ┌ Say ─────────────────────────────┐
//! │ > typed text▏                    │
//! └──────────────────────────────────┘
//! ```
//!
//! The renderer adds layout only, never content: every line it draws
//! is a projected line or the user's own input, both escape-free. The
//! document wraps; the chat shows its newest lines, so a long room
//! keeps the latest message in view. Drawing is backend-agnostic, so
//! the same function renders to a real terminal and to ratatui's test
//! backend.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Paragraph, Wrap};
use unicode_segmentation::UnicodeSegmentation;

use crate::present::{Panels, escape_free};

/// Title of the room/object selector panel.
pub const SELECTOR_TITLE: &str = " Rooms ";
/// Title of the room/document panel.
pub const DOCUMENT_TITLE: &str = " Document ";
/// Title of the chatroom panel.
pub const CHAT_TITLE: &str = " Chat ";
/// Title of the input line.
pub const INPUT_TITLE: &str = " Say ";
/// Prompt drawn before the user's input.
pub const PROMPT: &str = "> ";

/// Which panel or interactive form field has keyboard focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// The room/object selector.
    Selector,
    /// The room/document.
    Document,
    /// One field in the currently presented multi-field form.
    FormField(usize),
    /// The chatroom and its input line.
    #[default]
    Chat,
}

impl Focus {
    /// Whether focus is currently inside a form field.
    #[must_use]
    pub const fn is_form_field(self) -> bool {
        matches!(self, Self::FormField(_))
    }

    /// Zero-based index of the focused form field, if any.
    #[must_use]
    pub const fn form_field_index(self) -> Option<usize> {
        match self {
            Self::FormField(index) => Some(index),
            _ => None,
        }
    }

    /// Whether focus belongs to the document panel (either body or form field).
    #[must_use]
    pub const fn is_document_panel(self) -> bool {
        matches!(self, Self::Document | Self::FormField(_))
    }
}

/// What the user is typing, and where focus is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prompt {
    /// The text typed so far.
    pub text: String,
    /// The focused panel or form field, drawn with a visible focus marker.
    pub focus: Focus,
    /// A one-line status shown in the input line's title, such as a
    /// refused session or a reconnect in progress.
    pub status: Option<String>,
}

impl Prompt {
    /// Whether the draft input buffer is currently empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Whether a one-line status banner is currently set on the prompt.
    #[must_use]
    pub const fn has_status(&self) -> bool {
        self.status.is_some()
    }
}

/// The screen areas of one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Areas {
    /// Room/object selector.
    pub selector: Rect,
    /// Room/document.
    pub document: Rect,
    /// Chatroom.
    pub chat: Rect,
    /// Input line.
    pub input: Rect,
}

/// Split a frame area into the three panels and the input line.
#[must_use]
pub fn areas(area: Rect) -> Areas {
    let [body, input] = Layout::vertical([Constraint::Fill(1), Constraint::Length(3)]).areas(area);
    let [selector, right] =
        Layout::horizontal([Constraint::Percentage(25), Constraint::Fill(1)]).areas(body);
    let [document, chat] =
        Layout::vertical([Constraint::Percentage(60), Constraint::Fill(1)]).areas(right);
    Areas {
        selector,
        document,
        chat,
        input,
    }
}

/// ASCII fallback border set (`+-|`) for non-UTF-8 terminals.
pub const ASCII_BORDERS: border::Set<'static> = border::Set {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    vertical_left: "|",
    vertical_right: "|",
    horizontal_top: "-",
    horizontal_bottom: "-",
};

/// Select the DOS-style double-line Unicode border set when `unicode` is
/// enabled, or the pure ASCII `+-|` fallback otherwise.
#[must_use]
pub const fn border_set(unicode: bool) -> border::Set<'static> {
    if unicode {
        border::DOUBLE
    } else {
        ASCII_BORDERS
    }
}

/// Resolve which interactive panel contains `(col, row)` in `area`, if any.
#[must_use]
pub fn panel_at(area: Rect, focus: Focus, col: u16, row: u16) -> Option<Focus> {
    let panels = focused_areas(area, focus);
    let contains = |r: Rect| {
        r.width > 0
            && r.height > 0
            && col >= r.x
            && col < r.x.saturating_add(r.width)
            && row >= r.y
            && row < r.y.saturating_add(r.height)
    };
    if contains(panels.selector) {
        Some(Focus::Selector)
    } else if contains(panels.document) {
        Some(Focus::Document)
    } else if contains(panels.chat) || contains(panels.input) {
        Some(Focus::Chat)
    } else {
        None
    }
}

fn block(title: &str, focused: bool, unicode: bool) -> Block<'_> {
    let block = Block::bordered()
        .border_set(border_set(unicode))
        .title(title);
    if focused {
        block.border_style(Style::new().add_modifier(Modifier::BOLD))
    } else {
        block
    }
}

fn text(lines: &[String]) -> Text<'_> {
    Text::from(
        lines
            .iter()
            .map(|line| Line::raw(line.as_str()))
            .collect::<Vec<_>>(),
    )
}

/// Render the active form field with a terminal-visible focus marker.
fn document_text<'a>(lines: &'a [String], focus: Focus, field_count: usize) -> Text<'a> {
    let focused_line = match focus {
        Focus::FormField(index) if index < field_count => Some(index + 1),
        _ => None,
    };
    Text::from(
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                if focused_line == Some(index) {
                    Line::styled(
                        line.as_str(),
                        Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED),
                    )
                } else {
                    Line::raw(line.as_str())
                }
            })
            .collect::<Vec<_>>(),
    )
}

/// Keep the end of a long draft visible without splitting grapheme
/// clusters, including wide characters and combining marks.
fn draft_suffix(value: &str, cells: u16) -> &str {
    let line = Line::raw(value);
    let mut excess = line.width().saturating_sub(usize::from(cells));
    let mut start = 0;
    for grapheme in line.styled_graphemes(Style::default()) {
        if excess == 0 {
            break;
        }
        excess = excess.saturating_sub(Span::raw(grapheme.symbol).width());
        start += grapheme.symbol.len();
    }
    &value[start..]
}

/// Minimum viewport width before switching to compact single-panel mode.
pub const COMPACT_MIN_WIDTH: u16 = 56;
/// Minimum viewport height before switching to compact single-panel mode.
pub const COMPACT_MIN_HEIGHT: u16 = 12;

/// Whether `area` is narrow or short enough to use compact single-panel mode.
#[must_use]
pub const fn is_compact_viewport(area: Rect) -> bool {
    area.width < COMPACT_MIN_WIDTH || area.height < COMPACT_MIN_HEIGHT
}

fn focused_areas(area: Rect, focus: Focus) -> Areas {
    let mut panels = areas(area);
    if is_compact_viewport(area) {
        let body = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(3));
        panels.selector = Rect::default();
        panels.document = Rect::default();
        panels.chat = Rect::default();
        match focus {
            Focus::Selector => panels.selector = body,
            Focus::Document | Focus::FormField(_) => panels.document = body,
            Focus::Chat => panels.chat = body,
        }
    }
    panels
}

const fn help(focus: Focus, width: u16, unicode: bool) -> &'static str {
    if !unicode {
        return match (focus, width) {
            (_, 0..=15) => " Tab ",
            (_, 16..=28) => " Tab | Esc ",
            (Focus::Selector, 29..=49) => " ^v Move | Enter Next | Tab ",
            (Focus::Selector, _) => " ^v Move | Enter Next | Ctrl-R First | Tab | Esc ",
            (Focus::Document, 29..=49) => " Keys to world | Tab | Esc ",
            (Focus::Document, _) => " Keys to world | s Sort | / Filter | Tab | Esc ",
            (Focus::FormField(_), _) => " Tab Next | Shift-Tab Previous | Tab to answer ",
            (Focus::Chat, 29..=49) => " ^v History | Enter Send | Tab ",
            (Focus::Chat, _) => " ^v Chat history | Enter Send | Tab | Esc ",
        };
    }
    match (focus, width) {
        (_, 0..=15) => " Tab ",
        (_, 16..=28) => " Tab · Esc ",
        (Focus::Selector, 29..=49) => " ↑↓ Move · Enter Next · Tab ",
        (Focus::Selector, _) => " ↑↓ Move · Enter Next · Ctrl-R First · Tab · Esc ",
        (Focus::Document, 29..=49) => " Keys to world · Tab · Esc ",
        (Focus::Document, _) => " Keys to world · s Sort · / Filter · Tab · Esc ",
        (Focus::FormField(_), _) => " Tab Next · Shift-Tab Previous · Tab to answer ",
        (Focus::Chat, 29..=49) => " ↑↓ History · Enter Send · Tab ",
        (Focus::Chat, _) => " ↑↓ Chat history · Enter Send · Tab · Esc ",
    }
}

/// Chat content dimensions, using its own compact layout even while
/// another panel temporarily has focus.
pub(crate) fn chat_dimensions(area: Rect) -> (u16, usize) {
    let chat = focused_areas(area, Focus::Chat).chat;
    (
        chat.width.saturating_sub(2),
        usize::from(chat.height.saturating_sub(2)),
    )
}

/// Wrap one projected line by cells, never through a grapheme. A glyph
/// wider than the entire viewport uses one replacement cell until resize.
pub(crate) fn wrap_chat_line(line: &str, cells: u16) -> Vec<&str> {
    if cells == 0 {
        return Vec::new();
    }
    let cells = usize::from(cells);
    if Span::raw(line).width() <= cells {
        return vec![line];
    }
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (index, cluster) in line.grapheme_indices(true) {
        let width = Span::raw(cluster).width();
        if width > cells {
            if start < index {
                rows.push(&line[start..index]);
            }
            rows.push("\u{FFFD}");
            start = index + cluster.len();
            used = 0;
        } else {
            if used + width > cells {
                rows.push(&line[start..index]);
                start = index;
                used = 0;
            }
            used += width;
        }
    }
    if start < line.len() {
        rows.push(&line[start..]);
    }
    rows
}

/// Work from the live tail and stop once enough physical rows are found
/// for the visible slice and requested scrollback.
fn chat_window(lines: &[String], cells: u16, height: usize, offset: usize) -> Vec<Line<'_>> {
    if height == 0 || cells == 0 {
        return Vec::new();
    }
    let needed = offset.saturating_add(height);
    let mut tail = Vec::new();
    for line in lines.iter().rev() {
        tail.extend(wrap_chat_line(line, cells).into_iter().rev());
        if tail.len() >= needed {
            break;
        }
    }
    let offset = offset.min(tail.len().saturating_sub(height));
    tail.iter()
        .skip(offset)
        .take(height)
        .rev()
        .map(|text| Line::raw(*text))
        .collect()
}

/// Draw the panels and the input line into `frame`, and place the
/// cursor after the typed text.
pub fn draw(frame: &mut Frame<'_>, panels: &Panels, prompt: &Prompt) {
    draw_with_options(frame, panels, prompt, 0, true);
}

#[allow(dead_code)]
pub(crate) fn draw_with_chat_offset(
    frame: &mut Frame<'_>,
    panels: &Panels,
    prompt: &Prompt,
    chat_offset: usize,
) {
    draw_with_options(frame, panels, prompt, chat_offset, true);
}

pub(crate) fn draw_with_options(
    frame: &mut Frame<'_>,
    panels: &Panels,
    prompt: &Prompt,
    chat_offset: usize,
    unicode: bool,
) {
    let areas = focused_areas(frame.area(), prompt.focus);

    frame.render_widget(
        Paragraph::new(text(&panels.selector))
            .block(block(SELECTOR_TITLE, prompt.focus == Focus::Selector, unicode)),
        areas.selector,
    );
    frame.render_widget(
        Paragraph::new(document_text(
            &panels.document,
            prompt.focus,
            panels.form_field_count,
        ))
        .wrap(Wrap { trim: false })
        .block(block(
            DOCUMENT_TITLE,
            matches!(prompt.focus, Focus::Document | Focus::FormField(_)),
            unicode,
        )),
        areas.document,
    );
    let chat_rows = usize::from(areas.chat.height.saturating_sub(2));
    frame.render_widget(
        Paragraph::new(Text::from(chat_window(
            &panels.chat,
            areas.chat.width.saturating_sub(2),
            chat_rows,
            chat_offset,
        )))
        .block(block(CHAT_TITLE, prompt.focus == Focus::Chat, unicode)),
        areas.chat,
    );

    let sep = if unicode { "·" } else { "|" };
    let title = prompt.status.as_ref().map_or_else(
        || INPUT_TITLE.to_owned(),
        |status| format!("{INPUT_TITLE}{sep} {} ", escape_free(status)),
    );
    let input = block(&title, prompt.focus == Focus::Chat, unicode)
        .title_bottom(help(prompt.focus, areas.input.width, unicode));
    let inside = input.inner(areas.input);
    frame.render_widget(input, areas.input);
    if inside.is_empty() {
        return;
    }
    let draft = escape_free(&prompt.text);
    let prefix = if inside.width >= 4 { PROMPT } else { "" };
    let prefix_width = u16::try_from(Span::raw(prefix).width()).unwrap_or(0);
    let budget = inside.width.saturating_sub(1 + prefix_width);
    let typed = Line::raw(format!("{prefix}{}", draft_suffix(&draft, budget)));
    let width = u16::try_from(typed.width()).unwrap_or(u16::MAX);
    frame.render_widget(typed, inside);
    if prompt.focus == Focus::Chat {
        frame.set_cursor_position(Position::new(
            inside.x.saturating_add(width).min(inside.right() - 1),
            inside.y,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_and_prompt_helpers_classify_state() {
        assert!(!Focus::Chat.is_form_field());
        assert_eq!(Focus::Chat.form_field_index(), None);
        assert!(Focus::Document.is_document_panel());
        assert!(Focus::FormField(2).is_form_field());
        assert_eq!(Focus::FormField(2).form_field_index(), Some(2));
        assert!(Focus::FormField(2).is_document_panel());

        let prompt = Prompt::default();
        assert!(prompt.is_empty());
        assert!(!prompt.has_status());
    }

    #[test]
    fn compact_viewport_collapses_unfocused_panels() {
        let wide = Rect::new(0, 0, 80, 24);
        assert!(!is_compact_viewport(wide));
        let wide_areas = focused_areas(wide, Focus::Chat);
        assert!(wide_areas.selector.width > 0);
        assert!(wide_areas.document.width > 0);
        assert!(wide_areas.chat.width > 0);

        let compact = Rect::new(0, 0, 40, 10);
        assert!(is_compact_viewport(compact));
        let compact_areas = focused_areas(compact, Focus::Document);
        assert_eq!(compact_areas.selector, Rect::default());
        assert_eq!(compact_areas.chat, Rect::default());
        assert_eq!(compact_areas.document.width, 40);
        assert_eq!(compact_areas.document.height, 7);
    }

    #[test]
    fn wrap_chat_line_and_draft_suffix_respect_cell_widths() {
        assert!(wrap_chat_line("hello", 0).is_empty());
        assert_eq!(wrap_chat_line("hello", 10), vec!["hello"]);
        assert_eq!(wrap_chat_line("abcdef", 2), vec!["ab", "cd", "ef"]);
        assert_eq!(draft_suffix("abcdef", 3), "def");
        assert_eq!(draft_suffix("hi", 5), "hi");
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn draw_switches_between_dos_double_unicode_and_ascii_borders() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let panels = Panels {
            selector: vec!["room/a".to_owned()],
            document: vec!["hello".to_owned()],
            chat: vec!["[1] host: hi".to_owned()],
            form_field_count: 0,
        };
        let prompt = Prompt::default();

        let mut unicode_term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        unicode_term
            .draw(|f| draw_with_options(f, &panels, &prompt, 0, true))
            .unwrap();
        assert_eq!(unicode_term.backend().buffer().cell((0, 0)).unwrap().symbol(), "╔");

        let mut ascii_term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        ascii_term
            .draw(|f| draw_with_options(f, &panels, &prompt, 0, false))
            .unwrap();
        assert_eq!(ascii_term.backend().buffer().cell((0, 0)).unwrap().symbol(), "+");
        assert_eq!(ascii_term.backend().buffer().cell((0, 1)).unwrap().symbol(), "|");
    }

    #[test]
    fn panel_at_maps_coordinates_to_expected_panels() {
        let area = Rect::new(0, 0, 80, 24);
        assert_eq!(panel_at(area, Focus::Chat, 2, 2), Some(Focus::Selector));
        assert_eq!(panel_at(area, Focus::Chat, 40, 2), Some(Focus::Document));
        assert_eq!(panel_at(area, Focus::Chat, 40, 18), Some(Focus::Chat));
        assert_eq!(panel_at(area, Focus::Chat, 40, 22), Some(Focus::Chat));
    }
}

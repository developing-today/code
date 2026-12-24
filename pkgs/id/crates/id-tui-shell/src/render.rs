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

fn block(title: &str, focused: bool) -> Block<'_> {
    let block = Block::bordered().title(title);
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

fn focused_areas(area: Rect, focus: Focus) -> Areas {
    let mut panels = areas(area);
    if area.width < 56 || area.height < 12 {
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

fn help(focus: Focus, width: u16) -> &'static str {
    match (focus, width) {
        (_, 0..=15) => " Tab ",
        (_, 16..=28) => " Tab · Esc ",
        (Focus::Selector, 29..=49) => " ↑↓ Move · Enter Next · Tab ",
        (Focus::Selector, _) => " ↑↓ Move · Enter Next · Ctrl-R First · Tab · Esc ",
        (Focus::Document, _) => " Keys to world · Tab · Esc ",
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
    draw_with_chat_offset(frame, panels, prompt, 0);
}

pub(crate) fn draw_with_chat_offset(
    frame: &mut Frame<'_>,
    panels: &Panels,
    prompt: &Prompt,
    chat_offset: usize,
) {
    let areas = focused_areas(frame.area(), prompt.focus);

    frame.render_widget(
        Paragraph::new(text(&panels.selector))
            .block(block(SELECTOR_TITLE, prompt.focus == Focus::Selector)),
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
        .block(block(CHAT_TITLE, prompt.focus == Focus::Chat)),
        areas.chat,
    );

    let title = prompt.status.as_ref().map_or_else(
        || INPUT_TITLE.to_owned(),
        |status| format!("{INPUT_TITLE}· {} ", escape_free(status)),
    );
    let input = block(&title, prompt.focus == Focus::Chat)
        .title_bottom(help(prompt.focus, areas.input.width));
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

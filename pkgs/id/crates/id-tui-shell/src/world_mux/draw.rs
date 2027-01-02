//! Default View drawing for the mux: the 5-region frame, the explorer
//! sidebar, the workspace tree and single panes (F11.10 split).

use super::*;
use crate::default_view::{
    REGION_APPS, REGION_EXPLORE_GRAPH, draw_chrome_regions, lines_text, region_block,
};
use id_core::world_presentation::{ScreenSurface, StyleToken};
use ratatui::Frame;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

/// Render the 5-region Default View with live concurrent `WorldHub` WASM panes
/// inside `[1:Explore+Graph]` and live `[FG]`/`[BG]` tabs inside `[4:Apps/BG]`.
pub fn draw_default_view_with_mux(
    frame: &mut Frame<'_>,
    state: &DefaultViewState,
    mux: &WorldPaneMux,
) {
    let areas = compute_areas(frame.area(), state);
    draw_chrome_regions(frame, areas, state);
    draw_explore_mux_region(frame, areas.explore_graph, state, mux);
    draw_apps_strip_with_mux(frame, areas.apps, state, mux);
}

pub(super) fn draw_explore_mux_region(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &DefaultViewState,
    mux: &WorldPaneMux,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let outer = region_block(
        REGION_EXPLORE_GRAPH,
        state.active_page == DefaultViewPage::ExploreGraph,
    );
    let inner = outer.inner(area);
    frame.render_widget(outer, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let (sidebar, workspace_rect) = explorer_regions(inner, mux.is_explorer_open());
    if let Some(sidebar) = sidebar {
        draw_explorer_sidebar(frame, sidebar, mux);
    }
    if workspace_rect.width == 0 || workspace_rect.height == 0 {
        return;
    }
    if mux.session_count() == 0 && collect_slots(mux.workspace_tree()).len() <= 1 {
        frame.render_widget(
            Paragraph::new(lines_text(&state.explorer_lines)).wrap(Wrap { trim: false }),
            workspace_rect,
        );
    } else {
        draw_workspace_tree(frame, workspace_rect, mux);
    }
}

/// Draw the three-pane layout (#26048): tree | list | detail at wide
/// widths, collapsing to the focused pane alone when narrow. The focused
/// pane's border is highlighted via `region_block`.
pub fn draw_three_pane(
    frame: &mut Frame<'_>,
    area: Rect,
    focus: ThreePaneFocus,
    lines: [&[String]; 3],
) {
    let panes = [
        ThreePaneFocus::Tree,
        ThreePaneFocus::List,
        ThreePaneFocus::Detail,
    ];
    for (pane, region) in panes.into_iter().zip(three_pane_regions(area, focus)) {
        let Some(region) = region else { continue };
        frame.render_widget(
            Paragraph::new(lines_text(lines[pane.index()]))
                .wrap(Wrap { trim: false })
                .block(region_block(pane.title(), pane == focus)),
            region,
        );
    }
}

pub(super) fn draw_explorer_sidebar(frame: &mut Frame<'_>, area: Rect, mux: &WorldPaneMux) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lines: Vec<String> = if mux.catalog().is_empty() {
        vec!["(no apps)".to_owned()]
    } else {
        mux.catalog()
            .entries()
            .iter()
            .enumerate()
            .map(|(idx, e)| {
                let mark = if idx == mux.explorer_selected() {
                    '>'
                } else {
                    ' '
                };
                let purity = if e.is_pure && caps_are_pure(&e.requested_caps) {
                    'P'
                } else {
                    'I'
                };
                format!("{mark} [{purity}] {}", escape_free(&e.app_id))
            })
            .collect()
    };
    let visible_rows = usize::from(area.height.saturating_sub(2)).max(1);
    let scroll_y = u16::try_from(
        mux.explorer_selected()
            .saturating_add(1)
            .saturating_sub(visible_rows),
    )
    .unwrap_or(u16::MAX);
    let title = format!(" Explorer ({}) ", mux.catalog().len());
    frame.render_widget(
        Paragraph::new(lines_text(&lines))
            .scroll((scroll_y, 0))
            .block(region_block(&title, false)),
        area,
    );
}

pub(super) fn draw_workspace_tree(frame: &mut Frame<'_>, workspace_rect: Rect, mux: &WorldPaneMux) {
    for slot in mux.solve_workspace(workspace_rect) {
        if !slot.active || slot.rect.width == 0 || slot.rect.height == 0 {
            continue;
        }
        let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
            u16::try_from(slot.rect.x),
            u16::try_from(slot.rect.y),
            u16::try_from(slot.rect.width),
            u16::try_from(slot.rect.height),
        ) else {
            continue;
        };
        let pane_rect = Rect::new(x, y, w, h).intersection(workspace_rect);
        if pane_rect.width > 0 && pane_rect.height > 0 {
            draw_single_pane(frame, pane_rect, &slot, mux);
        }
    }
}

pub(super) fn draw_single_pane(
    frame: &mut Frame<'_>,
    pane_rect: Rect,
    slot: &ResolvedSlot,
    mux: &WorldPaneMux,
) {
    let session = mux.session(&slot.session_id);
    let focused = mux.focused_slot_id() == Some(slot.slot_id.as_str());
    let input_active = session
        .is_some_and(|s| *mux.input_target() == InputTarget::ChildPane(s.session_id.clone()));
    let badge = pane_title_badge(focused, input_active);
    let title = session.map_or_else(
        || format!(" (empty) [{}]{badge} ", escape_free(&slot.slot_id)),
        |s| {
            format!(
                " {} [{}:{}]{badge} ",
                escape_free(&s.app_id),
                escape_free(&slot.slot_id),
                escape_free(&s.session_id)
            )
        },
    );
    let block = region_block(&title, focused || input_active);
    let inner = block.inner(pane_rect);
    frame.render_widget(block, pane_rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if let Some(session) = session {
        if let Some(WorldSurface::Screen(screen)) = &session.last_surface {
            render_screen_surface(frame, inner, screen);
        } else {
            frame.render_widget(
                Paragraph::new(lines_text(&session.last_lines)).wrap(Wrap { trim: false }),
                inner,
            );
        }
    } else {
        let hint = vec!["Empty slot: press Enter or 'l' to launch".to_owned()];
        frame.render_widget(
            Paragraph::new(lines_text(&hint)).wrap(Wrap { trim: false }),
            inner,
        );
    }
}

/// Render a [`ScreenSurface`] cell-by-cell into `frame` inside `inner`.
///
/// Honors `StyleToken` overrides, wide-glyph continuations (`columns == 0`),
/// and `escape_free` symbol sanitization without panicking on tiny rects.
pub fn render_screen_surface(frame: &mut Frame<'_>, inner: Rect, screen: &ScreenSurface) {
    let Some(needed) = usize::from(screen.width).checked_mul(usize::from(screen.height)) else {
        return;
    };
    if inner.width == 0 || inner.height == 0 || needed == 0 || screen.cells.len() < needed {
        return;
    }
    let fitted = screen.fit(usize::from(inner.width), usize::from(inner.height));
    let buf = frame.buffer_mut();
    let (fw, fh) = (usize::from(fitted.width), usize::from(fitted.height));

    for row in 0..fh {
        let Some(dst_y) = u16::try_from(row).ok().and_then(|r| inner.y.checked_add(r)) else {
            break;
        };
        for col in 0..fw {
            let Some(cell) = fitted.cells.get(row * fw + col) else {
                continue;
            };
            if cell.columns == 0 {
                continue;
            }
            let Some(dst_x) = u16::try_from(col).ok().and_then(|c| inner.x.checked_add(c)) else {
                break;
            };
            let Some(dst) = buf.cell_mut((dst_x, dst_y)) else {
                continue;
            };
            let (fg_idx, bold) = cell
                .token
                .map_or((cell.fg, cell.bold), StyleToken::ansi_style);
            let fg = palette_index_to_color(fg_idx);
            let bg = palette_index_to_color(cell.bg);
            let mut style = Style::new().fg(fg).bg(bg);
            if bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            if cell.italic {
                style = style.add_modifier(Modifier::ITALIC);
            }
            if cell.strike {
                style = style.add_modifier(Modifier::CROSSED_OUT);
            }
            if cell.dim || cell.opacity.is_some_and(|op| op < 70) {
                style = style.add_modifier(Modifier::DIM);
            }
            let safe = escape_free(&cell.symbol);
            dst.set_symbol(if safe.is_empty() { " " } else { safe.as_str() })
                .set_style(style);
        }
    }
}

pub(super) fn draw_apps_strip_with_mux(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &DefaultViewState,
    mux: &WorldPaneMux,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let mut bg_count: usize = 0;
    let chips: Vec<String> = mux
        .session_order()
        .iter()
        .filter_map(|sid| mux.session(sid))
        .map(|s| {
            if matches!(
                s.status,
                SessionStatus::Background | SessionStatus::Detached
            ) {
                bg_count += 1;
            }
            format!(
                "[{}] {} ({} #{} r={})",
                status_tag(s.status),
                escape_free(&s.app_id),
                escape_free(&s.session_id),
                s.tick_count,
                s.restart_count
            )
        })
        .collect();
    let mut line = format!(
        "Background ({bg_count}) total={} restarts={}",
        mux.session_count(),
        mux.restarts()
    );
    if !chips.is_empty() {
        let _ = write!(line, " | {}", chips.join(" | "));
    }
    frame.render_widget(
        Paragraph::new(Line::raw(escape_free(&line))).block(region_block(
            REGION_APPS,
            state.active_page == DefaultViewPage::Apps,
        )),
        area,
    );
}

/// Format the focus/input badge suffix for a workspace pane title.
///
/// Active child-pane input takes precedence over passive focus.
#[must_use]
pub fn pane_title_badge(focused: bool, input_active: bool) -> &'static str {
    if input_active {
        " [INPUT]"
    } else if focused {
        " *"
    } else {
        ""
    }
}

/// Map a `ScreenSurface` xterm-256 palette index to a Ratatui [`Color`].
///
/// Index `0` maps to [`Color::Reset`] so default terminal backgrounds remain transparent.
#[must_use]
pub fn palette_index_to_color(index: u8) -> Color {
    if index == 0 {
        Color::Reset
    } else {
        Color::Indexed(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_title_badge_prioritizes_input_over_focus() {
        assert_eq!(pane_title_badge(false, false), "");
        assert_eq!(pane_title_badge(true, false), " *");
        assert_eq!(pane_title_badge(false, true), " [INPUT]");
        assert_eq!(pane_title_badge(true, true), " [INPUT]");
    }

    #[test]
    fn palette_index_to_color_maps_zero_to_reset_and_nonzero_to_indexed() {
        assert_eq!(palette_index_to_color(0), Color::Reset);
        assert_eq!(palette_index_to_color(1), Color::Indexed(1));
        assert_eq!(palette_index_to_color(196), Color::Indexed(196));
        assert_eq!(palette_index_to_color(255), Color::Indexed(255));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn render_screen_surface_applies_italic_strike_dim_and_low_opacity() {
        use id_core::world_presentation::ScreenCell;
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let screen = ScreenSurface {
            version: 1,
            width: 2,
            height: 1,
            cells: vec![
                ScreenCell {
                    symbol: "A".to_owned(),
                    fg: 15,
                    bg: 0,
                    bold: true,
                    italic: true,
                    strike: true,
                    dim: false,
                    opacity: Some(50),
                    columns: 1,
                    token: None,
                },
                ScreenCell {
                    symbol: "B".to_owned(),
                    fg: 15,
                    bg: 0,
                    bold: false,
                    italic: false,
                    strike: false,
                    dim: true,
                    opacity: None,
                    columns: 1,
                    token: None,
                },
            ],
        };
        let backend = TestBackend::new(2, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render_screen_surface(frame, Rect::new(0, 0, 2, 1), &screen))
            .unwrap();
        let buf = terminal.backend().buffer();
        let c0 = buf.cell((0, 0)).unwrap();
        assert!(c0.modifier.contains(Modifier::BOLD));
        assert!(c0.modifier.contains(Modifier::ITALIC));
        assert!(c0.modifier.contains(Modifier::CROSSED_OUT));
        assert!(c0.modifier.contains(Modifier::DIM));

        let c1 = buf.cell((1, 0)).unwrap();
        assert!(!c1.modifier.contains(Modifier::ITALIC));
        assert!(c1.modifier.contains(Modifier::DIM));
    }
}

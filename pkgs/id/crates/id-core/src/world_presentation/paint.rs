//! Screen rendering and primary-mode painting helpers for [`ScreenSurface`],
//! split out of `world_presentation.rs` for the F11.10 module-size guard
//! (#1411, #28009). Moved verbatim; inherent [`ScreenSurface`] methods stay
//! exported identically and [`LogicalCell`] is re-imported for sibling tests.

use std::fmt::Write as _;

use super::*;

/// One grapheme-addressed cell of a screen's logical grid: the unit the
/// primary-mode painter contract (`Term.paint_primary`, #14861) diffs and
/// paints. A wide glyph appears once, at its head cell; the stored
/// continuation cell is presentation detail, not a logical cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LogicalCell {
    pub(super) symbol: String,
    pub(super) fg: u8,
    pub(super) bg: u8,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) strike: bool,
    pub(super) dim: bool,
    pub(super) opacity: Option<u8>,
}

impl Default for LogicalCell {
    fn default() -> Self {
        Self {
            symbol: " ".to_owned(),
            fg: 0,
            bg: 0,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
        }
    }
}

/// Resolved terminal SGR style attributes used for run-coalescing and
/// escape emission. Opacity values below 70% degrade to SGR 2 (dim).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AnsiStyle {
    fg: u8,
    bg: u8,
    bold: bool,
    dim: bool,
    italic: bool,
    strike: bool,
}

impl AnsiStyle {
    const fn from_parts(
        fg: u8,
        bg: u8,
        bold: bool,
        italic: bool,
        strike: bool,
        dim: bool,
        opacity: Option<u8>,
    ) -> Self {
        let effective_dim = match opacity {
            Some(op) if op < 70 => true,
            _ => dim,
        };
        Self {
            fg,
            bg,
            bold,
            dim: effective_dim,
            italic,
            strike,
        }
    }

    const fn from_cell(cell: &ScreenCell) -> Self {
        Self::from_parts(
            cell.fg,
            cell.bg,
            cell.bold,
            cell.italic,
            cell.strike,
            cell.dim,
            cell.opacity,
        )
    }

    const fn from_logical(cell: &LogicalCell) -> Self {
        Self::from_parts(
            cell.fg,
            cell.bg,
            cell.bold,
            cell.italic,
            cell.strike,
            cell.dim,
            cell.opacity,
        )
    }

    const fn is_default(self) -> bool {
        self.fg == 0 && self.bg == 0 && !self.bold && !self.dim && !self.italic && !self.strike
    }
}

/// The byte string that paints `next` over `previous` in primary mode,
/// mirroring `Term.paint_primary` in
/// `pkgs/id/examples/roc-world/Term.roc` exactly: the union grid is
/// blank-padded, changed cells fold into maximal same-style runs per
/// row, each run is cursor-addressed and either erase-in-line (a run of
/// default-styled spaces reaching the frame's last column) or a reset
/// plus per-attribute SGR sequences plus the run text, and a non-empty
/// paint ends with one reset. Identical frames paint as the empty
/// string. Both implementations are pinned to the shared fixtures in
/// `pkgs/id/test-data/paint-primary-fixtures.json`.
fn paint_primary_logical(previous: &[Vec<LogicalCell>], next: &[Vec<LogicalCell>]) -> String {
    fn logical_width(grid: &[Vec<LogicalCell>]) -> usize {
        grid.iter().map(Vec::len).max().unwrap_or(0)
    }
    let blank = LogicalCell::default();
    let height = previous.len().max(next.len());
    let union_width = logical_width(previous).max(logical_width(next));
    let next_width = logical_width(next);
    let mut output = String::new();
    let mut run: Vec<&LogicalCell> = Vec::new();
    let mut run_start = (0usize, 0usize);
    for y in 0..height {
        for x in 0..union_width {
            let before = previous.get(y).and_then(|row| row.get(x)).unwrap_or(&blank);
            let after = next.get(y).and_then(|row| row.get(x)).unwrap_or(&blank);
            if before == after {
                continue;
            }
            let extends = run.first().is_some_and(|first| {
                run_start.0 == y
                    && run_start.1 + run.len() == x
                    && AnsiStyle::from_logical(first) == AnsiStyle::from_logical(after)
            });
            if !extends {
                emit_primary_run(&mut output, &run, run_start, next_width);
                run.clear();
                run_start = (y, x);
            }
            run.push(after);
        }
    }
    emit_primary_run(&mut output, &run, run_start, next_width);
    if !output.is_empty() {
        output.push_str("\x1b[0m");
    }
    output
}

/// Append one run of a primary-mode paint: its cursor address, then
/// either erase-in-line or the reset/SGR/text form. Mirrors
/// `Term.emit_run`.
fn emit_primary_run(
    output: &mut String,
    run: &[&LogicalCell],
    (y, x): (usize, usize),
    next_width: usize,
) {
    let Some(first) = run.first() else {
        return;
    };
    let _ = write!(output, "\x1b[{};{}H", y + 1, x + 1);
    let style = AnsiStyle::from_logical(first);
    let all_spaces = run.iter().all(|cell| cell.symbol == " ");
    if all_spaces && style.is_default() && x + run.len() == next_width {
        output.push_str("\x1b[K");
        return;
    }
    output.push_str("\x1b[0m");
    if style.bold {
        output.push_str("\x1b[1m");
    }
    if style.dim {
        output.push_str("\x1b[2m");
    }
    if style.italic {
        output.push_str("\x1b[3m");
    }
    if style.strike {
        output.push_str("\x1b[9m");
    }
    if style.fg != 0 {
        let _ = write!(output, "\x1b[38;5;{}m", style.fg);
    }
    if style.bg != 0 {
        let _ = write!(output, "\x1b[48;5;{}m", style.bg);
    }
    for cell in run {
        output.push_str(&cell.symbol);
    }
}

impl ScreenSurface {
    /// The screen's text projection: one line per row, cell symbols in
    /// order (wide-glyph continuation cells contribute nothing), trailing
    /// blanks trimmed, rows joined by `\n`. Styles are dropped, so the
    /// projection is escape-free and line-oriented.
    #[must_use]
    pub fn text_projection(&self) -> String {
        let width = usize::from(self.width);
        if width == 0 {
            return String::new();
        }
        let mut rows = Vec::with_capacity(usize::from(self.height));
        for row in self.cells.chunks(width) {
            let mut line = String::new();
            for cell in row {
                if cell.columns != 0 {
                    line.push_str(&cell.symbol);
                }
            }
            rows.push(line.trim_end().to_owned());
        }
        rows.join("\n")
    }

    /// Render a safe terminal frame. Escape sequences are generated only from
    /// validated numeric style fields; guest-provided glyphs contain no controls.
    #[must_use]
    pub fn render_ansi(&self) -> Option<String> {
        if !self.is_valid() {
            return None;
        }
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let mut output = String::from("\x1b[H\x1b[2J");
        for row in 0..height {
            let mut previous_style: Option<AnsiStyle> = None;
            for cell in &self.cells[row * width..(row + 1) * width] {
                if cell.columns == 0 {
                    continue;
                }
                let style = AnsiStyle::from_cell(cell);
                if previous_style != Some(style) {
                    output.push_str(&style_sequence(style));
                    previous_style = Some(style);
                }
                output.push_str(&cell.symbol);
            }
            output.push_str("\x1b[0m");
            if row + 1 < height {
                output.push_str("\r\n");
            }
        }
        Some(output)
    }

    /// Render only rows that differ from the preceding screen. A changed row
    /// is rewritten from column one so wide-to-narrow glyph transitions cannot
    /// leave a stale continuation cell behind. `None` means the caller must
    /// use a full repaint (invalid screen or changed dimensions/version).
    #[must_use]
    pub fn render_ansi_diff(&self, previous: &Self) -> Option<String> {
        if !self.is_valid()
            || !previous.is_valid()
            || self.version != previous.version
            || self.width != previous.width
            || self.height != previous.height
        {
            return None;
        }

        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let mut output = String::new();
        for row in 0..height {
            let start = row * width;
            let end = start + width;
            if self.cells[start..end] == previous.cells[start..end] {
                continue;
            }

            // Repaint a complete changed row. This also replaces both cells
            // when a glyph changes between narrow and wide forms.
            write!(&mut output, "\x1b[{};1H", row + 1).ok()?;
            let mut previous_style: Option<AnsiStyle> = None;
            for cell in &self.cells[start..end] {
                if cell.columns == 0 {
                    continue;
                }
                let style = AnsiStyle::from_cell(cell);
                if previous_style != Some(style) {
                    output.push_str(&style_sequence(style));
                    previous_style = Some(style);
                }
                output.push_str(&cell.symbol);
            }
            output.push_str("\x1b[0m");
        }
        if !output.is_empty() {
            // An absolute move clears the terminal's pending-wrap state after
            // writing a row through its last column, without changing cells.
            write!(&mut output, "\x1b[{height};{width}H").ok()?;
        }
        Some(output)
    }

    /// Paint this frame over `previous` in primary mode: no alternate
    /// screen, the previous frame stays in the terminal's scrollback,
    /// and each transition is a sequence of cursor-addressed
    /// erase/rewrite runs. This is the host-side implementation of the
    /// slice-1 harness contract `Term.paint_primary`
    /// (`pkgs/id/examples/roc-world/Term.roc`, #14861 D2); the two
    /// implementations are pinned to the same shared frame fixtures
    /// (`pkgs/id/test-data/paint-primary-fixtures.json`) by the tests in
    /// this file and by `scripts/term-parity-test.sh`, so they cannot
    /// drift.
    ///
    /// Frames are compared as logical grids — one cell per grapheme, a
    /// wide glyph occupying its head cell only — because the contract's
    /// screens are grapheme-addressed; a stored continuation cell never
    /// paints on its own. Differing dimensions are blank-padded to the
    /// union grid, as in `Screen.diff_cells`; hosts answer a size
    /// change with [`ScreenSurface::paint_primary_full`] instead.
    /// Returns `None` when either screen is invalid.
    pub fn paint_primary(&self, previous: &Self) -> Option<String> {
        if !self.is_valid() || !previous.is_valid() {
            return None;
        }
        Some(paint_primary_logical(
            &previous.logical_grid(),
            &self.logical_grid(),
        ))
    }

    /// Erase the visible page and paint this frame in primary mode from
    /// a blank screen: the host-side `Term.paint_primary_full`. Returns
    /// `None` when the screen is invalid.
    pub fn paint_primary_full(&self) -> Option<String> {
        if !self.is_valid() {
            return None;
        }
        let grid = self.logical_grid();
        // The blank screen shares the frame's logical shape row for
        // row, so the union grid is exactly the frame's own grid.
        let blank: Vec<Vec<LogicalCell>> = grid
            .iter()
            .map(|row| vec![LogicalCell::default(); row.len()])
            .collect();
        Some(format!("\x1b[2J{}", paint_primary_logical(&blank, &grid)))
    }

    /// This screen as a logical grid: one [`LogicalCell`] per grapheme,
    /// wide glyphs represented by their head cell alone.
    fn logical_grid(&self) -> Vec<Vec<LogicalCell>> {
        let width = usize::from(self.width);
        let mut rows = Vec::with_capacity(usize::from(self.height));
        for y in 0..usize::from(self.height) {
            let mut row = Vec::new();
            for x in 0..width {
                let cell = &self.cells[y * width + x];
                if cell.columns == 0 {
                    continue;
                }
                row.push(LogicalCell {
                    symbol: cell.symbol.clone(),
                    fg: cell.fg,
                    bg: cell.bg,
                    bold: cell.bold,
                    italic: cell.italic,
                    strike: cell.strike,
                    dim: cell.dim,
                    opacity: cell.opacity,
                });
            }
            rows.push(row);
        }
        rows
    }

    fn is_valid(&self) -> bool {
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        if width == 0
            || width > MAX_SCREEN_WIDTH
            || height == 0
            || height > MAX_SCREEN_HEIGHT
            || width.checked_mul(height) != Some(self.cells.len())
        {
            return false;
        }
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.opacity.is_some_and(|opacity| opacity > 100) {
                return false;
            }
            let x = index % width;
            if cell.columns == 0 {
                if x == 0 {
                    return false;
                }
                let Some(previous) = index
                    .checked_sub(1)
                    .and_then(|previous| self.cells.get(previous))
                else {
                    return false;
                };
                if previous.columns != 2
                    || previous.fg != cell.fg
                    || previous.bg != cell.bg
                    || previous.bold != cell.bold
                    || previous.italic != cell.italic
                    || previous.strike != cell.strike
                    || previous.dim != cell.dim
                    || previous.opacity != cell.opacity
                    || previous.token != cell.token
                    || !cell.symbol.is_empty()
                {
                    return false;
                }
            } else if cell.columns == 1 || cell.columns == 2 {
                if cell.symbol.graphemes(true).count() != 1
                    || cell.symbol.chars().any(char::is_control)
                    || UnicodeWidthStr::width(cell.symbol.as_str()) != usize::from(cell.columns)
                    || (cell.columns == 2 && x + 1 == width)
                {
                    return false;
                }
                if cell.columns == 2 {
                    let Some(continuation) = index
                        .checked_add(1)
                        .and_then(|continuation| self.cells.get(continuation))
                    else {
                        return false;
                    };
                    if continuation.columns != 0
                        || continuation.fg != cell.fg
                        || continuation.bg != cell.bg
                        || continuation.bold != cell.bold
                        || continuation.italic != cell.italic
                        || continuation.strike != cell.strike
                        || continuation.dim != cell.dim
                        || continuation.opacity != cell.opacity
                        || continuation.token != cell.token
                        || !continuation.symbol.is_empty()
                    {
                        return false;
                    }
                }
            } else {
                return false;
            }
        }
        true
    }
}

fn style_sequence(style: AnsiStyle) -> String {
    let mut codes = vec!["0".to_owned()];
    if style.bold {
        codes.push("1".to_owned());
    }
    if style.dim {
        codes.push("2".to_owned());
    }
    if style.italic {
        codes.push("3".to_owned());
    }
    if style.strike {
        codes.push("9".to_owned());
    }
    if style.fg != 0 {
        codes.push(format!("38;5;{}", style.fg));
    }
    if style.bg != 0 {
        codes.push(format!("48;5;{}", style.bg));
    }
    format!("\x1b[{}m", codes.join(";"))
}

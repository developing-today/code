//! Typed text, keys and the cell grid from the Android shell (#29615).
//!
//! The web, TUI and native shells send `paste`, `input` and `resize`
//! frames; this module builds the same frames for the Android shell so a
//! live app that reads text can be typed into from a phone. Every frame
//! is checked against the embedded shell contract before it is queued,
//! so a refused frame is reported to the UI instead of reaching the host.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::check_client_frame;

/// The contract's bound on one `paste` frame's text, in UTF-8 bytes.
pub const MAX_TEXT_BYTES: usize = 4096;
/// The contract's bounds on a `resize` grid, in cells.
pub const MAX_GRID_COLUMNS: u16 = 500;
/// See [`MAX_GRID_COLUMNS`].
pub const MAX_GRID_ROWS: u16 = 200;

/// A key the Android shell can send as terminal input bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKey {
    /// `\r`, as terminals send Enter.
    Enter,
    /// DEL (0x7f), as terminals send Backspace.
    Backspace,
    /// `\t`.
    Tab,
    /// ESC (0x1b).
    Escape,
    /// `ESC [ A`.
    ArrowUp,
    /// `ESC [ B`.
    ArrowDown,
    /// `ESC [ C`.
    ArrowRight,
    /// `ESC [ D`.
    ArrowLeft,
}

impl RemoteKey {
    /// The key for a `nativeKey` code from `NativeBridge.kt` (0..=7, in
    /// declaration order), or `None` for any other code.
    #[must_use]
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Self::Enter,
            1 => Self::Backspace,
            2 => Self::Tab,
            3 => Self::Escape,
            4 => Self::ArrowUp,
            5 => Self::ArrowDown,
            6 => Self::ArrowRight,
            7 => Self::ArrowLeft,
            _ => return None,
        })
    }

    /// The bytes the terminal and native shells send for this key.
    #[must_use]
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Enter => b"\r",
            Self::Backspace => &[0x7f],
            Self::Tab => b"\t",
            Self::Escape => &[0x1b],
            Self::ArrowUp => b"\x1b[A",
            Self::ArrowDown => b"\x1b[B",
            Self::ArrowRight => b"\x1b[C",
            Self::ArrowLeft => b"\x1b[D",
        }
    }
}

fn checked(frame: Value, kind: &str) -> Result<Value> {
    let accepted = check_client_frame(&frame)?;
    if accepted != kind {
        bail!("built a {kind} frame but the contract read it as {accepted}");
    }
    Ok(frame)
}

/// One `paste` frame carrying `text`.
///
/// # Errors
///
/// Refuses empty text, text over [`MAX_TEXT_BYTES`], and any frame the
/// contract rejects.
pub fn text_frame(text: &str) -> Result<Value> {
    if text.is_empty() {
        bail!("there is no text to send");
    }
    if text.len() > MAX_TEXT_BYTES {
        bail!(
            "text is {} bytes; one send holds at most {MAX_TEXT_BYTES}",
            text.len()
        );
    }
    checked(json!({ "type": "paste", "text": text }), "paste")
}

/// One `input` frame carrying `key`'s terminal bytes.
///
/// # Errors
///
/// Returns the contract's error if it rejects the frame.
pub fn key_frame(key: RemoteKey) -> Result<Value> {
    let hex: String = key
        .bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    checked(json!({ "type": "input", "data_hex": hex }), "input")
}

/// One `resize` frame for a `columns` × `rows` cell grid.
///
/// # Errors
///
/// Refuses a zero dimension or one over the contract maximum.
pub fn resize_frame(columns: u16, rows: u16) -> Result<Value> {
    if columns == 0 || columns > MAX_GRID_COLUMNS || rows == 0 || rows > MAX_GRID_ROWS {
        bail!("a {columns}x{rows} grid is outside 1..={MAX_GRID_COLUMNS} x 1..={MAX_GRID_ROWS}");
    }
    checked(
        json!({ "type": "resize", "width": columns, "height": rows }),
        "resize",
    )
}

/// The cell grid a surface of `width_px` × `height_px` holds at one cell
/// of `cell_width_px` × `cell_height_px`, clamped to the contract's
/// bounds, or `None` before layout (any dimension not positive).
#[must_use]
pub fn grid_for_surface(
    width_px: f32,
    height_px: f32,
    cell_width_px: f32,
    cell_height_px: f32,
) -> Option<(u16, u16)> {
    let fits = |span: f32, cell: f32, max: u16| -> Option<u16> {
        if !(span.is_finite() && cell.is_finite()) || span <= 0.0 || cell <= 0.0 {
            return None;
        }
        let cells = (span / cell).floor();
        // `as` saturates for floats; the clamp keeps the contract range.
        Some((cells as u16).clamp(1, max))
    };
    Some((
        fits(width_px, cell_width_px, MAX_GRID_COLUMNS)?,
        fits(height_px, cell_height_px, MAX_GRID_ROWS)?,
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use super::{
        MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
        resize_frame, text_frame,
    };

    #[test]
    fn text_is_one_contract_valid_paste_within_the_byte_bound() {
        // Oracle: shell-contract.v1.json `paste` (text, max_bytes 4096).
        let frame = text_frame("look north").unwrap();
        assert_eq!(frame["type"], "paste");
        assert_eq!(frame["text"], "look north");

        let at_bound = "é".repeat(MAX_TEXT_BYTES / 2);
        assert_eq!(at_bound.len(), MAX_TEXT_BYTES);
        assert!(text_frame(&at_bound).is_ok());
        let over = format!("{at_bound}x");
        let refused = text_frame(&over).unwrap_err().to_string();
        assert!(refused.contains("4097 bytes"), "{refused}");
        assert!(text_frame("").is_err());
    }

    #[test]
    fn keys_send_the_native_shells_terminal_bytes() {
        // Oracle: id-native-shell `key_input_bytes` — Enter is CR,
        // Backspace is DEL, arrows are CSI A/B/C/D.
        let expected = [
            (0, "0d"),
            (1, "7f"),
            (2, "09"),
            (3, "1b"),
            (4, "1b5b41"),
            (5, "1b5b42"),
            (6, "1b5b43"),
            (7, "1b5b44"),
        ];
        for (code, hex) in expected {
            let key = RemoteKey::from_code(code).expect("known key code");
            let frame = key_frame(key).unwrap();
            assert_eq!(frame["type"], "input");
            assert_eq!(frame["data_hex"], hex, "key code {code}");
        }
        assert_eq!(RemoteKey::from_code(8), None);
        assert_eq!(RemoteKey::from_code(-1), None);
    }

    #[test]
    fn resize_stays_inside_the_contract_grid() {
        // Oracle: `resize` width u16 1..=500, height u16 1..=200.
        let frame = resize_frame(48, 30).unwrap();
        assert_eq!(
            (frame["width"].as_u64(), frame["height"].as_u64()),
            (Some(48), Some(30))
        );
        assert!(resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS).is_ok());
        for (columns, rows) in [
            (0, 10),
            (10, 0),
            (MAX_GRID_COLUMNS + 1, 10),
            (10, MAX_GRID_ROWS + 1),
        ] {
            assert!(resize_frame(columns, rows).is_err(), "{columns}x{rows}");
        }
    }

    #[test]
    fn a_measured_surface_becomes_a_clamped_grid() {
        // A 1080 x 1500 px surface at 22.5 x 50 px cells is 48 x 30.
        assert_eq!(grid_for_surface(1080.0, 1500.0, 22.5, 50.0), Some((48, 30)));
        // A cell bigger than the surface still holds one cell.
        assert_eq!(grid_for_surface(10.0, 10.0, 20.0, 20.0), Some((1, 1)));
        // A huge surface is clamped to the contract maximum.
        assert_eq!(
            grid_for_surface(1e9, 1e9, 1.0, 1.0),
            Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
        );
        // Before layout nothing is sent.
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(grid_for_surface(bad, 100.0, 10.0, 10.0), None);
            assert_eq!(grid_for_surface(100.0, 100.0, bad, 10.0), None);
        }
    }
}

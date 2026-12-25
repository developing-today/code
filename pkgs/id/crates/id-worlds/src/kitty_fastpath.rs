//! Kitty graphics fast-path extensions (#21541, IDEA-0584, first
//! slice): the transmission and control encodings
//! [`crate::kitty_graphics`] deliberately stopped short of.
//!
//! `kitty_graphics` transmits stills by the direct medium (`t=d`) only.
//! This module adds the pure encodings for the fast paths a local
//! presenter needs once frames start changing:
//!
//! - **Shared-memory transmission (`t=s`).** The payload of a `t=s`
//!   transmission is not pixel data but the *name* of a POSIX shared
//!   memory object the terminal maps, reads, and — this is the part
//!   callers get wrong — expects to be able to `shm_unlink` the moment
//!   it has read it; Kitty's protocol makes the immediate unlink part
//!   of the contract, because the terminal unlinks the name itself
//!   after mapping. [`ShmTransfer`] therefore encodes as a *plan*: the
//!   APC sequence plus the ordered lifecycle steps, with the unlink
//!   step named and mandatory, so a caller cannot treat the sequence
//!   as fire-and-forget bytes. Shared memory is a local-only medium:
//!   like the file medium, it must never be emitted into an SSH or iroh
//!   session, and gating that is the presenter's job (this module only
//!   encodes).
//! - **Animation frames (`a=f`) and composition (`a=c`).** A frame
//!   transmission carries only a rectangle of the root image — the
//!   dirty region — addressed by its offset and size; composition then
//!   blends a transmitted frame onto the displayed canvas at an
//!   offset. Sending the dirty rectangle instead of the whole image is
//!   the fast path's reason to exist.
//! - **Synchronized output (mode 2026).** [`SYNC_BEGIN`]/[`SYNC_END`]
//!   bracket a frame so the terminal renders it atomically, and
//!   [`SYNC_QUERY`] asks, DECRQM-style, whether the mode is supported
//!   at all; [`parse_sync_reply`] reads the answer. Emitting sync
//!   brackets at an unsupported terminal is harmless but useless, so
//!   the query/reply pair is part of the slice, not an afterthought.
//! - **Kitty keyboard events (CSI … u).** With the progressive
//!   enhancement flags pushed (`>flags u`), key events arrive as
//!   `CSI key-code[:alternate…];[modifiers[:event-type]] u`, where the
//!   event type distinguishes press (1 or absent), repeat (2), and
//!   release (3). [`parse_key_event`] decodes that form, including the
//!   shifted/base-layout alternate key fields, which it reports but
//!   does not interpret.
//!
//! Not in this slice: creating or mapping the shared memory object
//! itself (presenter/platform code), Unicode placeholder cell rendering
//! (U+10EEEE), the `id-companion/1` two-process protocol, and wiring
//! these encodings into the world presenter — all remain on #21541.
//! Everything here is pure string/byte work over caller-owned values,
//! in the same presenter-side spirit as `kitty_graphics`: nothing is
//! journaled and no guest-supplied escape bytes are passed through.

use std::num::NonZeroU32;

use base64::Engine as _;

/// Why a fast-path encoding was refused. Every variant emits nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastpathError {
    /// A shared-memory name the OS would reject: empty, over the
    /// 255-byte POSIX limit, containing a slash anywhere but a single
    /// leading one, or containing control characters.
    InvalidShmName(String),
    /// A rectangle with a zero dimension, or one that extends past
    /// the root image it is a frame of.
    InvalidRect(String),
}

impl std::fmt::Display for FastpathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidShmName(name) => write!(f, "invalid shared-memory name: {name:?}"),
            Self::InvalidRect(rect) => write!(f, "invalid frame rectangle: {rect}"),
        }
    }
}

impl std::error::Error for FastpathError {}

/// The pixel format of a transmitted image, as the `f=` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// PNG payload (`f=100`).
    Png,
    /// Raw RGBA (`f=32`).
    Rgba,
    /// Raw RGB (`f=24`).
    Rgb,
}

impl PixelFormat {
    const fn key(self) -> u8 {
        match self {
            Self::Png => 100,
            Self::Rgba => 32,
            Self::Rgb => 24,
        }
    }
}

/// One step of the shared-memory lifecycle, in the order a caller must
/// perform them. The sequence is the contract: skipping or reordering
/// the unlink leaks the name (never unlinking) or races the terminal
/// (unlinking before it maps — the terminal unlinks after reading, so
/// the presenter's duty is to have the object fully written *before*
/// the sequence is sent, and to not reuse the name until the frame is
/// retired).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShmStep {
    /// Create/open the named object and write the complete frame into
    /// it. Must finish before the sequence is emitted.
    WriteObject,
    /// Emit the APC sequence naming the object.
    SendSequence,
    /// The terminal maps and reads the object, then unlinks the name
    /// itself (Kitty's mandatory immediate `shm_unlink`). The presenter
    /// must not assume the name still exists after this point.
    TerminalReadsAndUnlinks,
    /// Retire the frame: the name may now be reused for a new object.
    RetireName,
}

/// A shared-memory transmission (`t=s`), encoded as a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShmTransfer {
    /// The shared-memory object name (the transmission's payload).
    pub name: String,
    /// The APC sequence to emit at [`ShmStep::SendSequence`].
    pub sequence: String,
}

impl ShmTransfer {
    /// The lifecycle every `t=s` transfer follows, in order.
    pub const STEPS: [ShmStep; 4] = [
        ShmStep::WriteObject,
        ShmStep::SendSequence,
        ShmStep::TerminalReadsAndUnlinks,
        ShmStep::RetireName,
    ];

    /// Encode a `t=s` transmission of a `width`×`height` image under
    /// `image_id`, its pixels already written to the shared-memory
    /// object `name` by the caller.
    ///
    /// # Errors
    ///
    /// Returns [`FastpathError::InvalidShmName`] for a name POSIX
    /// would reject (see the variant's rules).
    pub fn encode(
        image_id: NonZeroU32,
        format: PixelFormat,
        width: u32,
        height: u32,
        name: &str,
    ) -> Result<Self, FastpathError> {
        validate_shm_name(name)?;
        let payload = base64::engine::general_purpose::STANDARD.encode(name.as_bytes());
        Ok(Self {
            name: name.to_string(),
            sequence: format!(
                "\x1b_Ga=t,f={},t=s,s={width},v={height},i={image_id};{payload}\x1b\\",
                format.key()
            ),
        })
    }
}

/// Validate a POSIX shared-memory name: at most 255 bytes, no slash
/// beyond one optional leading slash, no control characters, not
/// empty, and not just the leading slash.
fn validate_shm_name(name: &str) -> Result<(), FastpathError> {
    let invalid = || FastpathError::InvalidShmName(name.to_string());
    if name.is_empty() || name.len() > 255 || name.chars().any(|c| c.is_control()) {
        return Err(invalid());
    }
    let body = name.strip_prefix('/').unwrap_or(name);
    if body.is_empty() || body.contains('/') {
        return Err(invalid());
    }
    Ok(())
}

/// A rectangle of a root image: the dirty region a frame transmits, or
/// the region a composition touches. Coordinates are pixel offsets
/// from the root image's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRect {
    /// Horizontal offset within the root image.
    pub x: u32,
    /// Vertical offset within the root image.
    pub y: u32,
    /// Width in pixels (never zero).
    pub width: u32,
    /// Height in pixels (never zero).
    pub height: u32,
}

impl FrameRect {
    /// Check this rectangle against a `root_width`×`root_height`
    /// image: positive size, and fully inside the root.
    fn validate(&self, root_width: u32, root_height: u32) -> Result<(), FastpathError> {
        let inside = self.width > 0
            && self.height > 0
            && self
                .x
                .checked_add(self.width)
                .is_some_and(|end| end <= root_width)
            && self
                .y
                .checked_add(self.height)
                .is_some_and(|end| end <= root_height);
        if inside {
            Ok(())
        } else {
            Err(FastpathError::InvalidRect(format!(
                "rect ({},{}) {}x{} against root {root_width}x{root_height}",
                self.x, self.y, self.width, self.height
            )))
        }
    }
}

/// Encode an animation-frame transmission (`a=f`): the frame's pixels
/// (already encoded by the caller in `format`) cover `rect` of the
/// root image `image_id`. The terminal stores the frame against the
/// root image until a composition (`a=c`) displays it.
///
/// # Errors
///
/// Returns [`FastpathError::InvalidRect`] if `rect` is empty or
/// extends past the root image.
pub fn encode_frame(
    image_id: NonZeroU32,
    format: PixelFormat,
    root_width: u32,
    root_height: u32,
    rect: FrameRect,
    payload_base64: &str,
) -> Result<String, FastpathError> {
    rect.validate(root_width, root_height)?;
    Ok(format!(
        "\x1b_Ga=f,f={},i={image_id},x={},y={},s={},v={};{payload_base64}\x1b\\",
        format.key(),
        rect.x,
        rect.y,
        rect.width,
        rect.height
    ))
}

/// Encode a frame composition (`a=c`): blend previously transmitted
/// frame `frame_number` (1-based, in transmission order) of image
/// `image_id` onto the displayed canvas at offset `(x, y)`.
#[must_use]
pub fn encode_compose(image_id: NonZeroU32, frame_number: u32, x: u32, y: u32) -> String {
    format!("\x1b_Ga=c,i={image_id},r={frame_number},x={x},y={y}\x1b\\")
}

/// Ask whether the terminal understands Unicode placeholder placements.
/// The caller chooses a distinct query ID and must correlate the reply;
/// sending this encoding does not itself prove the terminal supports it.
#[must_use]
pub fn encode_placeholder_query(query_id: NonZeroU32) -> String {
    format!("\x1b_Ga=q,i={query_id},e=T,U=1,C=1\x1b\\")
}

/// Precisely the two capabilities queried for placeholder placement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PlaceholderSupport {
    /// Whether the terminal supports Unicode placeholder placements (`U=1`).
    pub unicode_placeholders: bool,
    /// Whether the terminal supports unchanged-cursor placement (`C=1`).
    pub unchanged_cursor: bool,
}

/// Decode one successful feature-query reply for the caller's request ID.
///
/// A generic graphics `OK` does not establish feature support. Missing
/// feature flags mean unsupported; malformed, unrelated and non-success
/// frames return `None`. This takes one bounded frame, not a TTY stream.
#[must_use]
pub fn parse_placeholder_reply(frame: &[u8], query_id: NonZeroU32) -> Option<PlaceholderSupport> {
    if frame.len() > 128 {
        return None;
    }
    let body = frame.strip_prefix(b"\x1b_G")?.strip_suffix(b"\x1b\\")?;
    let (params, status) = std::str::from_utf8(body).ok()?.split_once(';')?;
    if status != "OK" {
        return None;
    }
    let (mut image, mut action, mut unicode, mut cursor) = (None, None, None, None);
    for param in params.split(',') {
        let (key, value) = param.split_once('=')?;
        match key {
            "i" if image.is_none()
                && !value.is_empty()
                && value.bytes().all(|b| b.is_ascii_digit()) =>
            {
                image = Some(value.parse::<u32>().ok()?);
            }
            "e" if action.is_none() && value == "T" => action = Some(()),
            "U" if unicode.is_none() => unicode = Some(parse_placeholder_flag(value)?),
            "C" if cursor.is_none() => cursor = Some(parse_placeholder_flag(value)?),
            _ => return None,
        }
    }
    if image != Some(query_id.get()) || action.is_none() {
        return None;
    }
    Some(PlaceholderSupport {
        unicode_placeholders: unicode.unwrap_or(false),
        unchanged_cursor: cursor.unwrap_or(false),
    })
}

fn parse_placeholder_flag(value: &str) -> Option<bool> {
    match value {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// Register a virtual grid for an already-transmitted image. Kitty's virtual
/// placement is invisible until the caller emits matching placeholder cells.
/// This function does not upload bytes, emit cells, or move the cursor.
///
/// Protocol: <https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders>.
#[must_use]
pub fn encode_virtual_placement(
    image_id: NonZeroU32,
    columns: NonZeroU32,
    rows: NonZeroU32,
) -> String {
    format!("\x1b_Ga=p,U=1,i={image_id},c={columns},r={rows},q=2\x1b\\")
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod placeholder_placement_tests {
    use super::*;

    #[test]
    fn virtual_grid_is_quiet_payload_free_and_ordered() {
        let nz = |n| NonZeroU32::new(n).expect("nonzero test fixture");
        assert_eq!(
            encode_virtual_placement(nz(42), nz(3), nz(2)),
            "\x1b_Ga=p,U=1,i=42,c=3,r=2,q=2\x1b\\"
        );
        assert_eq!(
            encode_virtual_placement(nz(u32::MAX), nz(1), nz(1)),
            "\x1b_Ga=p,U=1,i=4294967295,c=1,r=1,q=2\x1b\\"
        );
    }

    #[test]
    fn feature_reply_validates_id_and_independent_capability_flags() {
        let id = NonZeroU32::new(31).expect("nonzero fixture");
        assert_eq!(
            parse_placeholder_reply(b"\x1b_Gi=31,e=T,C=1,U=1;OK\x1b\\", id),
            Some(PlaceholderSupport {
                unicode_placeholders: true,
                unchanged_cursor: true
            })
        );
        assert_eq!(
            parse_placeholder_reply(b"\x1b_GU=1,i=31,e=T;OK\x1b\\", id),
            Some(PlaceholderSupport {
                unicode_placeholders: true,
                unchanged_cursor: false
            })
        );
        assert_eq!(
            parse_placeholder_reply(b"\x1b_Ge=T,i=31;OK\x1b\\", id),
            Some(PlaceholderSupport::default())
        );
    }

    #[test]
    fn feature_reply_refuses_mismatch_legacy_error_and_ambiguous_flags() {
        let id = NonZeroU32::new(31).expect("nonzero fixture");
        for invalid in [
            &b"\x1b_Gi=32,e=T,U=1;OK\x1b\\"[..],
            b"\x1b_Gi=31;OK\x1b\\",
            b"\x1b_Gi=31,e=T,U=1;EINVAL\x1b\\",
            b"\x1b_Gi=31,e=T,U=0,U=1;OK\x1b\\",
            b"\x1b_Gi=31,e=T,U=2;OK\x1b\\",
            b"\x1b_Gi=4294967296,e=T,U=1;OK\x1b\\",
            b"\x1b_Gi=31,e=f,U=1;OK\x1b\\",
            b"\x1b_Gi=31,e=T,U=1;OK",
        ] {
            assert!(parse_placeholder_reply(invalid, id).is_none());
        }
        assert!(parse_placeholder_reply(&[b'x'; 129], id).is_none());
    }

    #[test]
    fn placeholder_feature_query_does_not_create_a_placement() {
        let id = NonZeroU32::new(31).expect("nonzero test fixture");
        assert_eq!(
            encode_placeholder_query(id),
            "\x1b_Ga=q,i=31,e=T,U=1,C=1\x1b\\"
        );
    }
}

/// Begin a synchronized-output frame (mode 2026): the terminal holds
/// rendering until [`SYNC_END`].
pub const SYNC_BEGIN: &str = "\x1b[?2026h";

/// End a synchronized-output frame (mode 2026): the terminal renders
/// everything received since [`SYNC_BEGIN`] atomically.
pub const SYNC_END: &str = "\x1b[?2026l";

/// DECRQM request for mode 2026: ask the terminal whether
/// synchronized output is supported, set, or reset. The reply is
/// `CSI ? 2026 ; <value> $ y` — read it with [`parse_sync_reply`].
pub const SYNC_QUERY: &str = "\x1b[?2026$p";

/// What a DECRQM reply says about mode 2026.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncSupport {
    /// The terminal does not recognise mode 2026.
    NotRecognised,
    /// Recognised and currently set (synchronized output is on).
    Set,
    /// Recognised and currently reset (supported, currently off).
    Reset,
    /// Permanently set.
    PermanentlySet,
    /// Permanently reset.
    PermanentlyReset,
}

/// Parse a DECRQM reply for mode 2026 (`CSI ? 2026 ; Ps $ y`).
/// Returns `None` for anything that is not exactly that reply: other
/// modes' replies, truncated sequences, unknown status values.
#[must_use]
pub fn parse_sync_reply(bytes: &[u8]) -> Option<SyncSupport> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body = text.strip_prefix("\x1b[?")?.strip_suffix("$y")?;
    let (mode, status) = body.split_once(';')?;
    if mode != "2026" {
        return None;
    }
    match status {
        "0" => Some(SyncSupport::NotRecognised),
        "1" => Some(SyncSupport::Set),
        "2" => Some(SyncSupport::Reset),
        "3" => Some(SyncSupport::PermanentlySet),
        "4" => Some(SyncSupport::PermanentlyReset),
        _ => None,
    }
}

/// Push Kitty keyboard progressive-enhancement flags: returns the
/// `CSI > flags u` sequence. Flag bits: 1 = disambiguate escape codes,
/// 2 = report event types, 4 = report alternate keys, 8 = report all
/// keys as escape codes, 16 = report associated text. Reporting event
/// types (bit 2) is what makes press/repeat/release distinguishable in
/// [`parse_key_event`].
#[must_use]
pub fn push_keyboard_flags(flags: u8) -> String {
    format!("\x1b[>{flags}u")
}

/// Pop keyboard flags pushed with [`push_keyboard_flags`].
pub const POP_KEYBOARD_FLAGS: &str = "\x1b[<u";

/// Whether a key event is a press, an auto-repeat, or a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEventKind {
    /// Initial press (also the default when no event type is encoded).
    Press,
    /// Auto-repeat while held.
    Repeat,
    /// Release.
    Release,
}

/// One decoded Kitty keyboard event (`CSI … u`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// The Unicode code point (or functional key code) of the key.
    pub key_code: u32,
    /// The shifted key code, when the terminal reported alternate keys
    /// and one was present.
    pub shifted_code: Option<u32>,
    /// The modifier bitmask as reported (1 shift, 2 alt, 4 ctrl,
    /// 8 super, 16 hyper, 32 meta, 64 caps-lock, 128 num-lock, each
    /// already offset by the protocol's +1 encoding — this field is
    /// the decoded value, `encoded - 1`).
    pub modifiers: u8,
    /// Press, repeat, or release.
    pub kind: KeyEventKind,
}

/// Parse one Kitty keyboard event: `CSI key[;modifiers[:event]] u`
/// with optional `:shifted[:base]` alternates in the first field.
/// Returns `None` for anything malformed: not a `u`-final CSI, a
/// missing or non-numeric key code, or an unknown event type.
#[must_use]
pub fn parse_key_event(bytes: &[u8]) -> Option<KeyEvent> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body = text.strip_prefix("\x1b[")?.strip_suffix('u')?;
    let mut fields = body.split(';');
    let key_field = fields.next()?;
    let mut key_parts = key_field.split(':');
    let key_code: u32 = key_parts.next()?.parse().ok()?;
    let shifted_code = match key_parts.next() {
        Some("") | None => None,
        Some(value) => Some(value.parse().ok()?),
    };
    if let Some(base_code) = key_parts.next()
        && !base_code.is_empty()
    {
        let _: u32 = base_code.parse().ok()?;
    }
    if key_parts.next().is_some() {
        return None;
    }
    let (modifiers, kind) = match fields.next() {
        None | Some("") => (0, KeyEventKind::Press),
        Some(modifier_field) => {
            let mut parts = modifier_field.split(':');
            let encoded: u32 = parts.next()?.parse().ok()?;
            let kind = match parts.next() {
                None | Some("") | Some("1") => KeyEventKind::Press,
                Some("2") => KeyEventKind::Repeat,
                Some("3") => KeyEventKind::Release,
                Some(_) => return None,
            };
            if parts.next().is_some() {
                return None;
            }
            (u8::try_from(encoded.saturating_sub(1)).ok()?, kind)
        }
    };
    if fields.next().is_some() {
        return None;
    }
    Some(KeyEvent {
        key_code,
        shifted_code,
        modifiers,
        kind,
    })
}

/// Compose a complete fast-path frame update: sync bracket, the dirty
/// frame, its composition, sync end — the byte stream a presenter
/// writes for one animated frame when the terminal supports mode 2026
/// (without sync support, emit the frame and composition alone).
///
/// # Errors
///
/// Propagates [`FastpathError::InvalidRect`] from [`encode_frame`].
pub fn encode_frame_update(
    image_id: NonZeroU32,
    format: PixelFormat,
    root_width: u32,
    root_height: u32,
    rect: FrameRect,
    frame_number: u32,
    payload_base64: &str,
    sync: bool,
) -> Result<String, FastpathError> {
    let mut out = String::new();
    if sync {
        out.push_str(SYNC_BEGIN);
    }
    out.push_str(&encode_frame(
        image_id,
        format,
        root_width,
        root_height,
        rect,
        payload_base64,
    )?);
    let compose = encode_compose(image_id, frame_number, rect.x, rect.y);
    out.push_str(&compose);
    if sync {
        out.push_str(SYNC_END);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn id(n: u32) -> NonZeroU32 {
        NonZeroU32::new(n).unwrap()
    }

    // The oracle for t=s is the Kitty protocol contract: the payload
    // is the base64 of the object name, and the unlink step is part of
    // the transfer, not an optional cleanup.
    #[test]
    fn shm_transfer_encodes_the_name_not_pixels() {
        let transfer =
            ShmTransfer::encode(id(7), PixelFormat::Rgba, 64, 32, "/id-frame-7").unwrap();
        let expected_payload = base64::engine::general_purpose::STANDARD.encode("/id-frame-7");
        assert_eq!(
            transfer.sequence,
            format!("\x1b_Ga=t,f=32,t=s,s=64,v=32,i=7;{expected_payload}\x1b\\")
        );
        assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName
            ]
        );
    }

    #[test]
    fn shm_names_are_validated_by_posix_rules() {
        for bad in ["", "/", "a/b", "/a/b", "has\ttab", &"x".repeat(300)] {
            assert!(
                ShmTransfer::encode(id(1), PixelFormat::Png, 1, 1, bad).is_err(),
                "name {bad:?} must be refused"
            );
        }
        for good in ["frame", "/frame", "frame-01_a"] {
            assert!(ShmTransfer::encode(id(1), PixelFormat::Png, 1, 1, good).is_ok());
        }
    }

    #[test]
    fn frame_transmission_carries_only_the_dirty_rect() {
        let rect = FrameRect {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        let encoded = encode_frame(id(3), PixelFormat::Rgba, 100, 100, rect, "QUJD").unwrap();
        assert_eq!(encoded, "\x1b_Ga=f,f=32,i=3,x=10,y=20,s=30,v=40;QUJD\x1b\\");
        assert_eq!(
            encode_compose(id(3), 2, 10, 20),
            "\x1b_Ga=c,i=3,r=2,x=10,y=20\x1b\\"
        );
    }

    #[test]
    fn out_of_root_and_empty_rects_are_refused() {
        for rect in [
            FrameRect {
                x: 90,
                y: 0,
                width: 20,
                height: 10,
            },
            FrameRect {
                x: 0,
                y: 95,
                width: 10,
                height: 10,
            },
            FrameRect {
                x: 0,
                y: 0,
                width: 0,
                height: 10,
            },
        ] {
            assert!(encode_frame(id(3), PixelFormat::Rgba, 100, 100, rect, "QUJD").is_err());
        }
    }

    #[test]
    fn sync_reply_parsing_reads_decrqm_values() {
        assert_eq!(parse_sync_reply(b"\x1b[?2026;1$y"), Some(SyncSupport::Set));
        assert_eq!(
            parse_sync_reply(b"\x1b[?2026;2$y"),
            Some(SyncSupport::Reset)
        );
        assert_eq!(
            parse_sync_reply(b"\x1b[?2026;0$y"),
            Some(SyncSupport::NotRecognised)
        );
        assert_eq!(
            parse_sync_reply(b"\x1b[?2026;4$y"),
            Some(SyncSupport::PermanentlyReset)
        );
        // Another mode's reply, and a truncated one, are not answers.
        assert_eq!(parse_sync_reply(b"\x1b[?25;1$y"), None);
        assert_eq!(parse_sync_reply(b"\x1b[?2026;1"), None);
        assert_eq!(parse_sync_reply(b"\x1b[?2026;9$y"), None);
        assert_eq!(SYNC_BEGIN, "\x1b[?2026h");
        assert_eq!(SYNC_END, "\x1b[?2026l");
        assert_eq!(SYNC_QUERY, "\x1b[?2026$p");
    }

    #[test]
    fn key_events_decode_press_repeat_release() {
        // Plain press: no modifiers field at all.
        assert_eq!(
            parse_key_event(b"\x1b[97u"),
            Some(KeyEvent {
                key_code: 97,
                shifted_code: None,
                modifiers: 0,
                kind: KeyEventKind::Press
            })
        );
        // Ctrl (encoded 5 = 1 + ctrl bit 4) + release (event type 3).
        assert_eq!(
            parse_key_event(b"\x1b[97;5:3u"),
            Some(KeyEvent {
                key_code: 97,
                shifted_code: None,
                modifiers: 4,
                kind: KeyEventKind::Release
            })
        );
        // Shifted alternate reported, repeat event.
        let repeat = parse_key_event(b"\x1b[97:65;2:2u").unwrap();
        assert_eq!(repeat.shifted_code, Some(65));
        assert_eq!(repeat.kind, KeyEventKind::Repeat);
        assert_eq!(repeat.modifiers, 1);
        // The optional base-layout code is accepted but not exposed by KeyEvent.
        assert_eq!(
            parse_key_event(b"\x1b[97:65:97;1u").unwrap().shifted_code,
            Some(65)
        );
        // Malformed inputs are not events.
        assert_eq!(parse_key_event(b"\x1b[97;5:9u"), None);
        assert_eq!(parse_key_event(b"\x1b[97:65:97:999;1u"), None);
        assert_eq!(parse_key_event(b"\x1b[97;1:2:3u"), None);
        assert_eq!(parse_key_event(b"\x1b[xu"), None);
        assert_eq!(parse_key_event(b"\x1b[97a"), None);
        assert_eq!(push_keyboard_flags(3), "\x1b[>3u");
        assert_eq!(POP_KEYBOARD_FLAGS, "\x1b[<u");
    }

    #[test]
    fn frame_update_brackets_with_sync_when_supported() {
        let rect = FrameRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        };
        let synced =
            encode_frame_update(id(9), PixelFormat::Rgba, 8, 8, rect, 1, "AA==", true).unwrap();
        assert!(synced.starts_with(SYNC_BEGIN));
        assert!(synced.ends_with(SYNC_END));
        let plain =
            encode_frame_update(id(9), PixelFormat::Rgba, 8, 8, rect, 1, "AA==", false).unwrap();
        assert!(!plain.contains("2026"));
    }

    mod property_tests {
        use proptest::prelude::*;

        use super::*;

        fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
            prop_oneof![
                Just(PixelFormat::Png),
                Just(PixelFormat::Rgba),
                Just(PixelFormat::Rgb),
            ]
        }

        proptest! {
            #[test]
            fn shm_transfer_accepts_valid_posix_names_and_encodes_exact_base64(
                leading_slash in any::<bool>(),
                body in "[A-Za-z0-9._-]{1,254}",
                image_id in 1_u32..=u32::MAX,
                format in pixel_format_strategy(),
                width in any::<u32>(),
                height in any::<u32>(),
            ) {
                let name = if leading_slash {
                    format!("/{body}")
                } else {
                    body
                };
                prop_assume!(name.len() <= 255);
                let id = NonZeroU32::new(image_id).unwrap();
                let transfer = ShmTransfer::encode(id, format, width, height, &name).unwrap();
                let expected_b64 = base64::engine::general_purpose::STANDARD.encode(name.as_bytes());
                prop_assert_eq!(transfer.name, name);
                prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
                let expected_suffix = format!(";{expected_b64}\x1b\\");
                prop_assert!(transfer.sequence.ends_with(&expected_suffix));
                let expected_dims = format!("s={width},v={height},i={image_id}");
                prop_assert!(transfer.sequence.contains(&expected_dims));
            }

            #[test]
            fn shm_transfer_rejects_interior_slashes_control_chars_and_overlong_names(
                prefix in "[A-Za-z0-9_-]{1,20}",
                suffix in "[A-Za-z0-9_-]{1,20}",
                ctrl in prop_oneof![0_u8..=0x1f_u8, Just(0x7f_u8)],
                extra in 256_usize..=320_usize,
            ) {
                let id = NonZeroU32::new(1).unwrap();
                let interior_slash = format!("{prefix}/{suffix}");
                prop_assert!(ShmTransfer::encode(id, PixelFormat::Rgba, 1, 1, &interior_slash).is_err());

                let with_ctrl = format!("{prefix}{}{suffix}", char::from(ctrl));
                prop_assert!(ShmTransfer::encode(id, PixelFormat::Rgba, 1, 1, &with_ctrl).is_err());

                let overlong = "a".repeat(extra);
                prop_assert!(ShmTransfer::encode(id, PixelFormat::Rgba, 1, 1, &overlong).is_err());
            }

            #[test]
            fn frame_rect_validation_matches_u64_exact_bounds_including_u32_max(
                root_width in any::<u32>(),
                root_height in any::<u32>(),
                x in any::<u32>(),
                y in any::<u32>(),
                width in any::<u32>(),
                height in any::<u32>(),
                sync in any::<bool>(),
                frame_number in any::<u32>(),
            ) {
                let rect = FrameRect { x, y, width, height };
                let expected_ok = width > 0
                    && height > 0
                    && u64::from(x) + u64::from(width) <= u64::from(root_width)
                    && u64::from(y) + u64::from(height) <= u64::from(root_height);
                let id = NonZeroU32::new(1).unwrap();
                let res = encode_frame_update(
                    id,
                    PixelFormat::Rgba,
                    root_width,
                    root_height,
                    rect,
                    frame_number,
                    "AA==",
                    sync,
                );
                prop_assert_eq!(res.is_ok(), expected_ok);
                if let Ok(encoded) = res {
                    prop_assert_eq!(encoded.starts_with(SYNC_BEGIN), sync);
                    prop_assert_eq!(encoded.ends_with(SYNC_END), sync);
                    prop_assert!(encoded.contains(&encode_compose(id, frame_number, x, y)));
                }
            }

            #[test]
            fn frame_rect_rejects_u32_max_overflow_boundary(
                width in 1_u32..=u32::MAX,
                height in 1_u32..=u32::MAX,
            ) {
                let id = NonZeroU32::new(1).unwrap();
                let overflow_x = FrameRect {
                    x: u32::MAX,
                    y: 0,
                    width,
                    height: 1,
                };
                prop_assert!(encode_frame(id, PixelFormat::Png, u32::MAX, u32::MAX, overflow_x, "").is_err());

                let overflow_y = FrameRect {
                    x: 0,
                    y: u32::MAX,
                    width: 1,
                    height,
                };
                prop_assert!(encode_frame(id, PixelFormat::Png, u32::MAX, u32::MAX, overflow_y, "").is_err());
            }

            #[test]
            fn parse_placeholder_reply_decodes_valid_flags_and_rejects_mismatched_ids(
                query_id in 1_u32..=u32::MAX,
                other_id in 1_u32..=u32::MAX,
                u_flag in any::<Option<bool>>(),
                c_flag in any::<Option<bool>>(),
            ) {
                let qid = NonZeroU32::new(query_id).unwrap();
                let mut parts = vec![format!("i={query_id}"), "e=T".to_owned()];
                if let Some(u) = u_flag {
                    parts.push(format!("U={}", u8::from(u)));
                }
                if let Some(c) = c_flag {
                    parts.push(format!("C={}", u8::from(c)));
                }
                let frame = format!("\x1b_G{};OK\x1b\\", parts.join(","));
                let parsed = parse_placeholder_reply(frame.as_bytes(), qid);
                prop_assert_eq!(
                    parsed,
                    Some(PlaceholderSupport {
                        unicode_placeholders: u_flag.unwrap_or(false),
                        unchanged_cursor: c_flag.unwrap_or(false),
                    })
                );
                if other_id != query_id {
                    let other = NonZeroU32::new(other_id).unwrap();
                    prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other), None);
                }
            }

            #[test]
            fn parse_sync_reply_matches_exactly_mode_2026_and_status_0_to_4(
                mode in 0_u32..=4096_u32,
                status in 0_u8..=15_u8,
            ) {
                let frame = format!("\x1b[?{mode};{status}$y");
                let expected = if mode == 2026 {
                    match status {
                        0 => Some(SyncSupport::NotRecognised),
                        1 => Some(SyncSupport::Set),
                        2 => Some(SyncSupport::Reset),
                        3 => Some(SyncSupport::PermanentlySet),
                        4 => Some(SyncSupport::PermanentlyReset),
                        _ => None,
                    }
                } else {
                    None
                };
                prop_assert_eq!(parse_sync_reply(frame.as_bytes()), expected);
            }

            #[test]
            fn parse_key_event_roundtrips_key_shifted_modifiers_and_event_kind(
                key_code in any::<u32>(),
                shifted in any::<Option<u32>>(),
                modifiers in any::<u8>(),
                kind_code in 1_u8..=3_u8,
            ) {
                let key_part = match shifted {
                    Some(s) => format!("{key_code}:{s}"),
                    None => format!("{key_code}"),
                };
                let encoded_mod = u32::from(modifiers) + 1;
                let frame = format!("\x1b[{key_part};{encoded_mod}:{kind_code}u");
                let expected_kind = match kind_code {
                    1 => KeyEventKind::Press,
                    2 => KeyEventKind::Repeat,
                    _ => KeyEventKind::Release,
                };
                prop_assert_eq!(
                    parse_key_event(frame.as_bytes()),
                    Some(KeyEvent {
                        key_code,
                        shifted_code: shifted,
                        modifiers,
                        kind: expected_kind,
                    })
                );
            }
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
        prop_oneof![
            Just(PixelFormat::Png),
            Just(PixelFormat::Rgba),
            Just(PixelFormat::Rgb),
        ]
    }

    proptest! {
        #[test]
        fn shm_transfer_encode_validates_posix_name_and_roundtrips_base64(
            image_id in 1u32..=u32::MAX,
            format in pixel_format_strategy(),
            width in any::<u32>(),
            height in any::<u32>(),
            leading_slash in any::<bool>(),
            body in "[a-zA-Z0-9._-]{1,64}",
        ) {
            let id = NonZeroU32::new(image_id).unwrap();
            let name = if leading_slash {
                format!("/{body}")
            } else {
                body
            };
            let transfer = ShmTransfer::encode(id, format, width, height, &name).unwrap();
            prop_assert_eq!(&transfer.name, &name);
            prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
            prop_assert!(transfer.sequence.ends_with("\x1b\\"));

            let inner = transfer
                .sequence
                .strip_prefix("\x1b_G")
                .unwrap()
                .strip_suffix("\x1b\\")
                .unwrap();
            let (_, payload_b64) = inner.split_once(';').unwrap();
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(payload_b64)
                .unwrap();
            prop_assert_eq!(decoded, name.as_bytes());
        }

        #[test]
        fn shm_transfer_encode_rejects_invalid_names(
            image_id in 1u32..=u32::MAX,
            bad_name in prop_oneof![
                Just(String::new()),
                Just("/".to_owned()),
                "[a-z]{1,10}/[a-z]{1,10}",
                "[a-z]{256,270}",
                Just("bad\x00name".to_owned()),
                Just("bad\nname".to_owned()),
            ],
        ) {
            let id = NonZeroU32::new(image_id).unwrap();
            let err = ShmTransfer::encode(id, PixelFormat::Rgba, 16, 16, &bad_name).unwrap_err();
            prop_assert_eq!(err, FastpathError::InvalidShmName(bad_name));
        }

        #[test]
        fn frame_rect_validation_uses_exact_checked_bounds(
            image_id in 1u32..=u32::MAX,
            format in pixel_format_strategy(),
            root_w in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
            root_h in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
            x in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
            y in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
            width in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
            height in prop_oneof![0u32..=1024u32, (u32::MAX - 16)..=u32::MAX],
        ) {
            let id = NonZeroU32::new(image_id).unwrap();
            let rect = FrameRect { x, y, width, height };
            let expected_ok = width > 0
                && height > 0
                && x.checked_add(width).is_some_and(|end| end <= root_w)
                && y.checked_add(height).is_some_and(|end| end <= root_h);

            let res = encode_frame(id, format, root_w, root_h, rect, "AAAA");
            prop_assert_eq!(res.is_ok(), expected_ok);
            if let Ok(seq) = res {
                prop_assert!(seq.starts_with("\x1b_Ga=f,"));
                prop_assert!(seq.ends_with(";AAAA\x1b\\"));
            }
        }

        #[test]
        fn parse_placeholder_reply_roundtrips_and_never_panics(
            query_id in 1u32..=u32::MAX,
            other_id in 1u32..=u32::MAX,
            unicode in any::<bool>(),
            cursor in any::<bool>(),
            fuzz in prop::collection::vec(any::<u8>(), 0..256),
        ) {
            let qid = NonZeroU32::new(query_id).unwrap();
            let u_val = u8::from(unicode);
            let c_val = u8::from(cursor);
            let reply = format!("\x1b_Gi={query_id},e=T,U={u_val},C={c_val};OK\x1b\\");
            let parsed = parse_placeholder_reply(reply.as_bytes(), qid);
            prop_assert_eq!(
                parsed,
                Some(PlaceholderSupport {
                    unicode_placeholders: unicode,
                    unchanged_cursor: cursor,
                })
            );

            if other_id != query_id {
                let wrong = NonZeroU32::new(other_id).unwrap();
                prop_assert_eq!(parse_placeholder_reply(reply.as_bytes(), wrong), None);
            }

            let _ = parse_placeholder_reply(&fuzz, qid);
        }
    }
}

//! Producer-side touch gesture translation for the Android environment
//! (#1831 slice S3a; input event model design
//! `doc/2026-11-08T05-48-47Z_design_input_event_model`).
//!
//! Slice S2 defined the pointer model host-side: the `pointer` frame,
//! the per-environment refusal table, and the rule that an input event
//! is never silently dropped. Nothing produced those frames — no code
//! synthesized `long_press`, measured a release's `held_duration_ms`,
//! classified `is_click`, or mapped a touchscreen gesture onto the
//! model. This module is that producer for the environment the S3
//! proof-of-concept Android app speaks. It is a pure state machine
//! over raw touch samples in surface cells on a monotonic millisecond
//! clock, so the app shell and these tests drive it identically; the
//! shell maps device pixels to cells at its edge, owns the real
//! timers, and must call [`GestureTranslator::advance_time`] on its
//! timer so a stationary hold can synthesize `long_press`.
//!
//! The mapping is the design's Decision 2, implemented as written:
//! tap is `press` + `release` (the app derives the click from the
//! release's `is_click`), a stationary hold past the long-press
//! threshold synthesizes `long_press` — Android's right-click
//! equivalent — touch drag is the `press` / `drag_move` / `release`
//! sequence (one `drag_move` per cell change, in order), and pan/fling
//! is `scroll`. Gestures outside the v1 subset are refused explicitly,
//! producer-side, with the design's reasons, so the app can surface
//! the refusal instead of the user tapping and watching nothing
//! happen: a second simultaneous contact (`multi_touch_deferred`,
//! Decision 4), pinch (`gesture_not_in_subset`), stylus hover
//! (`hover_unsupported`), and a secondary button
//! (`no_secondary_button`).

use super::types::{
    ClientFrame, InputEnvironment, InputRefusalReason, PointerButton, PointerEvent,
};

/// Click threshold in milliseconds: a stationary release held for
/// less than this is classified a click. A project default named by
/// the design, not a platform standard.
pub(crate) const CLICK_THRESHOLD_MS: u64 = 250;

/// Long-press threshold in milliseconds: the Android platform
/// default, named by the design.
pub(crate) const LONG_PRESS_THRESHOLD_MS: u64 = 500;

/// The pointer id a contact-free `scroll` (pan/fling) names: the
/// model's primary pointer.
const PRIMARY_POINTER_ID: u32 = 0;

/// One raw touch sample at the Android producer's edge. Coordinates
/// are surface cells — the shell has already mapped device pixels —
/// and `at_ms` is the shell's monotonic clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchInput {
    /// A contact touched down.
    Down {
        /// The contact's id, unique within the producing connection.
        pointer_id: u32,
        /// Surface column.
        x: u16,
        /// Surface row.
        y: u16,
        /// The shell's monotonic clock, in milliseconds.
        at_ms: u64,
    },
    /// The active contact moved.
    Move {
        /// The contact's id.
        pointer_id: u32,
        /// Surface column.
        x: u16,
        /// Surface row.
        y: u16,
    },
    /// The active contact lifted.
    Up {
        /// The contact's id.
        pointer_id: u32,
        /// Surface column.
        x: u16,
        /// Surface row.
        y: u16,
        /// The shell's monotonic clock, in milliseconds.
        at_ms: u64,
    },
    /// The pointer stream was interrupted (OS gesture takeover,
    /// producer-side `pointercancel`).
    Cancel {
        /// The contact's id.
        pointer_id: u32,
    },
    /// A pan/fling delta not attached to a contact (the shell turns a
    /// fling's velocity into continued deltas, per the design).
    Pan {
        /// Surface column the scroll is over.
        x: u16,
        /// Surface row the scroll is over.
        y: u16,
        /// Column delta.
        dx: i64,
        /// Row delta.
        dy: i64,
    },
    /// A pinch gesture started: outside the v1 subset.
    PinchStart,
    /// A stylus hover sample: Android refuses hover in the model.
    StylusHover {
        /// Surface column.
        x: u16,
        /// Surface row.
        y: u16,
    },
    /// A secondary (right) button press: Android has no secondary
    /// button; `long_press` is its equivalent.
    SecondaryDown {
        /// Surface column.
        x: u16,
        /// Surface row.
        y: u16,
    },
}

/// One output of the translator, in the order the shell must act on
/// it.
#[derive(Debug)]
pub(crate) enum GestureOutput {
    /// A wire frame for the host.
    Frame(ClientFrame),
    /// A gesture the v1 subset refuses, surfaced producer-side with
    /// the design's reason. `gesture` names what was refused in the
    /// design's vocabulary.
    Refused {
        gesture: &'static str,
        reason: InputRefusalReason,
    },
}

/// The press currently in flight, if any. v1 guarantees only the
/// primary pointer (design Decision 4), so at most one press is ever
/// active.
#[derive(Clone, Copy, Debug)]
struct ActivePress {
    pointer_id: u32,
    down_x: u16,
    down_y: u16,
    last_x: u16,
    last_y: u16,
    down_at_ms: u64,
    moved: bool,
    long_press_sent: bool,
}

/// Translates raw Android touch samples into pointer frames. The
/// Android shell bridge drives it through [`AndroidGestures`] (slice
/// S3d); the translation contract is proven by the tests below.
#[derive(Clone, Debug)]
pub(crate) struct GestureTranslator {
    click_threshold_ms: u64,
    long_press_threshold_ms: u64,
    active: Option<ActivePress>,
}

impl Default for GestureTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl GestureTranslator {
    /// A translator with the design's default thresholds.
    pub(crate) fn new() -> Self {
        Self::with_thresholds(CLICK_THRESHOLD_MS, LONG_PRESS_THRESHOLD_MS)
    }

    /// A translator with explicit thresholds (the shell may adopt
    /// platform-reported values; the defaults are the design's).
    pub(crate) fn with_thresholds(click_threshold_ms: u64, long_press_threshold_ms: u64) -> Self {
        Self {
            click_threshold_ms,
            long_press_threshold_ms,
            active: None,
        }
    }

    /// Feed one raw touch sample; returns the frames and refusals it
    /// produces, in order (usually zero or one).
    pub(crate) fn handle(&mut self, input: TouchInput) -> Vec<GestureOutput> {
        match input {
            TouchInput::Down {
                pointer_id,
                x,
                y,
                at_ms,
            } => {
                if self.active.is_some() {
                    // Decision 4: v1 guarantees only the primary
                    // pointer; a second simultaneous contact is
                    // refused, never merged into the active press.
                    return vec![GestureOutput::Refused {
                        gesture: "press",
                        reason: InputRefusalReason::MultiTouchDeferred,
                    }];
                }
                self.active = Some(ActivePress {
                    pointer_id,
                    down_x: x,
                    down_y: y,
                    last_x: x,
                    last_y: y,
                    down_at_ms: at_ms,
                    moved: false,
                    long_press_sent: false,
                });
                vec![GestureOutput::Frame(pointer_frame(
                    PointerEvent::Press,
                    pointer_id,
                    x,
                    y,
                ))]
            }
            TouchInput::Move { pointer_id, x, y } => {
                let Some(active) = self.active.as_mut() else {
                    return Vec::new();
                };
                if active.pointer_id != pointer_id || (x == active.last_x && y == active.last_y) {
                    // A non-active contact's motion belongs to a
                    // contact v1 already refused; a same-cell move
                    // changes nothing. Neither is an event.
                    return Vec::new();
                }
                active.last_x = x;
                active.last_y = y;
                active.moved = true;
                vec![GestureOutput::Frame(pointer_frame(
                    PointerEvent::DragMove,
                    pointer_id,
                    x,
                    y,
                ))]
            }
            TouchInput::Up {
                pointer_id,
                x,
                y,
                at_ms,
            } => {
                let Some(active) = self.active else {
                    return Vec::new();
                };
                // A late release from an earlier contact can carry the
                // reused pointer ID. It cannot end a press that started later.
                if active.pointer_id != pointer_id || at_ms < active.down_at_ms {
                    return Vec::new();
                }
                self.active = None;
                // The producer measures the hold and resolves the
                // click classification so replay derives the same
                // click semantic without a wall clock (design
                // Decision 3). The classification bands are
                // exhaustive: a stationary hold at or past the click
                // threshold but below the long-press threshold is a
                // deliberate slow press — a plain release, not a
                // click and not a long press.
                let held_duration_ms = at_ms.saturating_sub(active.down_at_ms);
                // A platform may coalesce intermediate motion. The release
                // cell must still match the start cell to count as a tap.
                let is_click = !active.moved
                    && (x, y) == (active.down_x, active.down_y)
                    && held_duration_ms < self.click_threshold_ms;
                vec![GestureOutput::Frame(ClientFrame::Pointer {
                    event: PointerEvent::Release,
                    environment: InputEnvironment::Android,
                    pointer_id,
                    x,
                    y,
                    button: Some(PointerButton::Primary),
                    held_duration_ms: Some(held_duration_ms),
                    is_click: Some(is_click),
                    dx: None,
                    dy: None,
                    screen_revision: None,
                })]
            }
            TouchInput::Cancel { pointer_id } => {
                let Some(active) = self.active else {
                    return Vec::new();
                };
                if active.pointer_id != pointer_id {
                    return Vec::new();
                }
                self.active = None;
                vec![GestureOutput::Frame(pointer_frame(
                    PointerEvent::Cancel,
                    pointer_id,
                    active.last_x,
                    active.last_y,
                ))]
            }
            TouchInput::Pan { x, y, dx, dy } => vec![GestureOutput::Frame(ClientFrame::Pointer {
                event: PointerEvent::Scroll,
                environment: InputEnvironment::Android,
                pointer_id: PRIMARY_POINTER_ID,
                x,
                y,
                button: None,
                held_duration_ms: None,
                is_click: None,
                dx: Some(dx),
                dy: Some(dy),
                screen_revision: None,
            })],
            TouchInput::PinchStart => vec![GestureOutput::Refused {
                gesture: "pinch",
                reason: InputRefusalReason::GestureNotInSubset,
            }],
            TouchInput::StylusHover { .. } => vec![GestureOutput::Refused {
                gesture: "hover",
                reason: InputRefusalReason::HoverUnsupported,
            }],
            TouchInput::SecondaryDown { .. } => vec![GestureOutput::Refused {
                gesture: "secondary_press",
                reason: InputRefusalReason::NoSecondaryButton,
            }],
        }
    }

    /// Advance the producer's clock. A press that has stayed in its
    /// cell for the long-press threshold synthesizes `long_press`
    /// exactly once; the shell calls this on its timer while a press
    /// is open.
    pub(crate) fn advance_time(&mut self, now_ms: u64) -> Vec<GestureOutput> {
        let Some(active) = self.active.as_mut() else {
            return Vec::new();
        };
        if active.moved || active.long_press_sent {
            return Vec::new();
        }
        if now_ms.saturating_sub(active.down_at_ms) < self.long_press_threshold_ms {
            return Vec::new();
        }
        active.long_press_sent = true;
        vec![GestureOutput::Frame(pointer_frame(
            PointerEvent::LongPress,
            active.pointer_id,
            active.down_x,
            active.down_y,
        ))]
    }

    /// The producer is going away. A press still open ends with a
    /// synthesized `cancel`, so no pressed state can leak into
    /// replay; if the connection drops before this frame flushes,
    /// the host synthesizes the same `cancel` for the disconnect —
    /// whichever arrives first ends the gesture.
    pub(crate) fn disconnect(&mut self) -> Vec<GestureOutput> {
        let Some(active) = self.active.take() else {
            return Vec::new();
        };
        vec![GestureOutput::Frame(pointer_frame(
            PointerEvent::Cancel,
            active.pointer_id,
            active.last_x,
            active.last_y,
        ))]
    }
}

/// A pointer frame carrying only the fields every activation event
/// shares; `release` and `scroll` add their own fields at their
/// construction sites.
fn pointer_frame(event: PointerEvent, pointer_id: u32, x: u16, y: u16) -> ClientFrame {
    ClientFrame::Pointer {
        event,
        environment: InputEnvironment::Android,
        pointer_id,
        x,
        y,
        button: None,
        held_duration_ms: None,
        is_click: None,
        dx: None,
        dy: None,
        screen_revision: None,
    }
}

/// One output of [`AndroidGestures`]: a pointer frame for the host, as
/// the JSON the shell contract checks, or a gesture the v1 subset
/// refuses producer-side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AndroidGestureOutput {
    /// A `pointer` client frame to send, in order.
    Frame(serde_json::Value),
    /// A gesture outside the v1 subset. `gesture` and `reason` use the
    /// design's vocabulary (for example `pinch` and
    /// `gesture_not_in_subset`), the same names a host refusal uses.
    Refused {
        /// The refused gesture.
        gesture: &'static str,
        /// The design's refusal reason, in its wire spelling.
        reason: String,
    },
}

/// The Android gesture translator for the app shell bridge (#1831
/// slice S3d).
///
/// It wraps the crate's translator so the shell turns raw touch
/// samples into the same frames the design specifies: tap, drag,
/// long press, cancel and scroll, with a second contact, pinch, stylus
/// hover and a secondary button refused by name. The shell owns the
/// clock: it stamps each `Down` and `Up` and calls
/// [`Self::advance_time`] on a timer while a press is open.
#[derive(Clone, Debug, Default)]
pub struct AndroidGestures {
    translator: GestureTranslator,
}

impl AndroidGestures {
    /// A translator with the design's default thresholds.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one raw touch sample.
    pub fn handle(&mut self, input: TouchInput) -> Vec<AndroidGestureOutput> {
        public_outputs(self.translator.handle(input))
    }

    /// Advance the shell's clock, which can synthesize `long_press`.
    pub fn advance_time(&mut self, now_ms: u64) -> Vec<AndroidGestureOutput> {
        public_outputs(self.translator.advance_time(now_ms))
    }

    /// End any open press with a `cancel` before the session closes.
    pub fn disconnect(&mut self) -> Vec<AndroidGestureOutput> {
        public_outputs(self.translator.disconnect())
    }
}

fn public_outputs(outputs: Vec<GestureOutput>) -> Vec<AndroidGestureOutput> {
    outputs
        .into_iter()
        .filter_map(|output| match output {
            GestureOutput::Frame(frame) => {
                pointer_frame_json(&frame).map(AndroidGestureOutput::Frame)
            }
            GestureOutput::Refused { gesture, reason } => Some(AndroidGestureOutput::Refused {
                gesture,
                reason: serde_json::to_value(reason)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            }),
        })
        .collect()
}

/// The wire JSON of a translator frame. The translator only emits
/// `pointer` frames, and `ClientFrame` is not `Serialize`, so the
/// frame is written out field by field with the contract's optional
/// fields left out when absent.
fn pointer_frame_json(frame: &ClientFrame) -> Option<serde_json::Value> {
    let ClientFrame::Pointer {
        event,
        environment,
        pointer_id,
        x,
        y,
        button,
        held_duration_ms,
        is_click,
        dx,
        dy,
        screen_revision,
    } = frame
    else {
        return None;
    };
    let mut json = serde_json::json!({
        "type": "pointer",
        "event": event,
        "environment": environment,
        "pointer_id": pointer_id,
        "x": x,
        "y": y,
    });
    let optional = [
        ("button", button.map(|button| serde_json::json!(button))),
        (
            "held_duration_ms",
            held_duration_ms.map(|ms| serde_json::json!(ms)),
        ),
        ("is_click", is_click.map(|click| serde_json::json!(click))),
        ("dx", dx.map(|dx| serde_json::json!(dx))),
        ("dy", dy.map(|dy| serde_json::json!(dy))),
        (
            "screen_revision",
            screen_revision.map(|rev| serde_json::json!(rev)),
        ),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            json[key] = value;
        }
    }
    Some(json)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// The fields of one pointer frame, destructured for assertion.
    /// Every frame this translator emits must name the Android
    /// environment — that is asserted here, once, for all tests.
    #[allow(clippy::type_complexity)]
    fn pointer_fields(
        frame: ClientFrame,
    ) -> (
        PointerEvent,
        u32,
        u16,
        u16,
        Option<PointerButton>,
        Option<u64>,
        Option<bool>,
        Option<i64>,
        Option<i64>,
    ) {
        match frame {
            ClientFrame::Pointer {
                event,
                environment,
                pointer_id,
                x,
                y,
                button,
                held_duration_ms,
                is_click,
                dx,
                dy,
                ..
            } => {
                assert_eq!(environment, InputEnvironment::Android);
                (
                    event,
                    pointer_id,
                    x,
                    y,
                    button,
                    held_duration_ms,
                    is_click,
                    dx,
                    dy,
                )
            }
            other => panic!("expected a pointer frame, got {other:?}"),
        }
    }

    fn only_frame(outputs: Vec<GestureOutput>) -> ClientFrame {
        assert_eq!(outputs.len(), 1, "expected one output, got {outputs:?}");
        match outputs.into_iter().next().unwrap() {
            GestureOutput::Frame(frame) => frame,
            other => panic!("expected a frame, got {other:?}"),
        }
    }

    fn only_refusal(outputs: Vec<GestureOutput>) -> (&'static str, InputRefusalReason) {
        assert_eq!(outputs.len(), 1, "expected one output, got {outputs:?}");
        match outputs.into_iter().next().unwrap() {
            GestureOutput::Refused { gesture, reason } => (gesture, reason),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn down(translator: &mut GestureTranslator, pointer_id: u32, x: u16, y: u16, at_ms: u64) {
        let frame = only_frame(translator.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms,
        }));
        let (event, id, fx, fy, ..) = pointer_fields(frame);
        assert_eq!((event, id, fx, fy), (PointerEvent::Press, pointer_id, x, y));
    }

    // Oracle: design Decision 2 — tap is press + release, and the
    // app derives click from the release's is_click.
    #[test]
    fn tap_is_press_then_release_classified_as_click() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 3, 4, 1_000);
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 3,
            y: 4,
            at_ms: 1_100,
        }));
        let (event, _, x, y, button, held, is_click, ..) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::Release);
        assert_eq!((x, y), (3, 4));
        assert_eq!(button, Some(PointerButton::Primary));
        assert_eq!(held, Some(100));
        assert_eq!(is_click, Some(true));
    }

    #[test]
    fn release_in_a_different_cell_without_a_move_is_not_a_click() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 7, 3, 4, 1_000);
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 7,
            x: 4,
            y: 4,
            at_ms: 1_100,
        }));
        let (event, id, x, y, button, held, is_click, ..) = pointer_fields(frame);
        assert_eq!((event, id, x, y), (PointerEvent::Release, 7, 4, 4));
        assert_eq!(button, Some(PointerButton::Primary));
        assert_eq!(held, Some(100));
        assert_eq!(is_click, Some(false));
    }

    #[test]
    fn delayed_lift_with_reused_pointer_id_does_not_end_the_new_press() {
        let mut translator = GestureTranslator::new();
        let lift = |at_ms| TouchInput::Up {
            pointer_id: 7,
            x: 3,
            y: 4,
            at_ms,
        };
        down(&mut translator, 7, 3, 4, 100);
        let (_, _, _, _, _, held, is_click, ..) =
            pointer_fields(only_frame(translator.handle(lift(120))));
        assert_eq!((held, is_click), (Some(20), Some(true)));

        down(&mut translator, 7, 3, 4, 200);
        assert!(translator.handle(lift(120)).is_empty());
        let (event, id, x, y, _, held, is_click, ..) =
            pointer_fields(only_frame(translator.handle(lift(200))));
        assert_eq!((event, id, x, y), (PointerEvent::Release, 7, 3, 4));
        assert_eq!((held, is_click), (Some(0), Some(true)));
    }

    // Oracle: design "The common core" — the click band is
    // exhaustive; a release at exactly the click threshold is not a
    // click.
    #[test]
    fn release_at_the_click_threshold_is_not_a_click() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 1, 1, 0);
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 1,
            y: 1,
            at_ms: CLICK_THRESHOLD_MS,
        }));
        let (_, _, _, _, _, held, is_click, ..) = pointer_fields(frame);
        assert_eq!(held, Some(CLICK_THRESHOLD_MS));
        assert_eq!(is_click, Some(false));
    }

    // Oracle: design "The common core" — a stationary hold between
    // the click and long-press thresholds is a deliberate slow press:
    // a plain release, not a click and not a long press.
    #[test]
    fn slow_press_band_is_a_plain_release() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 2, 2, 0);
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 2,
            y: 2,
            at_ms: 300,
        }));
        let (event, _, _, _, _, held, is_click, ..) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::Release);
        assert_eq!(held, Some(300));
        assert_eq!(is_click, Some(false));
    }

    // Oracle: design Decision 2 — long press (>= 500 ms, no move) is
    // its own synthesized event, delivered once.
    #[test]
    fn stationary_hold_synthesizes_long_press_at_the_threshold() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 5, 5, 0);
        assert!(translator.advance_time(499).is_empty());
        let frame = only_frame(translator.advance_time(500));
        let (event, _, x, y, ..) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::LongPress);
        assert_eq!((x, y), (5, 5));
        // Exactly once, and the gesture still ends with a release
        // whose classification is not a click.
        assert!(translator.advance_time(900).is_empty());
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 5,
            y: 5,
            at_ms: 1_000,
        }));
        let (_, _, _, _, _, held, is_click, ..) = pointer_fields(frame);
        assert_eq!(held, Some(1_000));
        assert_eq!(is_click, Some(false));
    }

    // Oracle: design Decision 2 — long press requires no move; a
    // press that became a drag never synthesizes one.
    #[test]
    fn movement_before_the_threshold_suppresses_long_press() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 1, 1, 0);
        let _ = only_frame(translator.handle(TouchInput::Move {
            pointer_id: 0,
            x: 2,
            y: 1,
        }));
        assert!(translator.advance_time(600).is_empty());
    }

    // Oracle: design "The common core" — a drag is delivered as
    // press, one drag_move per cell change in order, and release.
    #[test]
    fn drag_emits_one_drag_move_per_cell_change_in_order() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 1, 1, 0);
        // Same-cell motion is not a move.
        assert!(
            translator
                .handle(TouchInput::Move {
                    pointer_id: 0,
                    x: 1,
                    y: 1
                })
                .is_empty()
        );
        let frame = only_frame(translator.handle(TouchInput::Move {
            pointer_id: 0,
            x: 2,
            y: 1,
        }));
        let (event, _, x, y, ..) = pointer_fields(frame);
        assert_eq!((event, x, y), (PointerEvent::DragMove, 2, 1));
        let frame = only_frame(translator.handle(TouchInput::Move {
            pointer_id: 0,
            x: 2,
            y: 3,
        }));
        let (event, _, x, y, ..) = pointer_fields(frame);
        assert_eq!((event, x, y), (PointerEvent::DragMove, 2, 3));
        // A release after motion is never a click.
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 2,
            y: 3,
            at_ms: 120,
        }));
        let (_, _, _, _, _, _, is_click, ..) = pointer_fields(frame);
        assert_eq!(is_click, Some(false));
    }

    // Oracle: design Decision 2 — pan/fling maps to scroll with the
    // deltas carried on the frame.
    #[test]
    fn pan_emits_scroll_with_deltas() {
        let mut translator = GestureTranslator::new();
        let frame = only_frame(translator.handle(TouchInput::Pan {
            x: 5,
            y: 5,
            dx: 0,
            dy: -3,
        }));
        let (event, pointer_id, x, y, _, _, _, dx, dy) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::Scroll);
        assert_eq!(pointer_id, PRIMARY_POINTER_ID);
        assert_eq!((x, y), (5, 5));
        assert_eq!((dx, dy), (Some(0), Some(-3)));
    }

    // Oracle: design Decision 4 — a second simultaneous contact is
    // refused multi_touch_deferred; the primary press is undisturbed.
    #[test]
    fn second_contact_is_refused_and_the_primary_press_survives() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 1, 1, 0);
        let (gesture, reason) = only_refusal(translator.handle(TouchInput::Down {
            pointer_id: 1,
            x: 6,
            y: 6,
            at_ms: 10,
        }));
        assert_eq!(gesture, "press");
        assert_eq!(reason, InputRefusalReason::MultiTouchDeferred);
        // The refused contact's motion and lift produce nothing.
        assert!(
            translator
                .handle(TouchInput::Move {
                    pointer_id: 1,
                    x: 7,
                    y: 6
                })
                .is_empty()
        );
        assert!(
            translator
                .handle(TouchInput::Up {
                    pointer_id: 1,
                    x: 7,
                    y: 6,
                    at_ms: 50
                })
                .is_empty()
        );
        // The primary press still completes as a click.
        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 0,
            x: 1,
            y: 1,
            at_ms: 60,
        }));
        let (_, _, _, _, _, _, is_click, ..) = pointer_fields(frame);
        assert_eq!(is_click, Some(true));
    }

    #[test]
    fn test_refused_contact_does_not_reset_the_primary_long_press() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 7, 5, 5, 100);
        let (gesture, reason) = only_refusal(translator.handle(TouchInput::Down {
            pointer_id: 8,
            x: 9,
            y: 9,
            at_ms: 450,
        }));
        assert_eq!(gesture, "press");
        assert_eq!(reason, InputRefusalReason::MultiTouchDeferred);
        assert!(
            translator
                .handle(TouchInput::Cancel { pointer_id: 8 })
                .is_empty()
        );
        assert!(translator.advance_time(599).is_empty());

        let frame = only_frame(translator.advance_time(600));
        let (event, id, x, y, ..) = pointer_fields(frame);
        assert_eq!((event, id, x, y), (PointerEvent::LongPress, 7, 5, 5));
        assert!(translator.advance_time(900).is_empty());

        let frame = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 7,
            x: 5,
            y: 5,
            at_ms: 901,
        }));
        let (event, id, x, y, _, held, is_click, ..) = pointer_fields(frame);
        assert_eq!((event, id, x, y), (PointerEvent::Release, 7, 5, 5));
        assert_eq!(held, Some(801));
        assert_eq!(is_click, Some(false));
    }

    #[test]
    fn refused_contact_cannot_resume_or_release_a_fresh_press() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 7, 1, 1, 0);
        assert_eq!(
            only_refusal(translator.handle(TouchInput::Down {
                pointer_id: 8,
                x: 9,
                y: 9,
                at_ms: 10,
            })),
            ("press", InputRefusalReason::MultiTouchDeferred)
        );
        let release = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 7,
            x: 1,
            y: 1,
            at_ms: 20,
        }));
        let (event, id, ..) = pointer_fields(release);
        assert_eq!((event, id), (PointerEvent::Release, 7));

        assert!(
            translator
                .handle(TouchInput::Move {
                    pointer_id: 8,
                    x: 10,
                    y: 9,
                })
                .is_empty()
        );
        down(&mut translator, 9, 4, 4, 30);
        assert!(
            translator
                .handle(TouchInput::Up {
                    pointer_id: 8,
                    x: 10,
                    y: 9,
                    at_ms: 40,
                })
                .is_empty(),
            "refused contact released the fresh press"
        );
        let release = only_frame(translator.handle(TouchInput::Up {
            pointer_id: 9,
            x: 4,
            y: 4,
            at_ms: 50,
        }));
        let (event, id, _, _, _, held, is_click, ..) = pointer_fields(release);
        assert_eq!(
            (event, id, held, is_click),
            (PointerEvent::Release, 9, Some(20), Some(true))
        );
    }

    // Oracle: design refusal table — pinch is refused
    // gesture_not_in_subset in the Android column.
    #[test]
    fn pinch_is_refused_gesture_not_in_subset() {
        let mut translator = GestureTranslator::new();
        let (gesture, reason) = only_refusal(translator.handle(TouchInput::PinchStart));
        assert_eq!(gesture, "pinch");
        assert_eq!(reason, InputRefusalReason::GestureNotInSubset);
    }

    // Oracle: design refusal table — Android hover is refused
    // hover_unsupported.
    #[test]
    fn stylus_hover_is_refused_hover_unsupported() {
        let mut translator = GestureTranslator::new();
        let (gesture, reason) =
            only_refusal(translator.handle(TouchInput::StylusHover { x: 1, y: 1 }));
        assert_eq!(gesture, "hover");
        assert_eq!(reason, InputRefusalReason::HoverUnsupported);
    }

    // Oracle: design Decision 2 — Android has no right click; a
    // secondary press is refused no_secondary_button and long_press
    // is the equivalent.
    #[test]
    fn secondary_down_is_refused_no_secondary_button() {
        let mut translator = GestureTranslator::new();
        let (gesture, reason) =
            only_refusal(translator.handle(TouchInput::SecondaryDown { x: 1, y: 1 }));
        assert_eq!(gesture, "secondary_press");
        assert_eq!(reason, InputRefusalReason::NoSecondaryButton);
    }

    // Oracle: design "The common core" — cancel ends the gesture and
    // is never a click; nothing of the press remains afterwards.
    #[test]
    fn cancel_ends_the_gesture() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 4, 4, 0);
        let _ = only_frame(translator.handle(TouchInput::Move {
            pointer_id: 0,
            x: 5,
            y: 4,
        }));
        let frame = only_frame(translator.handle(TouchInput::Cancel { pointer_id: 0 }));
        let (event, _, x, y, ..) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::Cancel);
        // The cancel lands at the last known cell.
        assert_eq!((x, y), (5, 4));
        assert!(
            translator
                .handle(TouchInput::Up {
                    pointer_id: 0,
                    x: 5,
                    y: 4,
                    at_ms: 80
                })
                .is_empty()
        );
    }

    // Oracle: design "The common core" — when a producer disconnects
    // with a press still open, a cancel ends the gesture so no
    // pressed state can leak into replay.
    #[test]
    fn disconnect_with_an_open_press_synthesizes_cancel() {
        let mut translator = GestureTranslator::new();
        down(&mut translator, 0, 2, 2, 0);
        let frame = only_frame(translator.disconnect());
        let (event, _, x, y, ..) = pointer_fields(frame);
        assert_eq!(event, PointerEvent::Cancel);
        assert_eq!((x, y), (2, 2));
        assert!(translator.disconnect().is_empty());
    }

    fn frames(outputs: Vec<AndroidGestureOutput>) -> Vec<serde_json::Value> {
        outputs
            .into_iter()
            .map(|output| match output {
                AndroidGestureOutput::Frame(frame) => frame,
                AndroidGestureOutput::Refused { gesture, reason } => {
                    panic!("expected a frame, got a refused {gesture} ({reason})")
                }
            })
            .collect()
    }

    /// The public face emits the design's frames as JSON the shell
    /// contract accepts in the joined phase: a drag, a long press and
    /// a scroll, each frame checked by the contract oracle.
    #[test]
    fn android_gestures_emit_contract_valid_pointer_frames() {
        use crate::shell_contract::{Phase, ShellContract};
        let contract = ShellContract::embedded().unwrap();
        let mut gestures = AndroidGestures::new();
        let mut sent = Vec::new();
        sent.extend(frames(gestures.handle(TouchInput::Down {
            pointer_id: 0,
            x: 1,
            y: 1,
            at_ms: 1_000,
        })));
        sent.extend(frames(gestures.handle(TouchInput::Move {
            pointer_id: 0,
            x: 2,
            y: 1,
        })));
        sent.extend(frames(gestures.handle(TouchInput::Up {
            pointer_id: 0,
            x: 2,
            y: 1,
            at_ms: 1_400,
        })));
        sent.extend(frames(gestures.handle(TouchInput::Down {
            pointer_id: 0,
            x: 3,
            y: 0,
            at_ms: 2_000,
        })));
        sent.extend(frames(gestures.advance_time(2_600)));
        sent.extend(frames(gestures.handle(TouchInput::Up {
            pointer_id: 0,
            x: 3,
            y: 0,
            at_ms: 2_700,
        })));
        sent.extend(frames(gestures.handle(TouchInput::Pan {
            x: 0,
            y: 0,
            dx: 0,
            dy: -2,
        })));
        let events: Vec<&str> = sent
            .iter()
            .map(|frame| frame["event"].as_str().unwrap())
            .collect();
        assert_eq!(
            events,
            [
                "press",
                "drag_move",
                "release",
                "press",
                "long_press",
                "release",
                "scroll"
            ]
        );
        for frame in &sent {
            assert_eq!(frame["environment"], "android");
            assert_eq!(
                contract.check_client_frame(frame, Phase::Joined).unwrap(),
                "pointer",
                "contract rejects {frame}"
            );
        }
        assert_eq!(
            sent[2]["is_click"], false,
            "a drag's release is not a click"
        );
        assert_eq!(sent[2]["held_duration_ms"], 400);
        assert_eq!(sent[6]["dy"], -2);
        assert!(sent[0].get("button").is_none(), "absent fields stay absent");
    }

    #[test]
    fn android_gestures_name_refusals_in_wire_spelling() {
        let mut gestures = AndroidGestures::new();
        assert_eq!(
            gestures.handle(TouchInput::PinchStart),
            [AndroidGestureOutput::Refused {
                gesture: "pinch",
                reason: "gesture_not_in_subset".to_owned(),
            }]
        );
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: 0,
            x: 0,
            y: 0,
            at_ms: 0,
        });
        assert_eq!(
            gestures.handle(TouchInput::Down {
                pointer_id: 1,
                x: 1,
                y: 0,
                at_ms: 10,
            }),
            [AndroidGestureOutput::Refused {
                gesture: "press",
                reason: "multi_touch_deferred".to_owned(),
            }]
        );
        let cancel = frames(gestures.disconnect());
        assert_eq!(cancel.len(), 1);
        assert_eq!(cancel[0]["event"], "cancel");
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn arb_touch_input() -> impl Strategy<Value = TouchInput> {
        prop_oneof![
            (0u32..4, any::<u16>(), any::<u16>(), 0u64..10_000).prop_map(
                |(pointer_id, x, y, at_ms)| TouchInput::Down {
                    pointer_id,
                    x,
                    y,
                    at_ms,
                }
            ),
            (0u32..4, any::<u16>(), any::<u16>()).prop_map(|(pointer_id, x, y)| TouchInput::Move {
                pointer_id,
                x,
                y,
            }),
            (0u32..4, any::<u16>(), any::<u16>(), 0u64..10_000).prop_map(
                |(pointer_id, x, y, at_ms)| TouchInput::Up {
                    pointer_id,
                    x,
                    y,
                    at_ms,
                }
            ),
            (0u32..4).prop_map(|pointer_id| TouchInput::Cancel { pointer_id }),
            (any::<u16>(), any::<u16>(), -1000i64..1000, -1000i64..1000).prop_map(
                |(x, y, dx, dy)| TouchInput::Pan { x, y, dx, dy }
            ),
            Just(TouchInput::PinchStart),
            (any::<u16>(), any::<u16>()).prop_map(|(x, y)| TouchInput::StylusHover { x, y }),
            (any::<u16>(), any::<u16>()).prop_map(|(x, y)| TouchInput::SecondaryDown { x, y }),
        ]
    }

    proptest! {
        #[test]
        fn prop_arbitrary_touch_sequence_never_panics_and_disconnect_is_idempotent(
            inputs in prop::collection::vec(arb_touch_input(), 0..64),
            ticks in prop::collection::vec(0u64..20_000, 0..16),
        ) {
            let mut gestures = AndroidGestures::new();
            for (idx, input) in inputs.into_iter().enumerate() {
                for out in gestures.handle(input) {
                    match out {
                        AndroidGestureOutput::Frame(val) => {
                            prop_assert_eq!(val.get("type").and_then(|v| v.as_str()), Some("pointer"));
                            prop_assert_eq!(
                                val.get("environment").and_then(|v| v.as_str()),
                                Some("android")
                            );
                        }
                        AndroidGestureOutput::Refused { gesture, reason } => {
                            prop_assert!(!gesture.is_empty());
                            prop_assert!(!reason.is_empty());
                        }
                    }
                }
                if let Some(&now_ms) = ticks.get(idx) {
                    let _ = gestures.advance_time(now_ms);
                }
            }
            let _ = gestures.disconnect();
            prop_assert!(gestures.disconnect().is_empty());
        }

        #[test]
        fn prop_stationary_release_click_band_matches_threshold(
            pointer_id in any::<u32>(),
            x in any::<u16>(),
            y in any::<u16>(),
            click_threshold_ms in 0u64..2_000,
            long_press_threshold_ms in 0u64..2_000,
            down_at_ms in 0u64..100_000,
            held_ms in 0u64..5_000,
        ) {
            let mut tr = GestureTranslator::with_thresholds(click_threshold_ms, long_press_threshold_ms);
            let _ = tr.handle(TouchInput::Down {
                pointer_id,
                x,
                y,
                at_ms: down_at_ms,
            });
            let up_at_ms = down_at_ms.saturating_add(held_ms);
            let outs = tr.handle(TouchInput::Up {
                pointer_id,
                x,
                y,
                at_ms: up_at_ms,
            });
            prop_assert_eq!(outs.len(), 1);
            match &outs[0] {
                GestureOutput::Frame(ClientFrame::Pointer {
                    event: PointerEvent::Release,
                    held_duration_ms: Some(duration),
                    is_click: Some(is_click),
                    ..
                }) => {
                    prop_assert_eq!(*duration, up_at_ms.saturating_sub(down_at_ms));
                    prop_assert_eq!(*is_click, *duration < click_threshold_ms);
                }
                other => prop_assert!(false, "expected Release frame, got {other:?}"),
            }
        }

        #[test]
        fn prop_coalesced_cell_mismatch_never_classifies_as_click(
            pointer_id in any::<u32>(),
            x0 in any::<u16>(),
            y0 in any::<u16>(),
            x1 in any::<u16>(),
            y1 in any::<u16>(),
            down_at_ms in 0u64..10_000,
            held_ms in 0u64..CLICK_THRESHOLD_MS,
        ) {
            prop_assume!((x0, y0) != (x1, y1));
            let mut tr = GestureTranslator::new();
            let _ = tr.handle(TouchInput::Down {
                pointer_id,
                x: x0,
                y: y0,
                at_ms: down_at_ms,
            });
            let outs = tr.handle(TouchInput::Up {
                pointer_id,
                x: x1,
                y: y1,
                at_ms: down_at_ms.saturating_add(held_ms),
            });
            prop_assert_eq!(outs.len(), 1);
            match &outs[0] {
                GestureOutput::Frame(ClientFrame::Pointer {
                    event: PointerEvent::Release,
                    is_click: Some(is_click),
                    ..
                }) => prop_assert!(!*is_click),
                other => prop_assert!(false, "expected Release frame, got {other:?}"),
            }
        }

        #[test]
        fn prop_long_press_synthesized_at_most_once_when_stationary(
            pointer_id in any::<u32>(),
            x in any::<u16>(),
            y in any::<u16>(),
            down_at_ms in 0u64..10_000,
            threshold in 1u64..2_000,
            probe_offsets in prop::collection::vec(0u64..4_000, 1..20),
        ) {
            let mut tr = GestureTranslator::with_thresholds(CLICK_THRESHOLD_MS, threshold);
            let _ = tr.handle(TouchInput::Down {
                pointer_id,
                x,
                y,
                at_ms: down_at_ms,
            });
            let mut long_press_count = 0usize;
            let mut reached_threshold = false;
            for offset in probe_offsets {
                let now_ms = down_at_ms.saturating_add(offset);
                if now_ms.saturating_sub(down_at_ms) >= threshold {
                    reached_threshold = true;
                }
                let outs = tr.advance_time(now_ms);
                long_press_count += outs.len();
            }
            prop_assert_eq!(long_press_count, usize::from(reached_threshold));
        }

        #[test]
        fn prop_second_simultaneous_contact_refused_without_corrupting_active(
            p1 in any::<u32>(),
            p2 in any::<u32>(),
            x1 in any::<u16>(),
            y1 in any::<u16>(),
            x2 in any::<u16>(),
            y2 in any::<u16>(),
        ) {
            let mut tr = GestureTranslator::new();
            let _ = tr.handle(TouchInput::Down {
                pointer_id: p1,
                x: x1,
                y: y1,
                at_ms: 100,
            });
            let refused = tr.handle(TouchInput::Down {
                pointer_id: p2,
                x: x2,
                y: y2,
                at_ms: 110,
            });
            prop_assert_eq!(refused.len(), 1);
            prop_assert!(matches!(
                refused[0],
                GestureOutput::Refused {
                    gesture: "press",
                    reason: InputRefusalReason::MultiTouchDeferred,
                }
            ), "expected MultiTouchDeferred refusal"));
            let cancel = tr.disconnect();
            prop_assert_eq!(cancel.len(), 1);
            match &cancel[0] {
                GestureOutput::Frame(ClientFrame::Pointer {
                    event: PointerEvent::Cancel,
                    pointer_id,
                    x,
                    y,
                    ..
                }) => {
                    prop_assert_eq!(*pointer_id, p1);
                    prop_assert_eq!(*x, x1);
                    prop_assert_eq!(*y, y1);
                }
                other => prop_assert!(false, "expected Cancel for p1, got {other:?}"),
            }
        }
    }
}

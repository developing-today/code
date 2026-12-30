//! Cross-module property-based integration tests for `world_session::gesture`,
//! `world_session::graph_zoom`, and `world_session::tilt` (Refs #20785).

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{
    AndroidGestureOutput, AndroidGestures, AngularRateSample, AngularRateSampleError, TouchInput,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn tap_and_long_press_clock_boundaries_preserve_pointer_frame_invariants(
        pointer_id in 0_u32..64,
        x in 0_u16..512,
        y in 0_u16..512,
        start_ms in 0_u64..100_000,
        hold_ms in 0_u64..1_000,
    ) {
        let mut gestures = AndroidGestures::new();
        let down = gestures.handle(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms: start_ms,
        });
        prop_assert_eq!(down.len(), 1);
        match &down[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["type"].as_str(), Some("pointer"));
                prop_assert_eq!(frame["event"].as_str(), Some("press"));
                prop_assert_eq!(frame["pointer_id"].as_u64(), Some(u64::from(pointer_id)));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("primary contact Down must not be refused"));
            }
        }

        let adv = gestures.advance_time(start_ms + hold_ms);
        if hold_ms >= 500 {
            prop_assert_eq!(adv.len(), 1);
            match &adv[0] {
                AndroidGestureOutput::Frame(frame) => {
                    prop_assert_eq!(frame["event"].as_str(), Some("long_press"));
                }
                AndroidGestureOutput::Refused { .. } => {
                    return Err(TestCaseError::fail("long_press synthesis must emit a frame"));
                }
            }
        } else {
            prop_assert!(adv.is_empty());
        }

        let up = gestures.handle(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms: start_ms + hold_ms,
        });
        prop_assert_eq!(up.len(), 1);
        match &up[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("release"));
                prop_assert_eq!(frame["held_duration_ms"].as_u64(), Some(hold_ms));
                let expected_click = hold_ms < 250;
                prop_assert_eq!(frame["is_click"].as_bool(), Some(expected_click));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("primary contact Up must not be refused"));
            }
        }

        prop_assert!(gestures.disconnect().is_empty());
    }

    #[test]
    fn unsupported_gestures_and_second_contact_refuse_explicitly_without_silent_drop(
        p1 in 0_u32..32,
        delta in 1_u32..32,
        x in 0_u16..512,
        y in 0_u16..512,
        at_ms in 0_u64..10_000,
    ) {
        let p2 = p1.saturating_add(delta);
        let mut gestures = AndroidGestures::new();
        let _ = gestures.handle(TouchInput::Down {
            pointer_id: p1,
            x,
            y,
            at_ms,
        });

        let cases = [
            TouchInput::Down {
                pointer_id: p2,
                x: x.saturating_add(1),
                y: y.saturating_add(1),
                at_ms: at_ms + 5,
            },
            TouchInput::PinchStart,
            TouchInput::StylusHover { x, y },
            TouchInput::SecondaryDown { x, y },
        ];

        for input in cases {
            let out = gestures.handle(input);
            prop_assert_eq!(out.len(), 1);
            match &out[0] {
                AndroidGestureOutput::Refused { gesture, reason } => {
                    prop_assert!(!gesture.is_empty());
                    prop_assert!(!reason.is_empty());
                }
                AndroidGestureOutput::Frame(_) => {
                    return Err(TestCaseError::fail("unsupported gesture must refuse explicitly"));
                }
            }
        }

        let disc = gestures.disconnect();
        prop_assert_eq!(disc.len(), 1);
        match &disc[0] {
            AndroidGestureOutput::Frame(frame) => {
                prop_assert_eq!(frame["event"].as_str(), Some("cancel"));
            }
            AndroidGestureOutput::Refused { .. } => {
                return Err(TestCaseError::fail("disconnect of open press must emit cancel frame"));
            }
        }
    }

    #[test]
    fn graph_zoom_pinch_scale_always_clamped_and_finite_under_arbitrary_contacts(
        x1 in -1000.0_f64..1000.0,
        y1 in -1000.0_f64..1000.0,
        dx in 1.0_f64..500.0,
        dy in 1.0_f64..500.0,
        mx in -2000.0_f64..2000.0,
        my in -2000.0_f64..2000.0,
    ) {
        let mut zoom = GraphZoomModel::default();
        let s1 = zoom.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: 1 });

        let s2 = zoom.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x1 + dx,
            y: y1 + dy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );

        let moved = zoom.handle(ZoomInput::Move {
            pointer_id: 2,
            x: mx,
            y: my,
        });
        prop_assert!(moved.transform.scale.is_finite());
        prop_assert!(moved.transform.offset_x.is_finite());
        prop_assert!(moved.transform.offset_y.is_finite());
        prop_assert!(moved.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(moved.transform.scale <= MAX_GRAPH_SCALE);

        let cancelled = zoom.handle(ZoomInput::Cancel);
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Idle);
        prop_assert!(cancelled.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(cancelled.transform.scale <= MAX_GRAPH_SCALE);
    }

    #[test]
    fn graph_zoom_third_contact_cancels_until_all_contacts_lift(
        x in -500.0_f64..500.0,
        y in -500.0_f64..500.0,
    ) {
        let mut zoom = GraphZoomModel::default();
        let _ = zoom.handle(ZoomInput::Down { pointer_id: 10, x, y });
        let _ = zoom.handle(ZoomInput::Down {
            pointer_id: 20,
            x: x + 20.0,
            y: y + 20.0,
        });
        let third = zoom.handle(ZoomInput::Down {
            pointer_id: 30,
            x: x + 40.0,
            y: y + 40.0,
        });
        prop_assert_eq!(third.gesture, ZoomGesture::Cancelled);

        let after_one_up = zoom.handle(ZoomInput::Up { pointer_id: 10 });
        prop_assert_eq!(after_one_up.gesture, ZoomGesture::Cancelled);

        let after_two_up = zoom.handle(ZoomInput::Up { pointer_id: 20 });
        prop_assert_eq!(after_two_up.gesture, ZoomGesture::Cancelled);

        let after_all_up = zoom.handle(ZoomInput::Up { pointer_id: 30 });
        prop_assert_eq!(after_all_up.gesture, ZoomGesture::Idle);
    }

    #[test]
    fn angular_rate_sample_accepts_all_finite_axes_and_rejects_any_non_finite_axis(
        x in -100.0_f64..100.0,
        y in -100.0_f64..100.0,
        z in -100.0_f64..100.0,
        elapsed_us in any::<u64>(),
        bad_axis in 0_u8..3,
        bad_kind in 0_u8..3,
    ) {
        let sample = match AngularRateSample::new(x, y, z, elapsed_us) {
            Ok(sample) => sample,
            Err(err) => return Err(TestCaseError::fail(format!("finite rates rejected: {err}"))),
        };
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);

        let bad_val = match bad_kind {
            0 => f64::NAN,
            1 => f64::INFINITY,
            _ => f64::NEG_INFINITY,
        };
        let (bx, by, bz) = match bad_axis {
            0 => (bad_val, y, z),
            1 => (x, bad_val, z),
            _ => (x, y, bad_val),
        };
        prop_assert_eq!(
            AngularRateSample::new(bx, by, bz, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );

        let mut zoom = GraphZoomModel::default();
        let before = zoom.handle(ZoomInput::Down {
            pointer_id: 1,
            x,
            y,
        });
        let ignored = zoom.handle(ZoomInput::Move {
            pointer_id: 1,
            x: bad_val,
            y,
        });
        prop_assert_eq!(ignored, before);
    }
}

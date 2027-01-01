//! Offline-replay verification tests for `id_worlds::world_session::graph_zoom`.
//!
//! Covers duplicate-pointer replay cancellation, non-finite coordinate rejection,
//! 3-contact overflow cancellation until all contacts lift, explicit `Cancel`
//! reset semantics, scale bound constants, and deterministic snapshot replay.

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ViewportTransform, ZoomGesture, ZoomInput,
};

#[test]
fn test_scale_bounds_and_default_transform_invariants() {
    let default = ViewportTransform::default();
    assert_eq!(default.offset_x, 0.0);
    assert_eq!(default.offset_y, 0.0);
    assert_eq!(default.scale, 1.0);
    assert!(MIN_GRAPH_SCALE < MAX_GRAPH_SCALE);
    assert!(default.scale >= MIN_GRAPH_SCALE && default.scale <= MAX_GRAPH_SCALE);
}

#[test]
fn test_duplicate_pointer_down_cancels_until_up_or_cancel() {
    let mut model = GraphZoomModel::default();
    let s1 = model.handle(ZoomInput::Down {
        pointer_id: 7,
        x: 10.0,
        y: 20.0,
    });
    assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: 7 });

    let s2 = model.handle(ZoomInput::Down {
        pointer_id: 7,
        x: 15.0,
        y: 25.0,
    });
    assert_eq!(s2.gesture, ZoomGesture::Cancelled);

    let s3 = model.handle(ZoomInput::Move {
        pointer_id: 7,
        x: 100.0,
        y: 200.0,
    });
    assert_eq!(s3.gesture, ZoomGesture::Cancelled);
    assert_eq!(s3.transform, ViewportTransform::default());

    let s4 = model.handle(ZoomInput::Up { pointer_id: 7 });
    assert_eq!(s4.gesture, ZoomGesture::Idle);
}

#[test]
fn test_non_finite_coordinates_are_ignored_on_down_and_move() {
    let mut model = GraphZoomModel::default();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let down = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: bad,
            y: 10.0,
        });
        assert_eq!(down.gesture, ZoomGesture::Idle);
        assert_eq!(down.transform, ViewportTransform::default());

        let mv = model.handle(ZoomInput::Move {
            pointer_id: 1,
            x: 10.0,
            y: bad,
        });
        assert_eq!(mv.gesture, ZoomGesture::Idle);
        assert_eq!(mv.transform, ViewportTransform::default());
    }
}

#[test]
fn test_three_contacts_cancel_until_all_contacts_lift() {
    let mut model = GraphZoomModel::default();
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 0.0,
        y: 0.0,
    });
    let pinch = model.handle(ZoomInput::Down {
        pointer_id: 2,
        x: 100.0,
        y: 0.0,
    });
    assert_eq!(
        pinch.gesture,
        ZoomGesture::Pinch {
            first_pointer_id: 1,
            second_pointer_id: 2,
        }
    );

    let third = model.handle(ZoomInput::Down {
        pointer_id: 3,
        x: 50.0,
        y: 50.0,
    });
    assert_eq!(third.gesture, ZoomGesture::Cancelled);

    let after_one_up = model.handle(ZoomInput::Up { pointer_id: 3 });
    assert_eq!(after_one_up.gesture, ZoomGesture::Cancelled);
    let after_two_up = model.handle(ZoomInput::Up { pointer_id: 2 });
    assert_eq!(after_two_up.gesture, ZoomGesture::Cancelled);
    let after_all_up = model.handle(ZoomInput::Up { pointer_id: 1 });
    assert_eq!(after_all_up.gesture, ZoomGesture::Idle);
}

#[test]
fn test_cancel_resets_cancelled_pinch_immediately() {
    let mut model = GraphZoomModel::default();
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 0.0,
        y: 0.0,
    });
    let _ = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 5.0,
        y: 5.0,
    });
    let cancelled = model.handle(ZoomInput::Cancel);
    assert_eq!(cancelled.gesture, ZoomGesture::Idle);

    let restarted = model.handle(ZoomInput::Down {
        pointer_id: 1,
        x: 20.0,
        y: 30.0,
    });
    assert_eq!(restarted.gesture, ZoomGesture::Single { pointer_id: 1 });
}

#[test]
fn test_identical_input_sequences_replay_identically() {
    let seq = [
        ZoomInput::Down {
            pointer_id: 1,
            x: 0.0,
            y: 0.0,
        },
        ZoomInput::Down {
            pointer_id: 2,
            x: 100.0,
            y: 0.0,
        },
        ZoomInput::Move {
            pointer_id: 2,
            x: 200.0,
            y: 0.0,
        },
        ZoomInput::Up { pointer_id: 2 },
        ZoomInput::Up { pointer_id: 1 },
    ];
    let mut a = GraphZoomModel::default();
    let mut b = GraphZoomModel::default();
    let snaps_a: Vec<_> = seq.into_iter().map(|i| a.handle(i)).collect();
    let snaps_b: Vec<_> = seq.into_iter().map(|i| b.handle(i)).collect();
    assert_eq!(snaps_a, snaps_b);
}

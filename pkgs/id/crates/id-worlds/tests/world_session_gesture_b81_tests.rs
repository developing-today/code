#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_session::{AndroidGestureOutput, AndroidGestures, TouchInput};

#[test]
fn android_gestures_translates_tap_and_pan_into_frames() {
    let mut g = AndroidGestures::new();
    let down = g.handle(TouchInput::Down {
        pointer_id: 1,
        x: 10,
        y: 20,
        at_ms: 100,
    });
    assert!(!down.is_empty());

    let up = g.handle(TouchInput::Up {
        pointer_id: 1,
        x: 10,
        y: 20,
        at_ms: 150,
    });
    assert!(
        up.iter()
            .any(|o| matches!(o, AndroidGestureOutput::Frame(_)))
    );

    let pan = g.handle(TouchInput::Pan {
        x: 5,
        y: 6,
        dx: 0,
        dy: -3,
    });
    assert!(
        pan.iter()
            .any(|o| matches!(o, AndroidGestureOutput::Frame(_)))
    );
}

#[test]
fn android_gestures_refuses_pinch_stylus_hover_and_secondary_down() {
    let mut g = AndroidGestures::new();

    let pinch = g.handle(TouchInput::PinchStart);
    assert!(
        pinch
            .iter()
            .any(|o| matches!(o, AndroidGestureOutput::Refused { .. }))
    );

    let hover = g.handle(TouchInput::StylusHover { x: 1, y: 2 });
    assert!(
        hover
            .iter()
            .any(|o| matches!(o, AndroidGestureOutput::Refused { .. }))
    );

    let secondary = g.handle(TouchInput::SecondaryDown { x: 1, y: 2 });
    assert!(
        secondary
            .iter()
            .any(|o| matches!(o, AndroidGestureOutput::Refused { .. }))
    );

    let _ = g.advance_time(500);
    let _ = g.disconnect();
}

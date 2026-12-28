//! Android touch-queue overflow cancellation, text/key/resize frame bounds,
//! and session-drop resume classification parity tests for
//! `id-android-remote` (Refs #7938, #13403).

use std::error::Error;
use std::time::Duration;

use id_android_remote::android_input::{AndroidInputQueue, MAX_INPUT_SAMPLES};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, RemoteKey, key_frame, resize_frame, text_frame,
};
use id_worlds::world_session::TouchInput;

#[test]
fn android_input_queue_overflow_synthesizes_cancel_only_for_active_pointers() {
    let mut queue = AndroidInputQueue::default();

    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 10,
        x: 5,
        y: 5,
        at_ms: 1,
    }));
    assert!(queue.push_touch(TouchInput::Up {
        pointer_id: 10,
        x: 5,
        y: 5,
        at_ms: 2,
    }));
    assert!(queue.push_touch(TouchInput::Down {
        pointer_id: 20,
        x: 15,
        y: 25,
        at_ms: 3,
    }));

    while queue.len() < MAX_INPUT_SAMPLES {
        assert!(queue.push_touch(TouchInput::Move {
            pointer_id: 20,
            x: 16,
            y: 26,
        }));
    }
    assert!(!queue.is_overflowed());

    assert!(!queue.push_touch(TouchInput::Move {
        pointer_id: 20,
        x: 17,
        y: 27,
    }));
    assert!(queue.is_overflowed());

    let drained: Vec<_> = queue.drain().collect();
    assert_eq!(drained.len(), MAX_INPUT_SAMPLES + 1);
    assert_eq!(drained.last(), Some(&TouchInput::Cancel { pointer_id: 20 }));
}

#[test]
fn remote_keys_text_resize_and_resume_drop_classification_parity() -> Result<(), Box<dyn Error>> {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    for kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let err = anyhow::Error::msg("transport lost").context(kind);
        assert!(is_session_drop(&err));
    }
    assert!(!is_session_drop(&anyhow::anyhow!("host refused")));

    let exhausted = ResumeExhausted {
        attempts: 3,
        last_error: "eof".to_owned(),
    };
    assert!(exhausted.to_string().contains("3 reconnect attempts"));

    for code in 0..=7_i32 {
        let Some(key) = RemoteKey::from_code(code) else {
            return Err(format!("expected valid RemoteKey for code {code}").into());
        };
        let frame = key_frame(key)?;
        assert_eq!(frame["type"], "input");
    }
    assert_eq!(RemoteKey::from_code(8), None);

    assert!(text_frame("").is_err());
    let ok_text = text_frame("hello roc")?;
    // Text frames carry type "paste" on current main (text_input.rs); key
    // frames above keep "input".
    assert_eq!(ok_text["type"], "paste");

    let ok_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(ok_resize["type"], "resize");
    assert!(resize_frame(0, 10).is_err());
    assert!(resize_frame(10, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 10).is_err());
    assert!(resize_frame(10, MAX_GRID_ROWS + 1).is_err());
    Ok(())
}

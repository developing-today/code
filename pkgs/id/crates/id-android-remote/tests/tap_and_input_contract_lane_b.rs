//! Integration tests for `id-android-remote` tap frame construction,
//! embedded `ShellContract` validation, and `AndroidInputQueue` invariants.
//!
//! Covers the public bridge surface without requiring an Android SDK/NDK or
//! live Iroh network socket.

use id_android_remote::android_input::{
    AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES,
};
use id_android_remote::{TAP_CLICK_THRESHOLD_MS, check_client_frame, tap_pointer_frames};
use id_worlds::world_session::TouchInput;
use serde_json::json;

#[test]
fn tap_pointer_frames_match_shell_contract_and_click_threshold() -> Result<(), String> {
    let cases = [
        (0_u16, 0_u16, 0_u64, true),
        (12_u16, 34_u16, TAP_CLICK_THRESHOLD_MS - 1, true),
        (12_u16, 34_u16, TAP_CLICK_THRESHOLD_MS, false),
        (u16::MAX, u16::MAX, TAP_CLICK_THRESHOLD_MS + 500, false),
    ];

    for (x, y, held_ms, expected_click) in cases {
        let frames = tap_pointer_frames(x, y, held_ms);
        if frames.len() != 2 {
            return Err(format!("expected 2 tap frames, got {}", frames.len()));
        }

        let press = &frames[0];
        let release = &frames[1];

        if press["type"] != "pointer" || press["event"] != "press" {
            return Err(format!("unexpected press frame: {press}"));
        }
        if press["environment"] != "android" || press["pointer_id"] != 0 {
            return Err(format!("unexpected press metadata: {press}"));
        }
        if press["x"] != x || press["y"] != y {
            return Err(format!("press coordinates drifted: {press}"));
        }

        if release["type"] != "pointer" || release["event"] != "release" {
            return Err(format!("unexpected release frame: {release}"));
        }
        if release["environment"] != "android"
            || release["pointer_id"] != 0
            || release["button"] != "primary"
        {
            return Err(format!("unexpected release metadata: {release}"));
        }
        if release["x"] != x || release["y"] != y {
            return Err(format!("release coordinates drifted: {release}"));
        }
        if release["held_duration_ms"] != held_ms || release["is_click"] != expected_click {
            return Err(format!(
                "click classification mismatch for held_ms={held_ms}: {release}"
            ));
        }

        for frame in &frames {
            let kind = check_client_frame(frame)
                .map_err(|err| format!("shell contract rejected tap frame {frame}: {err}"))?;
            if kind != "pointer" {
                return Err(format!("expected pointer frame kind, got {kind}"));
            }
        }
    }

    Ok(())
}

#[test]
fn check_client_frame_rejects_malformed_and_wrong_phase_frames() -> Result<(), String> {
    let invalid_frames = [
        json!({}),
        json!({"type": "unknown_kind"}),
        json!({"type": "hello", "protocol": "id-shell", "version": 1}),
        json!({
            "type": "pointer",
            "event": "press",
            "environment": "android",
            "pointer_id": 0,
            "x": -1,
            "y": 0,
        }),
    ];

    for frame in &invalid_frames {
        if let Ok(kind) = check_client_frame(frame) {
            return Err(format!(
                "expected check_client_frame to reject {frame}, but accepted as {kind}"
            ));
        }
    }

    Ok(())
}

#[test]
fn input_queue_rejects_pan_in_push_touch_and_sorts_overflow_cancels() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();

    // Pan samples belong to push_fling, never push_touch.
    if queue.push_touch(TouchInput::Pan {
        x: 1,
        y: 2,
        dx: 3,
        dy: -3,
    }) {
        return Err("push_touch must reject TouchInput::Pan".to_owned());
    }

    // Open pointers in descending order and fill to capacity to trigger overflow.
    if !queue.push_touch(TouchInput::Down {
        pointer_id: 9,
        x: 1,
        y: 1,
        at_ms: 0,
    }) {
        return Err("expected first Down to enqueue".to_owned());
    }
    if !queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 2,
        y: 2,
        at_ms: 1,
    }) {
        return Err("expected second Down to enqueue".to_owned());
    }

    for i in 2..MAX_INPUT_SAMPLES {
        if !queue.push_touch(TouchInput::Move {
            pointer_id: 9,
            x: u16::try_from(i % 16).unwrap_or(0),
            y: 1,
        }) {
            return Err(format!("unexpected early capacity failure at sample {i}"));
        }
    }

    // Next push must trip overflow without evicting queued samples.
    if queue.push_touch(TouchInput::Move {
        pointer_id: 9,
        x: 0,
        y: 0,
    }) {
        return Err("expected overflow rejection at MAX_INPUT_SAMPLES".to_owned());
    }

    let drained: Vec<TouchInput> = queue.drain().collect();
    if drained.len() != MAX_INPUT_SAMPLES + 2 {
        return Err(format!(
            "expected {} drained samples (including 2 sorted cancels), got {}",
            MAX_INPUT_SAMPLES + 2,
            drained.len()
        ));
    }

    let tail = &drained[MAX_INPUT_SAMPLES..];
    match tail {
        [
            TouchInput::Cancel { pointer_id: 2 },
            TouchInput::Cancel { pointer_id: 9 },
        ] => {}
        other => {
            return Err(format!(
                "expected sorted overflow cancels [2, 9], got {other:?}"
            ));
        }
    }

    // Verify fling constants stay bounded after clean recovery.
    if !queue.push_touch(TouchInput::Down {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 10,
    }) || !queue.push_touch(TouchInput::Up {
        pointer_id: 0,
        x: 0,
        y: 0,
        at_ms: 20,
    }) {
        return Err("expected clean Down/Up recovery after overflow drain".to_owned());
    }
    let _ = queue.drain().count();

    if !queue.push_fling(5, 6, 2000.0, -2000.0) {
        return Err("expected valid fling after clean release".to_owned());
    }
    let fling: Vec<TouchInput> = queue.drain().collect();
    if fling.is_empty() || fling.len() > MAX_FLING_SAMPLES {
        return Err(format!(
            "fling sample count {} outside 1..={MAX_FLING_SAMPLES}",
            fling.len()
        ));
    }
    for sample in fling {
        match sample {
            TouchInput::Pan { dx, dy, .. }
                if dx.abs() <= MAX_FLING_DELTA && dy.abs() <= MAX_FLING_DELTA => {}
            other => return Err(format!("fling sample exceeded delta bounds: {other:?}")),
        }
    }

    Ok(())
}

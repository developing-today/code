//! Public-API contract tests for Android remote tap frames, session updates, and input queuing.

use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, TAP_CLICK_THRESHOLD_MS,
    android_input::{AndroidInputQueue, MAX_FLING_DELTA, MAX_FLING_SAMPLES, MAX_INPUT_SAMPLES},
    check_client_frame, parse_session_update, tap_pointer_frames,
};
use id_worlds::world_session::TouchInput;
use serde_json::json;

#[test]
fn tap_pointer_frames_match_shell_contract_and_click_threshold() -> Result<(), String> {
    let cases = [
        (0_u16, 0_u16, 0_u64, true),
        (12_u16, 34_u16, TAP_CLICK_THRESHOLD_MS - 1, true),
        (12_u16, 34_u16, TAP_CLICK_THRESHOLD_MS, false),
        (u16::MAX, u16::MAX, TAP_CLICK_THRESHOLD_MS + 100, false),
    ];

    for (x, y, held_ms, expected_click) in cases {
        let frames = tap_pointer_frames(x, y, held_ms);
        if frames.len() != 2 {
            return Err(format!("expected 2 tap frames, got {}", frames.len()));
        }

        for frame in &frames {
            let kind = check_client_frame(frame)
                .map_err(|err| format!("tap frame failed shell contract: {err}"))?;
            if kind != "pointer" {
                return Err(format!("expected pointer frame kind, got {kind}"));
            }
        }

        let press = &frames[0];
        let release = &frames[1];
        if press["event"] != "press"
            || press["environment"] != "android"
            || press["pointer_id"] != 0
        {
            return Err(format!("unexpected press frame shape: {press}"));
        }
        if release["event"] != "release"
            || release["environment"] != "android"
            || release["button"] != "primary"
            || release["held_duration_ms"] != held_ms
            || release["is_click"] != expected_click
        {
            return Err(format!(
                "unexpected release frame for held_ms={held_ms}: {release}"
            ));
        }
    }
    Ok(())
}

#[test]
fn parse_session_update_handles_input_refusal_display_and_rejects_unknown_frames()
-> Result<(), String> {
    let refused = json!({
        "type": "input_refused",
        "event": "secondary_press",
        "environment": "android",
        "reason": "no_secondary_button",
    });
    let parsed = parse_session_update(&refused)
        .map_err(|err| format!("valid input_refused failed: {err}"))?;
    let expected = RemoteInputRefusal {
        event: "secondary_press".to_owned(),
        reason: "no_secondary_button".to_owned(),
    };
    if parsed != Some(RemoteSessionUpdate::InputRefused(expected.clone())) {
        return Err(format!("unexpected refusal update: {parsed:?}"));
    }
    if format!("{expected}") != "secondary_press refused: no_secondary_button" {
        return Err(format!("unexpected Display output: {expected}"));
    }

    let view = json!({
        "type": "view",
        "sequence": 42,
        "view_revision": 1,
        "data": "ready",
    });
    let view_update =
        parse_session_update(&view).map_err(|err| format!("valid view frame failed: {err}"))?;
    match view_update {
        Some(RemoteSessionUpdate::View(v)) if v.sequence == 42 && v.data == "ready" => {}
        other => return Err(format!("unexpected view update: {other:?}")),
    }

    if parse_session_update(&json!({"type": "unrecognized_server_frame"})).is_ok() {
        return Err("unknown server frame must be rejected".to_owned());
    }
    Ok(())
}

#[test]
fn input_queue_rejects_direct_pan_and_invalid_fling_parameters() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();

    if queue.push_touch(TouchInput::Pan {
        x: 1,
        y: 2,
        dx: 3,
        dy: -1,
    }) {
        return Err("push_touch must reject TouchInput::Pan".to_owned());
    }
    if queue.drain().count() != 0 {
        return Err("rejected pan must not leave queued samples".to_owned());
    }

    let invalid_flings = [
        (-1, 0, 500.0, 0.0),
        (0, -1, 500.0, 0.0),
        (65_536, 0, 500.0, 0.0),
        (0, 65_536, 500.0, 0.0),
        (0, 0, f64::NAN, 0.0),
        (0, 0, 0.0, f64::INFINITY),
        (0, 0, f64::NEG_INFINITY, 0.0),
        (0, 0, 0.0, 0.0),
        (0, 0, 1.0, -1.0),
    ];
    for (x, y, vx, vy) in invalid_flings {
        if queue.push_fling(x, y, vx, vy) {
            return Err(format!(
                "invalid or zero-delta fling should be rejected: ({x}, {y}, {vx}, {vy})"
            ));
        }
    }

    if !queue.push_fling(5, 9, 2500.0, -2500.0) {
        return Err("clamped finite fling should be accepted".to_owned());
    }
    let samples: Vec<TouchInput> = queue.drain().collect();
    if samples.is_empty() || samples.len() > MAX_FLING_SAMPLES {
        return Err(format!("unexpected fling batch length: {}", samples.len()));
    }
    for sample in samples {
        match sample {
            TouchInput::Pan { x, y, dx, dy }
                if x == 5
                    && y == 9
                    && dx.abs() <= MAX_FLING_DELTA
                    && dy.abs() <= MAX_FLING_DELTA => {}
            other => return Err(format!("unexpected fling sample: {other:?}")),
        }
    }
    Ok(())
}

#[test]
fn input_queue_overflow_emits_sorted_cancellations_for_all_open_contacts() -> Result<(), String> {
    let mut queue = AndroidInputQueue::default();
    if !queue.push_touch(TouchInput::Down {
        pointer_id: 9,
        x: 0,
        y: 0,
        at_ms: 1,
    }) || !queue.push_touch(TouchInput::Down {
        pointer_id: 2,
        x: 1,
        y: 1,
        at_ms: 2,
    }) {
        return Err("initial multi-contact presses should enqueue".to_owned());
    }

    for i in 2..MAX_INPUT_SAMPLES {
        if !queue.push_touch(TouchInput::Move {
            pointer_id: 2,
            x: (i % 40) as u16,
            y: 1,
        }) {
            return Err(format!("expected move sample {i} to fit in queue"));
        }
    }

    if queue.push_touch(TouchInput::Move {
        pointer_id: 9,
        x: 3,
        y: 3,
    }) {
        return Err("sample past MAX_INPUT_SAMPLES must trigger overflow refusal".to_owned());
    }
    if queue.push_fling(0, 0, 1000.0, 0.0) {
        return Err("fling must be refused while queue is overflowed".to_owned());
    }

    let drained: Vec<TouchInput> = queue.drain().collect();
    if drained.len() != MAX_INPUT_SAMPLES + 2 {
        return Err(format!(
            "expected {} drained samples (capacity + 2 cancels), got {}",
            MAX_INPUT_SAMPLES + 2,
            drained.len()
        ));
    }
    let tail = &drained[MAX_INPUT_SAMPLES..];
    if !matches!(
        tail,
        [
            TouchInput::Cancel { pointer_id: 2 },
            TouchInput::Cancel { pointer_id: 9 }
        ]
    ) {
        return Err(format!(
            "expected sorted terminal Cancel frames for pointers [2, 9], got {tail:?}"
        ));
    }
    Ok(())
}

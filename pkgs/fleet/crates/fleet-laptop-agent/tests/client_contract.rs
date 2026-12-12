//! Contract tests for `fleet_laptop_agent::client`.

use fleet_laptop_agent::client::{
    CALL_DEADLINE_S, CallFailure, SUBMIT_DEADLINE_S, command_spec, poll_interval, render_sessions,
    session_row,
};
use serde_json::json;

#[test]
fn deadlines_and_call_failure_display() {
    assert_eq!(CALL_DEADLINE_S, 660);
    assert_eq!(SUBMIT_DEADLINE_S, 30);

    let dl = CallFailure::Deadline;
    assert!(dl.to_string().contains("deadline"));

    let http = CallFailure::Http {
        status: 503,
        message: "busy".to_string(),
    };
    let rendered = http.to_string();
    assert!(rendered.contains("503"));
    assert!(rendered.contains("busy"));
}

#[test]
fn command_spec_session_row_and_poll_interval() {
    let spec = command_spec(Some("/tmp"), false, &["echo".to_string(), "ok".to_string()]);
    assert!(spec.is_object());
    assert_eq!(spec["cwd"], "/tmp");

    let row = session_row(&json!({
        "job_id": "job-1",
        "state": "running",
        "cmd": ["cargo", "test"]
    }));
    assert!(row.is_object());
    let rendered = render_sessions(&[row]);
    assert!(rendered.contains("job-1"));

    assert!(poll_interval(0).as_millis() > 0);
    assert!(poll_interval(10) >= poll_interval(0));
}

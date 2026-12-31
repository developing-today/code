//! Integration tests for Android-to-Super-Roc `id_android_remote::resume` and
//! `id_android_remote::records` parity (Lane B 20261231-2222z; Refs #26044, #30665, #1831).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::records::{
    MAX_PREFIX_BYTES, MAX_RECORD_ROWS, records_frame, records_page,
};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use serde_json::{Map, Value, json};
use tokio::time::Instant;

#[test]
fn session_dropped_variants_display_and_classify_resumable_errors() -> Result<(), String> {
    let cases = [
        (SessionDropped::Receive, "receive world-session frame"),
        (
            SessionDropped::Closed,
            "world host closed before sending an update",
        ),
        (SessionDropped::Send, "send pointer frame to world host"),
        (
            SessionDropped::Patch,
            "screen patch did not apply to the held screen",
        ),
    ];
    for (variant, expected) in cases {
        assert_eq!(variant.to_string(), expected);
        let err = Err::<(), anyhow::Error>(anyhow!("underlying io reset"))
            .context(variant)
            .err()
            .ok_or_else(|| "expected contextual error".to_owned())?;
        assert!(is_session_drop(&err));
    }

    let host_refusal = anyhow!("world host refused session: unauthorized capability");
    assert!(!is_session_drop(&host_refusal));
    let wrapped_refusal = host_refusal.context("join handshake");
    assert!(!is_session_drop(&wrapped_refusal));

    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF.windows(2).all(|w| w[0] < w[1]));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_mid_budget_and_reports_attempts() -> Result<(), String> {
    let start = Instant::now();
    let mut attempts = Vec::new();
    let outcome = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay disconnect {attempt}"))
            } else {
                Ok(format!("session-rejoined-{attempt}"))
            }
        },
    )
    .await
    .map_err(|err| err.to_string())?;

    assert_eq!(outcome, "session-rejoined-3");
    assert_eq!(attempts, vec![1, 2, 3]);
    assert_eq!(start.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_returns_typed_exhaustion_on_empty_or_failed_budget() {
    let empty_err = resume_with_backoff::<u32, _, _>(
        &[],
        |_| {},
        |_| async { Ok(1) },
    )
    .await;
    assert_eq!(
        empty_err,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );

    let custom = [Duration::from_millis(100), Duration::from_millis(250)];
    let start = Instant::now();
    let failed = resume_with_backoff::<u32, _, _>(
        &custom,
        |_| {},
        |n| async move { Err(anyhow!("relay timeout #{n}")) },
    )
    .await;
    assert_eq!(
        failed,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "relay timeout #2".to_owned(),
        })
    );
    assert_eq!(start.elapsed(), Duration::from_millis(350));
}

#[test]
fn records_frame_trims_valid_inputs_and_rejects_oversized_or_control_chars() -> Result<(), String> {
    let plain = records_frame("cap-token", Some("   "), None).map_err(|err| err.to_string())?;
    assert_eq!(plain, json!({"type": "records", "capability": "cap-token"}));

    let scoped = records_frame("cap-token", Some(" notes/ "), Some(" notes/001 "))
        .map_err(|err| err.to_string())?;
    assert_eq!(scoped["type"], "records");
    assert_eq!(scoped["prefix"], "notes/");
    assert_eq!(scoped["after"], "notes/001");

    // Control characters and over-budget byte lengths are rejected locally.
    assert!(records_frame("cap-token", Some("bad\r\nline"), None).is_err());
    assert!(records_frame("cap-token", None, Some("bad\tcursor")).is_err());
    let max_ok = "a".repeat(MAX_PREFIX_BYTES);
    assert!(records_frame("cap-token", Some(&max_ok), None).is_ok());
    let too_long = "a".repeat(MAX_PREFIX_BYTES + 1);
    assert!(records_frame("cap-token", Some(&too_long), None).is_err());
    assert!(records_frame("cap-token", None, Some(&too_long)).is_err());
    Ok(())
}

#[test]
fn records_page_sorts_scrubs_control_chars_and_bounds_rows_and_lengths() -> Result<(), String> {
    let reply = json!({
        "type": "records",
        "sequence": 42,
        "next_after": "z/cursor",
        "records": {
            "z/item": {"nested": true},
            "a/item": "hello\u{0007}world\nline2",
            "m/item": 99
        }
    });
    let page = records_page(&reply, Some("  items/  ")).map_err(|err| err.to_string())?;
    assert_eq!(page.sequence, 42);
    assert_eq!(page.prefix.as_deref(), Some("items/"));
    assert_eq!(page.next_after.as_deref(), Some("z/cursor"));
    assert_eq!(page.hidden, 0);
    assert_eq!(page.rows.len(), 3);
    assert_eq!(page.rows[0].key, "a/item");
    assert_eq!(page.rows[0].value, "hello world line2");
    assert_eq!(page.rows[1].key, "m/item");
    assert_eq!(page.rows[1].value, "99");
    assert_eq!(page.rows[2].key, "z/item");
    assert_eq!(page.rows[2].value, "{\"nested\":true}");

    // Oversized page caps rows at MAX_RECORD_ROWS, reports hidden count, and truncates long values.
    let mut big = Map::new();
    for i in 0..(MAX_RECORD_ROWS + 7) {
        big.insert(format!("rec-{i:04}"), Value::String("v".repeat(260)));
    }
    let capped = records_page(
        &json!({"type": "records", "sequence": 9, "records": big}),
        None,
    )
    .map_err(|err| err.to_string())?;
    assert_eq!(capped.rows.len(), MAX_RECORD_ROWS);
    assert_eq!(capped.hidden, 7);
    assert!(capped.rows[0].value.ends_with('\u{2026}'));

    // Missing sequence or records object fails cleanly.
    assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    assert!(records_page(&json!({"type": "records", "sequence": 1}), None).is_err());
    Ok(())
}

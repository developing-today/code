//! Integration tests for `id_android_remote::blobs` and `id_android_remote::resume`.
//!
//! Refs #32029, #26044, #31584, #1831.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use serde_json::json;
use tokio::time::Instant;

#[test]
fn blob_put_frame_accepts_min_and_max_bounds_and_matches_iroh_hash() {
    assert_eq!(MAX_BLOB_BYTES, 4096);

    let hash = blob_hash(b"hello");
    assert_eq!(hash.len(), 64);
    assert!(
        hash.chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
    );

    let frame = blob_put_frame(b"hello");
    assert!(frame.is_ok(), "small payload should build a blob_put frame");
    if let Ok(frame) = frame {
        assert_eq!(frame["type"], "blob_put");
        assert_eq!(frame["hash"], hash);
        assert_eq!(frame["data_base64"], "aGVsbG8=");
    }

    assert!(blob_put_frame(&[0x5a; MAX_BLOB_BYTES]).is_ok());
}

#[test]
fn blob_put_frame_refuses_empty_and_oversize_payloads() {
    let empty = blob_put_frame(b"");
    assert!(empty.is_err());
    if let Err(err) = empty {
        assert!(err.to_string().contains("empty"));
    }

    let oversize = blob_put_frame(&[0u8; MAX_BLOB_BYTES + 1]);
    assert!(oversize.is_err());
    if let Err(err) = oversize {
        assert!(err.to_string().contains("4097"));
    }
}

#[test]
fn blob_receipt_parses_valid_frame_and_rejects_malformed_replies() {
    let valid = json!({
        "type": "blob_stored",
        "hash": "0123456789abcdef",
        "size": 128
    });
    let receipt = blob_receipt(&valid);
    assert!(receipt.is_ok());
    if let Ok(receipt) = receipt {
        assert_eq!(
            receipt,
            BlobReceipt {
                hash: "0123456789abcdef".to_owned(),
                size: 128,
            }
        );
    }

    for malformed in [
        json!({"type": "records", "hash": "ab", "size": 1}),
        json!({"type": "blob_stored", "size": 1}),
        json!({"type": "blob_stored", "hash": "ab"}),
        json!({"type": "blob_stored", "hash": "ab", "size": -5}),
    ] {
        assert!(blob_receipt(&malformed).is_err());
    }
}

#[test]
fn session_drop_classification_distinguishes_transport_drops_from_refusals() {
    for variant in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let wrapped: anyhow::Result<()> = Err(anyhow!("transport io error")).context(variant);
        assert!(wrapped.is_err());
        if let Err(err) = wrapped {
            assert!(is_session_drop(&err));
            assert!(!err.to_string().is_empty());
        }
    }

    let refusal = anyhow!("world host refused session: unauthorized");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("join rejected");
    assert!(!is_session_drop(&wrapped_refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_handles_empty_early_success_and_exhaustion() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    let start_empty = Instant::now();
    let mut empty_calls = 0usize;
    let empty_res = resume_with_backoff::<usize, _, _>(
        &[],
        |_| empty_calls += 1,
        |attempt| async move { Ok(attempt) },
    )
    .await;
    assert_eq!(empty_calls, 0);
    assert_eq!(start_empty.elapsed(), Duration::ZERO);
    assert_eq!(
        empty_res,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );

    let start_ok = Instant::now();
    let mut attempts_seen = Vec::new();
    let ok_res = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow!("temporary relay outage"))
            } else {
                Ok(attempt)
            }
        },
    )
    .await;
    assert_eq!(ok_res, Ok(2));
    assert_eq!(attempts_seen, vec![1, 2]);
    assert_eq!(start_ok.elapsed(), RESUME_BACKOFF[0] + RESUME_BACKOFF[1]);

    let start_exhaust = Instant::now();
    let exhaust_res = resume_with_backoff::<(), _, _>(
        &RESUME_BACKOFF,
        |_| {},
        |attempt| async move { Err(anyhow!("relay fail #{attempt}")) },
    )
    .await;
    assert_eq!(
        start_exhaust.elapsed(),
        RESUME_BACKOFF.iter().sum::<Duration>()
    );
    assert!(exhaust_res.is_err());
    if let Err(err) = exhaust_res {
        assert_eq!(err.attempts, 3);
        assert_eq!(err.last_error, "relay fail #3");
        assert_eq!(
            err.to_string(),
            "relay dropped and 3 reconnect attempts failed: relay fail #3"
        );
    }
}

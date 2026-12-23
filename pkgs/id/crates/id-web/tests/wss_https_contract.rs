#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::wss_https::{
    CarrierFailure, CarrierMode, MAX_FRAMES_PER_POST, SessionResume, WSS_SUBPROTOCOL,
    check_resume_continuity, decode_carrier_message, encode_carrier_frame, is_duplicate_delivery,
    probe_select,
};

#[test]
fn probe_select_chooses_wss_or_records_downgrade() {
    assert_eq!(WSS_SUBPROTOCOL, "id.v1");
    assert_eq!(MAX_FRAMES_PER_POST, 16);

    let (mode, downgrade) = probe_select(Ok(()), true);
    assert_eq!(mode, CarrierMode::Wss);
    assert!(downgrade.is_none());

    let (sse_mode, sse_ev) = probe_select(Err(CarrierFailure::UpgradeBlocked), true);
    assert_eq!(sse_mode, CarrierMode::HttpsSse);
    let ev = sse_ev.expect("downgrade event");
    assert_eq!(ev.from, CarrierMode::Wss);
    assert_eq!(ev.to, CarrierMode::HttpsSse);
    assert_eq!(ev.cause, CarrierFailure::UpgradeBlocked);

    let (lp_mode, lp_ev) = probe_select(Err(CarrierFailure::LongLivedSocketBlocked), false);
    assert_eq!(lp_mode, CarrierMode::HttpsLongPoll);
    assert_eq!(
        lp_ev.expect("long-poll downgrade").to,
        CarrierMode::HttpsLongPoll
    );
}

#[test]
fn carrier_frame_round_trip_and_resume_continuity() {
    let mut batch = encode_carrier_frame(b"frame-1").expect("encode frame 1");
    batch.extend(encode_carrier_frame(b"frame-2").expect("encode frame 2"));

    let decoded = decode_carrier_message(&batch).expect("decode batch");
    assert_eq!(decoded, vec![b"frame-1".to_vec(), b"frame-2".to_vec()]);

    let resume = SessionResume {
        session_id: "sess-1".to_owned(),
        last_seen_sequence: 10,
    };
    assert!(check_resume_continuity(&resume, 11).is_ok());
    assert!(check_resume_continuity(&resume, 12).is_err());

    assert!(is_duplicate_delivery(10, 10));
    assert!(is_duplicate_delivery(10, 9));
    assert!(!is_duplicate_delivery(10, 11));
}

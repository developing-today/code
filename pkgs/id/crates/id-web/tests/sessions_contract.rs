#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::runs::{ExitEvent, RunEventData};
use id_web::sessions::{
    DEFAULT_SESSION_BYTE_CAP, EventLog, InputFrame, InputFrames, InputOutcome, InputRefusal,
    ReplayQuery, SESSIONS_PATH, SessionStore,
};
use std::time::Duration;

#[test]
fn event_log_push_replay_and_finish() {
    assert_eq!(SESSIONS_PATH, "/v1/sessions");
    assert_eq!(DEFAULT_SESSION_BYTE_CAP, 16 * 1024 * 1024);

    let mut log = EventLog::new(4096);
    assert_eq!(log.last_seq(), 0);
    assert!(!log.finished());

    let s1 = log.push(RunEventData::Out(b"line-1\n".to_vec()));
    let s2 = log.push(RunEventData::Err(b"warn\n".to_vec()));
    let s3 = log.push(RunEventData::Exit(ExitEvent {
        exit_code: Some(0),
        signal: None,
        timed_out: false,
        stdout_truncated: false,
        stderr_truncated: false,
    }));

    assert_eq!((s1, s2, s3), (1, 2, 3));
    assert_eq!(log.last_seq(), 3);
    assert!(log.finished());

    let replay = log.replay(ReplayQuery::Since(1));
    assert_eq!(replay.events.len(), 2);
    assert_eq!(replay.events[0].seq, 2);
    assert_eq!(replay.events[1].seq, 3);
}

#[test]
fn input_frames_ordering_idempotency_conflict_and_close() {
    let mut frames = InputFrames::default();
    assert_eq!(frames.next_seq(), 1);
    assert!(!frames.closed());

    let gap = frames.offer(&InputFrame {
        seq: 2,
        bytes: b"early".to_vec(),
        close: false,
    });
    assert_eq!(gap, Err(InputRefusal::Gap { expected: 1 }));
    assert_eq!(InputRefusal::Gap { expected: 1 }.kind(), "gap");

    let f1 = InputFrame {
        seq: 1,
        bytes: b"hello".to_vec(),
        close: false,
    };
    assert_eq!(frames.offer(&f1), Ok(InputOutcome::Accepted));
    assert_eq!(frames.offer(&f1), Ok(InputOutcome::Repeated));

    let conflict = frames.offer(&InputFrame {
        seq: 1,
        bytes: b"different".to_vec(),
        close: false,
    });
    assert_eq!(conflict, Err(InputRefusal::Conflict));
    assert_eq!(InputRefusal::Conflict.kind(), "conflict");

    let close_frame = InputFrame {
        seq: 2,
        bytes: Vec::new(),
        close: true,
    };
    assert_eq!(frames.offer(&close_frame), Ok(InputOutcome::Accepted));
    assert!(frames.closed());

    let after_close = frames.offer(&InputFrame {
        seq: 3,
        bytes: b"late".to_vec(),
        close: false,
    });
    assert_eq!(after_close, Err(InputRefusal::Closed));
    assert_eq!(InputRefusal::Closed.kind(), "closed");

    let store = SessionStore::new(4096, Duration::from_secs(60));
    let session = store.create();
    assert!(store.get(session.id()).is_some());
}

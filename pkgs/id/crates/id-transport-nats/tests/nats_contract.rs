#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

#[test]
fn nats_stream_defaults_clock_and_restart_contract() {
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    let cfg = StreamConfig::new("events", "events.>");
    assert_eq!(cfg.storage, StorageType::File);
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let mut stream = NatsStream::new(cfg, "scope-1");
    assert!(stream.is_empty());
    assert_eq!(stream.len(), 0);
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.discarded(), 0);
    assert_eq!(stream.now_ms(), 0);
    assert!(stream.ack_floor("c1").is_none());

    stream.advance_clock(500);
    assert_eq!(stream.now_ms(), 500);
    assert_eq!(stream.config().name, "events");

    stream.restart();
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);
}

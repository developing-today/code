#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive integration tests for `id-transport-nats` stream clock monotonicity,
//! memory vs file storage configuration, and post-restart reset invariants.

use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

#[test]
fn stream_config_preserves_custom_storage_and_bounds() {
    let mut cfg = StreamConfig::new("scale-events", "scale.>");
    cfg.storage = StorageType::Memory;
    cfg.duplicate_window_ms = DEFAULT_DUPLICATE_WINDOW_MS / 2;
    cfg.max_msg_size = DEFAULT_MAX_MSG_SIZE / 4;

    let stream = NatsStream::new(cfg, "tenant-0952z");
    assert_eq!(stream.config().name, "scale-events");
    assert_eq!(stream.config().storage, StorageType::Memory);
    assert_eq!(
        stream.config().duplicate_window_ms,
        DEFAULT_DUPLICATE_WINDOW_MS / 2
    );
    assert_eq!(stream.config().max_msg_size, DEFAULT_MAX_MSG_SIZE / 4);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
}

#[test]
fn stream_clock_advances_monotonically_and_restart_preserves_config() {
    let cfg = StreamConfig::new("cloud-bus", "cloud.>");
    let mut stream = NatsStream::new(cfg, "scope-0952z");
    assert_eq!(stream.now_ms(), 0);

    stream.advance_clock(1_250);
    stream.advance_clock(750);
    assert_eq!(stream.now_ms(), 2_000);
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.discarded(), 0);
    assert!(stream.ack_floor("consumer-a").is_none());

    stream.restart();
    assert!(stream.is_empty());
    assert_eq!(stream.len(), 0);
    assert_eq!(stream.config().name, "cloud-bus");
}

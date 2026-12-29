//! Integration tests for `id_transport_nats` (`#10215`).
//!
//! Verifies `StreamConfig` defaults and limit overrides, deterministic clock
//! saturation, empty-stream sequence invariants, and `StorageType::File` vs.
//! `StorageType::Memory` restart behavior.

use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

#[test]
fn stream_config_defaults_and_custom_limits_are_preserved() {
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    let mut cfg = StreamConfig::new("fleet-events", "fleet.events.>");
    assert_eq!(cfg.name, "fleet-events");
    assert_eq!(cfg.subject, "fleet.events.>");
    assert_eq!(cfg.storage, StorageType::File);
    assert_eq!(cfg.max_msgs, None);
    assert_eq!(cfg.max_bytes, None);
    assert_eq!(cfg.max_age_ms, None);
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    cfg.storage = StorageType::Memory;
    cfg.max_msgs = Some(1_024);
    cfg.max_bytes = Some(8 * 1_024 * 1_024);
    cfg.max_age_ms = Some(60_000);
    cfg.duplicate_window_ms = 0;

    let stream = NatsStream::new(cfg.clone(), "tenant-edge");
    assert_eq!(stream.config(), &cfg);
    assert!(stream.is_empty());
    assert_eq!(stream.len(), 0);
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.discarded(), 0);
    assert_eq!(stream.ack_floor("worker-a"), None);
}

#[test]
fn nats_stream_clock_advances_monotonically_and_saturates_safely() {
    let mut stream = NatsStream::new(StreamConfig::new("telemetry", "tel.>"), "tenant-a");
    assert_eq!(stream.now_ms(), 0);

    stream.advance_clock(1_500);
    assert_eq!(stream.now_ms(), 1_500);

    stream.advance_clock(u64::MAX);
    assert_eq!(stream.now_ms(), u64::MAX);
    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 1);
}

#[test]
fn nats_stream_file_and_memory_restarts_preserve_empty_invariants() {
    let mut file_stream = NatsStream::new(StreamConfig::new("durable", "d.>"), "tenant-a");
    file_stream.advance_clock(5_000);
    file_stream.restart();
    assert!(file_stream.is_empty());
    assert_eq!(file_stream.first_seq(), 1);
    assert_eq!(file_stream.last_seq(), 0);
    assert_eq!(file_stream.stored_bytes(), 0);

    let mut mem_cfg = StreamConfig::new("ephemeral", "e.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant-a");
    mem_stream.advance_clock(5_000);
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("c1"), None);
}

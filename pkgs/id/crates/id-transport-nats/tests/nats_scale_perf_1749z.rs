//! Integration tests for `id-transport-nats` stream configuration, clock, and restart semantics.

use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

#[test]
fn stream_config_defaults_match_jetstream_constants() {
    let cfg = StreamConfig::new("events-main", "id.events.>");
    assert_eq!(cfg.name, "events-main");
    assert_eq!(cfg.subject, "id.events.>");
    assert_eq!(cfg.storage, StorageType::File);
    assert_eq!(cfg.max_msgs, None);
    assert_eq!(cfg.max_bytes, None);
    assert_eq!(cfg.max_age_ms, None);
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
}

#[test]
fn nats_stream_initial_state_clock_and_restart_preserve_invariants() {
    let mut file_cfg = StreamConfig::new("durable-stream", "id.sync.durable");
    file_cfg.max_msgs = Some(10_000);
    file_cfg.max_bytes = Some(64 * 1024 * 1024);

    let mut file_stream = NatsStream::new(file_cfg.clone(), "tenant-a");
    assert_eq!(file_stream.config(), &file_cfg);
    assert!(file_stream.is_empty());
    assert_eq!(file_stream.len(), 0);
    assert_eq!(file_stream.stored_bytes(), 0);
    // An empty stream's first_seq is last_seq + 1 on current main
    // (JetStream convention: sequences start at 1).
    assert_eq!(file_stream.first_seq(), 1);
    assert_eq!(file_stream.last_seq(), 0);
    assert_eq!(file_stream.discarded(), 0);
    assert_eq!(file_stream.now_ms(), 0);
    assert_eq!(file_stream.ack_floor("consumer-1"), None);

    file_stream.advance_clock(5_000);
    assert_eq!(file_stream.now_ms(), 5_000);
    file_stream.restart();
    assert_eq!(file_stream.now_ms(), 5_000);
    assert!(file_stream.is_empty());

    let mut mem_cfg = StreamConfig::new("ephemeral-stream", "id.sync.ephemeral");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;

    let mut mem_stream = NatsStream::new(mem_cfg, "tenant-b");
    mem_stream.advance_clock(1_000);
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.stored_bytes(), 0);
}

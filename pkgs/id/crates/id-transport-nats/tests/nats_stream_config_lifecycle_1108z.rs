//! Integration contract tests for `id-transport-nats` stream configuration,
//! clock advancement, storage durability modes, and empty-stream lifecycle
//! invariants (`Refs #10215`).

use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

#[test]
fn stream_config_defaults_match_jetstream_contract() {
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    let cfg = StreamConfig::new("id_events", "id.events.>");
    assert_eq!(cfg.name, "id_events");
    assert_eq!(cfg.subject, "id.events.>");
    assert_eq!(cfg.storage, StorageType::File);
    assert_eq!(cfg.max_msgs, None);
    assert_eq!(cfg.max_bytes, None);
    assert_eq!(cfg.max_age_ms, None);
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
}

#[test]
fn empty_file_and_memory_streams_preserve_invariants_across_clock_and_restart() {
    let mut file_cfg = StreamConfig::new("audit_log", "id.audit.>");
    file_cfg.max_msgs = Some(10_000);
    file_cfg.max_bytes = Some(64 * 1024 * 1024);
    file_cfg.max_age_ms = Some(86_400_000);

    let mut file_stream = NatsStream::new(file_cfg, "tenant-alpha");
    assert!(file_stream.is_empty());
    assert_eq!(file_stream.len(), 0);
    assert_eq!(file_stream.stored_bytes(), 0);
    // Runtime adjudication (lane C r2): stream sequences are
    // 1-based on current main; an empty stream reports first_seq 1
    // (last_seq + 1), not 0.
    assert_eq!(file_stream.first_seq(), 1);
    assert_eq!(file_stream.last_seq(), 0);
    assert_eq!(file_stream.discarded(), 0);
    assert_eq!(file_stream.now_ms(), 0);
    assert_eq!(file_stream.ack_floor("worker-1"), None);
    assert_eq!(file_stream.config().storage, StorageType::File);

    file_stream.advance_clock(2_500);
    assert_eq!(file_stream.now_ms(), 2_500);
    file_stream.restart();
    assert!(file_stream.is_empty());
    assert_eq!(file_stream.last_seq(), 0);
    assert_eq!(file_stream.stored_bytes(), 0);

    let mut mem_cfg = StreamConfig::new("ephemeral_presence", "id.presence.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;

    let mut mem_stream = NatsStream::new(mem_cfg, "tenant-beta");
    assert_eq!(mem_stream.config().storage, StorageType::Memory);
    assert_eq!(mem_stream.config().duplicate_window_ms, 0);
    mem_stream.advance_clock(1_000);
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.discarded(), 0);
}

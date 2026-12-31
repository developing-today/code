//! Additive `NatsStream` bounded deduplication, retention eviction, cumulative
//! consumer ack floors, and File vs Memory restart durability tests for
//! `id-transport-nats` (`Refs #10215`).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-perf".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn bounded_dedup_window_and_max_msg_size_enforcement() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("events", "events.>");
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
    cfg.duplicate_window_ms = 5_000;
    cfg.max_msg_size = 16;

    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");
    assert!(
        stream
            .descriptor()
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );

    // Payload over max_msg_size fails before storing anything.
    let oversized = vec![0xABu8; 17];
    assert_eq!(
        stream.append(&envelope("op-big", Some("k-big")), &oversized),
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 16,
            requested: 17,
        })
    );
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);

    // Retry inside duplicate window returns the original sequence without duplicating.
    let first = stream.append(&envelope("op-1", Some("k-1")), b"hello")?;
    assert_eq!(first, StreamOffset(1));
    stream.advance_clock(4_999);
    let dup = stream.append(&envelope("op-1-retry", Some("k-1")), b"hello")?;
    assert_eq!(dup, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    // Retry at/after window boundary appends a fresh sequence.
    stream.advance_clock(1);
    assert_eq!(stream.now_ms(), 5_000);
    let second = stream.append(&envelope("op-1-after", Some("k-1")), b"hello")?;
    assert_eq!(second, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Zero duplicate window stops advertising IDEMPOTENT_APPEND.
    let mut no_dedup_cfg = StreamConfig::new("raw", "raw.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let no_dedup = NatsStream::new(no_dedup_cfg, "tenant:cloud-perf");
    assert!(
        !no_dedup
            .descriptor()
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );
    Ok(())
}

#[test]
fn retention_limits_evict_fifo_and_advance_first_seq() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    cfg.max_age_ms = Some(1_000);

    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");
    assert_eq!(stream.first_seq(), 1);

    let _ = stream.append(&envelope("op-1", None), b"1234")?;
    let _ = stream.append(&envelope("op-2", None), b"5678")?;
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);

    // Adding 4 bytes pushes total to 12 > 10, evicting seq 1.
    let _ = stream.append(&envelope("op-3", None), b"90ab")?;
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 1);

    // Advancing clock past max_age_ms discards remaining records.
    stream.advance_clock(1_000);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.discarded(), 3);
    Ok(())
}

#[test]
fn consumers_ack_independently_and_storage_type_controls_restart_durability()
-> Result<(), PortError> {
    let mut file_stream = NatsStream::new(StreamConfig::new("durable", "d.>"), "tenant:cloud-perf");
    let _ = file_stream.append(&envelope("op-1", Some("id-1")), b"one")?;
    let _ = file_stream.append(&envelope("op-2", Some("id-2")), b"two")?;

    assert_eq!(file_stream.read("c-fast", 10)?.len(), 2);
    file_stream.ack("c-fast", StreamOffset(2))?;
    // Ack floor never moves backwards.
    file_stream.ack("c-fast", StreamOffset(1))?;
    assert_eq!(file_stream.ack_floor("c-fast"), Some(StreamOffset(2)));
    assert_eq!(file_stream.read("c-fast", 10)?.len(), 0);

    // Independent consumer c-slow still sees both records.
    assert_eq!(file_stream.ack_floor("c-slow"), None);
    assert_eq!(file_stream.read("c-slow", 10)?.len(), 2);
    file_stream.ack("c-slow", StreamOffset(1))?;

    // File storage survives restart with records, last_seq, and ack floors intact.
    file_stream.restart();
    assert_eq!(file_stream.len(), 2);
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(file_stream.ack_floor("c-fast"), Some(StreamOffset(2)));
    assert_eq!(file_stream.ack_floor("c-slow"), Some(StreamOffset(1)));
    assert_eq!(file_stream.read("c-slow", 10)?.len(), 1);

    // Memory storage loses all state on restart.
    let mut mem_cfg = StreamConfig::new("ephemeral", "e.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-perf");
    assert!(!mem_stream.descriptor().guarantees.durable);
    let _ = mem_stream.append(&envelope("op-m1", None), b"temp")?;
    mem_stream.ack("c-mem", StreamOffset(1))?;
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("c-mem"), None);
    Ok(())
}

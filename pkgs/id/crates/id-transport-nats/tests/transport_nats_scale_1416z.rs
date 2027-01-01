//! Integration tests for `NatsStream` cloud scale retention, multi-consumer
//! ack-floor tracking, storage restart semantics, and size-limit enforcement.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn envelope(op_id: &str, idempotency_key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op_id.to_owned(),
        idempotency_key: idempotency_key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale".to_owned(),
        authorization_scope: "scope:stream".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op_id}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn descriptor_declares_ordered_stream_capabilities_and_defaults() {
    let config = StreamConfig::new("events", "events.>");
    assert_eq!(config.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(config.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let stream = NatsStream::new(config, "tenant:cloud-scale");
    let desc = stream.descriptor();
    assert_eq!(desc.kind, PortKind::MessageStream);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.scope, "tenant:cloud-scale");
    // Main's descriptor requires nothing and offers the stream
    // capabilities as optional (see FIXES.md premise notes).
    assert!(desc.required_capabilities.is_empty());
    assert!(
        desc.optional_capabilities
            .contains(&CapabilityId::ORDERED_STREAM)
    );
    assert!(
        desc.optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );
    assert!(
        !desc
            .optional_capabilities
            .contains(&CapabilityId::RANGE_READ)
    );
    assert!(
        !desc
            .optional_capabilities
            .contains(&CapabilityId::ATOMIC_OUTBOX)
    );
}

#[test]
fn retention_limits_and_multi_consumer_ack_floors_operate_independently() -> Result<(), PortError> {
    let mut config = StreamConfig::new("scale", "scale.>");
    config.max_msgs = Some(4);
    config.max_age_ms = Some(500);
    let mut stream = NatsStream::new(config, "tenant:cloud-scale");

    for seq in 1_u64..=6 {
        let op = format!("op-{seq}");
        let offset = stream.append(&envelope(&op, None), op.as_bytes())?;
        assert_eq!(offset, StreamOffset(seq));
        stream.advance_clock(100);
    }

    // max_msgs=4 retains sequences 3..=6 and discards 1..=2.
    assert_eq!(stream.len(), 4);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 6);
    assert_eq!(stream.discarded(), 2);

    // Independent consumers advance their ack floors without interfering.
    stream.ack("consumer-fast", StreamOffset(5))?;
    stream.ack("consumer-slow", StreamOffset(3))?;
    assert_eq!(stream.ack_floor("consumer-fast"), Some(StreamOffset(5)));
    assert_eq!(stream.ack_floor("consumer-slow"), Some(StreamOffset(3)));

    let fast_batch = stream.read("consumer-fast", 10)?;
    assert_eq!(fast_batch.len(), 1);
    assert_eq!(fast_batch[0].offset, StreamOffset(6));

    let slow_batch = stream.read("consumer-slow", 2)?;
    assert_eq!(slow_batch.len(), 2);
    assert_eq!(slow_batch[0].offset, StreamOffset(4));
    assert_eq!(slow_batch[1].offset, StreamOffset(5));

    // Stale ack must not rewind a consumer's monotonic floor.
    stream.ack("consumer-fast", StreamOffset(2))?;
    assert_eq!(stream.ack_floor("consumer-fast"), Some(StreamOffset(5)));
    Ok(())
}

#[test]
fn memory_vs_file_restart_and_max_msg_size_enforcement() -> Result<(), PortError> {
    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.max_msg_size = 8;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");

    let oversized = mem_stream.append(&envelope("big", None), b"123456789");
    assert!(matches!(
        oversized,
        Err(PortError::LimitExceeded {
            declared: 8,
            requested: 9,
            ..
        })
    ));

    let first = mem_stream.append(&envelope("m1", Some("dedup-1")), b"ok")?;
    assert_eq!(first, StreamOffset(1));
    assert_eq!(mem_stream.len(), 1);

    // Memory-backed stream drops records on restart.
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);

    // File-backed stream retains records and active idempotency keys across restart.
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 1_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");
    let f1 = file_stream.append(&envelope("f1", Some("key-a")), b"payload")?;
    file_stream.restart();
    assert_eq!(file_stream.len(), 1);
    let dup = file_stream.append(&envelope("f1-retry", Some("key-a")), b"payload")?;
    assert_eq!(dup, f1);
    Ok(())
}

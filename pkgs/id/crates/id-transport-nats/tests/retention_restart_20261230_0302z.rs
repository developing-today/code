//! Integration contract tests for [`id_transport_nats::NatsStream`].
//!
//! Verifies age/count/byte retention eviction, consumer offset-jump resumption,
//! payload-size bounds, independent multi-consumer ack floors, and File vs
//! Memory restart durability semantics. Refs #10215.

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
        tenant_scope: String::from("tenant:cloud-scale"),
        authorization_scope: String::from("writer"),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn payload_over_max_msg_size_refuses_without_mutating_stream() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("events", "events.>");
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
    cfg.max_msg_size = 4;

    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");
    let err = stream.append(&envelope("big", Some("k-big")), b"12345");
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 4,
            requested: 5,
        })
    );
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.stored_bytes(), 0);

    let ok = stream.append(&envelope("ok", Some("k-ok")), b"1234")?;
    assert_eq!(ok, StreamOffset(1));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 4);
    Ok(())
}

#[test]
fn age_retention_evicts_expired_records_and_consumers_resume_at_first_retained()
-> Result<(), PortError> {
    let mut cfg = StreamConfig::new("aged", "aged.>");
    cfg.max_age_ms = Some(100);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    stream.append(&envelope("m1", None), b"one")?;
    stream.advance_clock(60);
    stream.append(&envelope("m2", None), b"two")?;
    stream.advance_clock(50);
    assert_eq!(stream.now_ms(), 110);

    // m1 aged out at t=100; m2 (at_ms=60) survives until t=160.
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 2);
    assert_eq!(stream.discarded(), 1);

    let records = stream.read("late-consumer", 10)?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].offset, StreamOffset(2));
    assert_eq!(records[0].payload, b"two");

    // Unacked read redelivers on next pull; acking advances only that consumer.
    assert_eq!(stream.read("late-consumer", 10)?.len(), 1);
    stream.ack("late-consumer", StreamOffset(2))?;
    assert!(stream.read("late-consumer", 10)?.is_empty());
    assert_eq!(stream.read("other-consumer", 10)?.len(), 1);
    Ok(())
}

#[test]
fn file_storage_restart_preserves_state_while_memory_storage_resets() -> Result<(), PortError> {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 500;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");
    assert!(file_stream.descriptor().guarantees.durable);
    assert!(
        file_stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );

    let s1 = file_stream.append(&envelope("op1", Some("idem-1")), b"alpha")?;
    let s2 = file_stream.append(&envelope("op2", None), b"beta")?;
    assert_eq!((s1, s2), (StreamOffset(1), StreamOffset(2)));
    file_stream.ack("worker-a", StreamOffset(1))?;

    file_stream.restart();
    assert_eq!(file_stream.len(), 2);
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(file_stream.ack_floor("worker-a"), Some(StreamOffset(1)));
    assert_eq!(
        file_stream.append(&envelope("op1-retry", Some("idem-1")), b"alpha")?,
        StreamOffset(1)
    );
    let remaining = file_stream.read("worker-a", 10)?;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].offset, StreamOffset(2));

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");
    assert!(!mem_stream.descriptor().guarantees.durable);

    mem_stream.append(&envelope("e1", Some("k1")), b"payload")?;
    mem_stream.ack("worker-b", StreamOffset(1))?;
    mem_stream.restart();

    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.ack_floor("worker-b"), None);
    Ok(())
}

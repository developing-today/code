//! Cloud-scale contract tests for `id_transport_nats` (`NatsStream`):
//! descriptor guarantees, payload size caps, multi-consumer independent ack
//! floors, retention-gap jumps, and `File` vs `Memory` restart behavior
//! (`#10215`, slice `9110-08`).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale".to_owned(),
        authorization_scope: "service".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn descriptor_reflects_storage_durability_limits_and_dedup_capability() {
    let file_cfg = StreamConfig::new("orders", "orders.>");
    assert_eq!(file_cfg.storage, StorageType::File);
    assert_eq!(file_cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(file_cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");
    let file_desc = file_stream.descriptor();
    assert_eq!(file_desc.kind, PortKind::MessageStream);
    assert_eq!(file_desc.resource_id, "nats-stream:orders");
    assert_eq!(file_desc.scope, "tenant:cloud-scale");
    assert!(file_desc.guarantees.ordered);
    assert!(file_desc.guarantees.durable);
    assert!(!file_desc.guarantees.exactly_once);
    assert_eq!(
        file_desc.limits.max_message_bytes,
        Some(DEFAULT_MAX_MSG_SIZE)
    );
    assert!(file_desc.advertises(CapabilityId::ORDERED_STREAM));
    assert!(file_desc.advertises(CapabilityId::IDEMPOTENT_APPEND));

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;
    mem_cfg.max_msg_size = 256;
    let mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");
    let mem_desc = mem_stream.descriptor();
    assert!(!mem_desc.guarantees.durable);
    assert_eq!(mem_desc.limits.max_message_bytes, Some(256));
    assert!(mem_desc.advertises(CapabilityId::ORDERED_STREAM));
    assert!(!mem_desc.advertises(CapabilityId::IDEMPOTENT_APPEND));
}

#[test]
fn max_msg_size_accepts_exact_cap_and_rejects_oversized_without_mutating_state()
-> Result<(), PortError> {
    let mut cfg = StreamConfig::new("capped", "capped.>");
    cfg.max_msg_size = 4;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    let ok_offset = stream.append(&make_envelope("fit", None), b"1234")?;
    assert_eq!(ok_offset, StreamOffset(1));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 4);

    let err = stream.append(&make_envelope("too-big", None), b"12345");
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 4,
            requested: 5,
        })
    );
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.stored_bytes(), 4);
    Ok(())
}

#[test]
fn independent_consumers_redelivery_and_retention_gap_recovery() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("events", "events.>");
    cfg.max_msgs = Some(3);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    for idx in 1_u64..=3_u64 {
        let op = format!("ev-{idx}");
        let off = stream.append(&make_envelope(&op, None), op.as_bytes())?;
        assert_eq!(off, StreamOffset(idx));
    }

    // Zero max returns empty batch without advancing floor.
    assert!(stream.read("fast", 0)?.is_empty());
    assert_eq!(stream.ack_floor("fast"), None);

    // Unacked read redelivers identical records.
    let first_read = stream.read("fast", 2)?;
    let second_read = stream.read("fast", 2)?;
    assert_eq!(first_read, second_read);
    assert_eq!(first_read.len(), 2);
    assert_eq!(first_read[0].offset, StreamOffset(1));
    assert_eq!(first_read[1].offset, StreamOffset(2));

    // Fast consumer advances to 2 while slow consumer stays at 1.
    stream.ack("fast", StreamOffset(2))?;
    stream.ack("slow", StreamOffset(1))?;
    assert_eq!(stream.ack_floor("fast"), Some(StreamOffset(2)));
    assert_eq!(stream.ack_floor("slow"), Some(StreamOffset(1)));

    // Append 3 more records so retention discards seq 1..=3.
    for idx in 4_u64..=6_u64 {
        let op = format!("ev-{idx}");
        let _off = stream.append(&make_envelope(&op, None), op.as_bytes())?;
    }
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.last_seq(), 6);
    assert_eq!(stream.discarded(), 3);

    // Slow consumer resumes at first retained sequence (4), seeing the jump.
    let slow_batch = stream.read("slow", 10)?;
    assert_eq!(slow_batch.len(), 3);
    assert_eq!(slow_batch[0].offset, StreamOffset(4));
    assert_eq!(slow_batch[2].offset, StreamOffset(6));
    Ok(())
}

#[test]
fn age_retention_and_file_vs_memory_restart_semantics() -> Result<(), PortError> {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.max_age_ms = Some(500);
    file_cfg.duplicate_window_ms = 200;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");

    let s1 = file_stream.append(&make_envelope("a", Some("k-a")), b"alpha")?;
    file_stream.advance_clock(100);
    let s2 = file_stream.append(&make_envelope("b", Some("k-b")), b"beta")?;
    file_stream.ack("worker", s1)?;

    // Restart preserves records, consumers, sequence counter, and in-window dedup.
    file_stream.restart();
    assert_eq!(file_stream.len(), 2);
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(file_stream.ack_floor("worker"), Some(s1));
    assert_eq!(
        file_stream.append(&make_envelope("b-retry", Some("k-b")), b"beta")?,
        s2
    );

    // Advance past max_age_ms for s1 (0 + 500 <= 500) while s2 (100 + 500 > 500) remains.
    file_stream.advance_clock(400);
    assert_eq!(file_stream.now_ms(), 500);
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.first_seq(), 2);
    assert_eq!(file_stream.discarded(), 1);

    // Memory storage loses all records, consumers, and sequence counter on restart.
    let mut mem_cfg = StreamConfig::new("volatile", "volatile.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");
    let m1 = mem_stream.append(&make_envelope("m1", Some("mk1")), b"data")?;
    mem_stream.ack("c1", m1)?;
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.ack_floor("c1"), None);
    let m_after = mem_stream.append(&make_envelope("m1-after", Some("mk1")), b"data")?;
    assert_eq!(m_after, StreamOffset(1));
    Ok(())
}

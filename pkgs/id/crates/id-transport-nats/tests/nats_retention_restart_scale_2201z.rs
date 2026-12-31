//! Integration tests for `id-transport-nats` multi-consumer ack floors,
//! combined retention bounds (`max_msgs`, `max_bytes`, `max_age_ms`),
//! deduplication window expiry, and `File` vs `Memory` restart semantics.
//!
//! Refs #10215, #25105.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op_id: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op_id.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-2201z".to_owned(),
        authorization_scope: "service".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op_id}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_ack_floors_are_independent_and_monotonic() {
    let config = StreamConfig::new("orders", "orders.>");
    assert_eq!(config.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(config.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let mut stream = NatsStream::new(config, "tenant:cloud-2201z");
    assert_eq!(stream.descriptor().kind, PortKind::MessageStream);
    assert!(stream.descriptor().guarantees.durable);
    assert!(stream.descriptor().advertises(CapabilityId::ORDERED_STREAM));
    assert!(
        stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);

    for idx in 1..=6_u64 {
        let op = format!("op-{idx}");
        let res = stream.append(&make_envelope(&op, None), op.as_bytes());
        assert_eq!(res, Ok(StreamOffset(idx)));
    }
    assert_eq!(stream.len(), 6);
    assert_eq!(stream.ack_floor("alpha"), None);
    assert_eq!(stream.ack_floor("beta"), None);

    assert_eq!(stream.ack("alpha", StreamOffset(4)), Ok(()));
    assert_eq!(stream.ack_floor("alpha"), Some(StreamOffset(4)));
    assert_eq!(stream.ack_floor("beta"), None);

    // Rewinding alpha's ack floor is ignored.
    assert_eq!(stream.ack("alpha", StreamOffset(2)), Ok(()));
    assert_eq!(stream.ack_floor("alpha"), Some(StreamOffset(4)));

    let alpha_batch = stream.read("alpha", 10);
    assert!(alpha_batch.is_ok());
    if let Ok(records) = alpha_batch {
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].offset, StreamOffset(5));
        assert_eq!(records[1].offset, StreamOffset(6));
    }

    let beta_batch = stream.read("beta", 3);
    assert!(beta_batch.is_ok());
    if let Ok(records) = beta_batch {
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].offset, StreamOffset(1));
        assert_eq!(records[2].offset, StreamOffset(3));
    }
}

#[test]
fn combined_retention_limits_evict_oldest_and_advance_first_seq() {
    let mut config = StreamConfig::new("events", "events.>");
    config.max_msgs = Some(4);
    config.max_bytes = Some(10);
    config.max_age_ms = Some(500);
    let mut stream = NatsStream::new(config, "tenant:cloud-2201z");

    assert_eq!(
        stream.append(&make_envelope("e1", None), b"aaaa"),
        Ok(StreamOffset(1))
    );
    stream.advance_clock(200);
    assert_eq!(
        stream.append(&make_envelope("e2", None), b"bbbb"),
        Ok(StreamOffset(2))
    );
    stream.advance_clock(200);
    // Adding 4 bytes pushes total to 12 > max_bytes(10), discarding e1.
    assert_eq!(
        stream.append(&make_envelope("e3", None), b"cccc"),
        Ok(StreamOffset(3))
    );
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);

    // At t=700, e2 (at_ms=200, age=500) expires while e3 (at_ms=400, age=300) stays.
    stream.advance_clock(300);
    assert_eq!(stream.now_ms(), 700);
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 2);

    // Consumer behind first_seq jumps cleanly to seq 3.
    let caught = stream.read("late-reader", 10);
    assert!(caught.is_ok());
    if let Ok(records) = caught {
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].offset, StreamOffset(3));
    }
}

#[test]
fn file_and_memory_restart_and_payload_size_limit_behave_as_specified() {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 1_000;
    file_cfg.max_msg_size = 8;
    let mut durable = NatsStream::new(file_cfg, "tenant:cloud-2201z");

    assert_eq!(
        durable.append(&make_envelope("big", None), b"123456789"),
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 8,
            requested: 9,
        })
    );
    assert!(durable.is_empty());

    let s1 = durable.append(&make_envelope("a1", Some("dedup-k")), b"hello");
    assert_eq!(s1, Ok(StreamOffset(1)));
    assert_eq!(durable.ack("worker", StreamOffset(1)), Ok(()));

    durable.restart();
    assert_eq!(durable.len(), 1);
    assert_eq!(durable.ack_floor("worker"), Some(StreamOffset(1)));
    // Dedup survives File restart inside window.
    assert_eq!(
        durable.append(&make_envelope("a1-retry", Some("dedup-k")), b"hello"),
        Ok(StreamOffset(1))
    );
    // Past window, same key appends a new sequence.
    durable.advance_clock(1_000);
    assert_eq!(
        durable.append(&make_envelope("a2", Some("dedup-k")), b"hello"),
        Ok(StreamOffset(2))
    );

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;
    let mut mem = NatsStream::new(mem_cfg, "tenant:cloud-2201z");
    assert!(!mem.descriptor().guarantees.durable);
    assert!(
        !mem.descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    assert_eq!(
        mem.append(&make_envelope("m1", Some("k")), b"x"),
        Ok(StreamOffset(1))
    );
    assert_eq!(mem.ack("c", StreamOffset(1)), Ok(()));

    mem.restart();
    assert!(mem.is_empty());
    assert_eq!(mem.stored_bytes(), 0);
    assert_eq!(mem.last_seq(), 0);
    assert_eq!(mem.ack_floor("c"), None);
}

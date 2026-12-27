#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op_id: &str, idempotency_key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op_id.to_string(),
        idempotency_key: idempotency_key.map(str::to_string),
        tenant_scope: "tenant:lane-c-0502z".to_string(),
        authorization_scope: "service".to_string(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op_id}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn defaults_and_descriptor_reflect_storage_and_dedup_window() {
    let mut cfg = StreamConfig::new("events", "id.events");
    assert_eq!(cfg.storage, StorageType::File);
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let file_stream = NatsStream::new(cfg.clone(), "tenant:alpha");
    let desc = file_stream.descriptor();
    assert!(desc.guarantees.ordered);
    assert!(desc.guarantees.durable);
    assert!(!desc.guarantees.exactly_once);
    assert!(
        desc.optional_capabilities
            .contains(&CapabilityId::ORDERED_STREAM)
    );
    assert!(
        desc.optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );
    assert_eq!(desc.limits.max_message_bytes, Some(DEFAULT_MAX_MSG_SIZE));

    cfg.storage = StorageType::Memory;
    cfg.duplicate_window_ms = 0;
    let mem_stream = NatsStream::new(cfg, "tenant:alpha");
    let mem_desc = mem_stream.descriptor();
    assert!(!mem_desc.guarantees.durable);
    assert!(
        !mem_desc
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );
}

#[test]
fn retention_limits_evict_by_max_msgs_max_bytes_and_max_age() {
    let mut cfg = StreamConfig::new("bounded", "id.bounded");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    cfg.max_age_ms = Some(1_000);
    let mut stream = NatsStream::new(cfg, "tenant:beta");

    let o1 = stream
        .append(&make_envelope("op-1", None), b"1234")
        .unwrap();
    let o2 = stream
        .append(&make_envelope("op-2", None), b"5678")
        .unwrap();
    assert_eq!(o1, StreamOffset(1));
    assert_eq!(o2, StreamOffset(2));
    assert_eq!(stream.stored_bytes(), 8);

    // Appending 4 more bytes exceeds max_bytes=10, evicting seq 1.
    let o3 = stream
        .append(&make_envelope("op-3", None), b"90ab")
        .unwrap();
    assert_eq!(o3, StreamOffset(3));
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.discarded(), 1);

    // Advancing clock by max_age_ms evicts all aged records while keeping last_seq monotonic.
    stream.advance_clock(1_000);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 3);
}

#[test]
fn duplicate_window_deduplicates_within_window_and_expires_at_boundary() {
    let mut cfg = StreamConfig::new("dedup", "id.dedup");
    cfg.duplicate_window_ms = 500;
    let mut stream = NatsStream::new(cfg, "tenant:gamma");

    let first = stream
        .append(&make_envelope("op-a", Some("key-1")), b"payload")
        .unwrap();
    stream.advance_clock(499);
    let dup = stream
        .append(&make_envelope("op-a-retry", Some("key-1")), b"payload")
        .unwrap();
    assert_eq!(first, dup);
    assert_eq!(stream.len(), 1);

    // Exactly at window boundary (now_ms == 500), key expires and a new seq is assigned.
    stream.advance_clock(1);
    let after = stream
        .append(&make_envelope("op-a-late", Some("key-1")), b"payload")
        .unwrap();
    assert_eq!(after, StreamOffset(2));
    assert_eq!(stream.len(), 2);
}

#[test]
fn file_and_memory_restarts_preserve_or_clear_state_as_contracted() {
    let mut file_cfg = StreamConfig::new("durable", "id.durable");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 1_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:delta");

    let s1 = file_stream
        .append(&make_envelope("op-1", Some("k1")), b"one")
        .unwrap();
    let s2 = file_stream
        .append(&make_envelope("op-2", Some("k2")), b"two")
        .unwrap();
    file_stream.ack("worker-a", s1).unwrap();
    file_stream.restart();

    assert_eq!(file_stream.ack_floor("worker-a"), Some(s1));
    assert_eq!(file_stream.last_seq(), s2.0);
    // Dedup index rebuilt from retained records inside window.
    let retry = file_stream
        .append(&make_envelope("op-1-retry", Some("k1")), b"one")
        .unwrap();
    assert_eq!(retry, s1);

    let mut mem_cfg = StreamConfig::new("ephemeral", "id.ephemeral");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:delta");
    mem_stream
        .append(&make_envelope("op-1", None), b"x")
        .unwrap();
    mem_stream.ack("worker-b", StreamOffset(1)).unwrap();
    mem_stream.restart();

    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("worker-b"), None);
}

#[test]
fn oversized_payload_returns_limit_exceeded_without_mutating_stream() {
    let mut cfg = StreamConfig::new("tiny", "id.tiny");
    cfg.max_msg_size = 4;
    let mut stream = NatsStream::new(cfg, "tenant:eps");

    let err = stream
        .append(&make_envelope("op-big", None), b"12345")
        .unwrap_err();
    assert_eq!(
        err,
        PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 4,
            requested: 5,
        }
    );
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);
}

#[test]
fn independent_consumers_and_monotonic_ack_floors() {
    let mut stream = NatsStream::new(StreamConfig::new("fanout", "id.fanout"), "tenant:zeta");
    for i in 1..=3 {
        stream
            .append(&make_envelope(&format!("op-{i}"), None), &[i as u8])
            .unwrap();
    }

    stream.ack("c1", StreamOffset(2)).unwrap();
    // Acking backwards must never lower the floor.
    stream.ack("c1", StreamOffset(1)).unwrap();
    assert_eq!(stream.ack_floor("c1"), Some(StreamOffset(2)));
    assert_eq!(stream.ack_floor("c2"), None);

    let c1_batch = stream.read("c1", 10).unwrap();
    let c2_batch = stream.read("c2", 2).unwrap();
    assert_eq!(c1_batch.len(), 1);
    assert_eq!(c1_batch[0].offset, StreamOffset(3));
    assert_eq!(c2_batch.len(), 2);
    assert_eq!(c2_batch[0].offset, StreamOffset(1));
    assert_eq!(c2_batch[1].offset, StreamOffset(2));
}

//! Retention, idempotency window, consumer ack-floor jump, payload limit,
//! and restart durability contract tests for `id-transport-nats` (Refs #10215).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-c-2056z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn retention_limits_evict_oldest_and_consumer_resumes_at_first_retained_seq() {
    let mut cfg = StreamConfig::new("cloud-events", "cloud.>");
    cfg.max_msgs = Some(2);
    cfg.max_bytes = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c-2056z");

    let s1 = stream.append(&envelope("op-1", None), b"12345").unwrap();
    let s2 = stream.append(&envelope("op-2", None), b"67890").unwrap();
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(s2, StreamOffset(2));
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 10);
    assert_eq!(stream.discarded(), 0);

    // Consumer acks offset 1 before eviction advances first_seq past it.
    stream.ack("c-slow", StreamOffset(1)).unwrap();
    assert_eq!(stream.ack_floor("c-slow"), Some(StreamOffset(1)));

    // Appending a 6-byte message exceeds both max_msgs (2) and max_bytes (10),
    // evicting seq 1 and seq 2 so only seq 3 remains.
    let s3 = stream.append(&envelope("op-3", None), b"abcdef").unwrap();
    assert_eq!(s3, StreamOffset(3));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 6);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.discarded(), 2);

    // Consumer with stale floor (1) sees the jump directly to seq 3.
    let records = stream.read("c-slow", 10).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].offset, StreamOffset(3));
    assert_eq!(records[0].payload, b"abcdef");

    // Non-monotonic ack never moves floor backwards.
    stream.ack("c-slow", StreamOffset(3)).unwrap();
    stream.ack("c-slow", StreamOffset(2)).unwrap();
    assert_eq!(stream.ack_floor("c-slow"), Some(StreamOffset(3)));
    assert!(stream.read("c-slow", 10).unwrap().is_empty());
}

#[test]
fn duplicate_window_bounds_dedup_and_zero_window_withdraws_capability() {
    let mut cfg = StreamConfig::new("dedup-events", "dedup.>");
    cfg.duplicate_window_ms = 5_000;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c-2056z");

    let first = stream
        .append(&envelope("op-a", Some("key-1")), b"v1")
        .unwrap();
    stream.advance_clock(4_999);
    let within = stream
        .append(&envelope("op-a-retry", Some("key-1")), b"v1")
        .unwrap();
    assert_eq!(within, first);
    assert_eq!(stream.len(), 1);

    // Exactly at window expiry (5000ms), retry appends a new sequence.
    stream.advance_clock(1);
    let after = stream
        .append(&envelope("op-a-late", Some("key-1")), b"v1")
        .unwrap();
    assert_eq!(after, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Zero duplicate window withdraws IDEMPOTENT_APPEND from descriptor & negotiation.
    let mut no_dedup_cfg = StreamConfig::new("raw-events", "raw.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let no_dedup = NatsStream::new(no_dedup_cfg, "tenant:cloud-c-2056z");
    assert!(
        !no_dedup
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    assert!(
        no_dedup
            .negotiate(&OperationRequest {
                required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
                protocol_version: PORT_CONTRACT_VERSION,
            })
            .is_err()
    );
}

#[test]
fn max_msg_size_refusal_and_file_vs_memory_restart_durability() {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_msg_size = 4;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-c-2056z");

    let err = file_stream
        .append(&envelope("too-big", None), b"12345")
        .unwrap_err();
    assert!(matches!(
        err,
        PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 4,
            requested: 5,
        }
    ));
    assert!(file_stream.is_empty());

    let seq = file_stream
        .append(&envelope("ok", Some("k-file")), b"1234")
        .unwrap();
    file_stream.ack("c-file", seq).unwrap();
    file_stream.restart();

    // File storage retains records, sequence counter, ack floor, and active dedup keys.
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.last_seq(), 1);
    assert_eq!(file_stream.ack_floor("c-file"), Some(StreamOffset(1)));
    assert_eq!(
        file_stream
            .append(&envelope("ok-retry", Some("k-file")), b"1234")
            .unwrap(),
        StreamOffset(1)
    );

    // Memory storage clears state on restart and is not advertised durable.
    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-c-2056z");
    assert!(!mem_stream.descriptor().guarantees.durable);
    let _ = mem_stream
        .append(&envelope("m1", Some("k-mem")), b"hi")
        .unwrap();
    mem_stream.ack("c-mem", StreamOffset(1)).unwrap();
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.last_seq(), 0);
    assert!(mem_stream.ack_floor("c-mem").is_none());
}

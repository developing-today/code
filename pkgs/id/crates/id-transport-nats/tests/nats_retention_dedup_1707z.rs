//! Retention, deduplication, consumer ack-floor, and restart contract tests
//! for `id-transport-nats` (slice 9110-08, Refs #10215).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-c".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn default_config_and_descriptor_reflect_file_vs_memory_durability_and_dedup_capability() {
    let default_cfg = StreamConfig::new("events", "events.>");
    assert_eq!(default_cfg.storage, StorageType::File);
    assert_eq!(default_cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(default_cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let file_stream = NatsStream::new(default_cfg, "tenant:cloud-c");
    assert_eq!(file_stream.descriptor().kind, PortKind::MessageStream);
    assert_eq!(file_stream.descriptor().resource_id, "nats-stream:events");
    assert!(file_stream.descriptor().guarantees.ordered);
    assert!(file_stream.descriptor().guarantees.durable);
    assert!(!file_stream.descriptor().guarantees.exactly_once);
    assert!(
        file_stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    assert!(
        file_stream
            .negotiate(&OperationRequest {
                required_capabilities: vec![
                    CapabilityId::ORDERED_STREAM,
                    CapabilityId::IDEMPOTENT_APPEND,
                ],
                protocol_version: PORT_CONTRACT_VERSION,
            })
            .is_ok()
    );

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;
    let mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-c");
    assert!(!mem_stream.descriptor().guarantees.durable);
    assert!(
        !mem_stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    assert_eq!(
        mem_stream.negotiate(&OperationRequest {
            required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
            protocol_version: PORT_CONTRACT_VERSION,
        }),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::IDEMPOTENT_APPEND,
            port: PortKind::MessageStream,
        })
    );
}

#[test]
fn combined_age_count_and_byte_limits_evict_oldest_and_lagging_consumers_jump_to_first_seq() {
    let mut cfg = StreamConfig::new("telemetry", "telemetry.>");
    cfg.max_age_ms = Some(100);
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c");

    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);

    let o1 = stream.append(&envelope("m1", None), b"aaaa").unwrap();
    stream.advance_clock(40);
    let o2 = stream.append(&envelope("m2", None), b"bbbb").unwrap();
    stream.advance_clock(40);
    // Adding 4 bytes brings total to 12 > max_bytes (10), evicting m1.
    let o3 = stream.append(&envelope("m3", None), b"cccc").unwrap();

    assert_eq!(o1, StreamOffset(1));
    assert_eq!(o2, StreamOffset(2));
    assert_eq!(o3, StreamOffset(3));
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);

    // Consumer acked seq 1 before eviction; next read resumes at first retained seq (2).
    stream.ack("lagging", StreamOffset(1)).unwrap();
    let seen = stream.read("lagging", 10).unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].offset, StreamOffset(2));
    assert_eq!(seen[1].offset, StreamOffset(3));

    // Advance clock to t=140: m2 (at t=40) reaches age 100 and expires; m3 (at t=80) survives.
    stream.advance_clock(60);
    assert_eq!(stream.now_ms(), 140);
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.discarded(), 2);

    // Advance clock to t=180: m3 expires; empty stream reports first_seq == last_seq + 1.
    stream.advance_clock(40);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 3);
}

#[test]
fn independent_consumers_redeliver_until_acked_and_floors_never_rewind() {
    let mut stream = NatsStream::new(StreamConfig::new("work", "work.>"), "tenant:cloud-c");
    for i in 1..=5 {
        let op = format!("job-{i}");
        stream.append(&envelope(&op, None), op.as_bytes()).unwrap();
    }

    assert_eq!(stream.ack_floor("alpha"), None);
    let first_pull = stream.read("alpha", 2).unwrap();
    let second_pull = stream.read("alpha", 2).unwrap();
    assert_eq!(first_pull, second_pull);
    assert_eq!(first_pull[0].offset, StreamOffset(1));
    assert_eq!(first_pull[1].offset, StreamOffset(2));

    stream.ack("alpha", StreamOffset(3)).unwrap();
    stream.ack("beta", StreamOffset(1)).unwrap();
    assert_eq!(stream.ack_floor("alpha"), Some(StreamOffset(3)));
    assert_eq!(stream.ack_floor("beta"), Some(StreamOffset(1)));

    // Stale ack on alpha does not rewind; beta remains independent.
    stream.ack("alpha", StreamOffset(1)).unwrap();
    assert_eq!(stream.ack_floor("alpha"), Some(StreamOffset(3)));

    let alpha_next = stream.read("alpha", 10).unwrap();
    let beta_next = stream.read("beta", 10).unwrap();
    assert_eq!(alpha_next.len(), 2);
    assert_eq!(alpha_next[0].offset, StreamOffset(4));
    assert_eq!(beta_next.len(), 4);
    assert_eq!(beta_next[0].offset, StreamOffset(2));
}

#[test]
fn payload_over_max_msg_size_is_rejected_without_advancing_sequence_or_dedup() {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msg_size = 4;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c");

    let err = stream
        .append(&envelope("too-big", Some("k-big")), b"12345")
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

    // Same idempotency key succeeds once payload fits within max_msg_size.
    let ok = stream
        .append(&envelope("fits", Some("k-big")), b"1234")
        .unwrap();
    assert_eq!(ok, StreamOffset(1));
}

#[test]
fn file_restart_rebuilds_dedup_only_for_retained_records_while_memory_restart_clears_all() {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_msgs = Some(1);
    file_cfg.duplicate_window_ms = 500;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-c");

    let s1 = file_stream
        .append(&envelope("op1", Some("key-1")), b"one")
        .unwrap();
    let s2 = file_stream
        .append(&envelope("op2", Some("key-2")), b"two")
        .unwrap();
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(s2, StreamOffset(2));
    // op1 was discarded by max_msgs=1, but before restart key-1 is still in dedup.
    file_stream.ack("c1", StreamOffset(2)).unwrap();

    // After restart, dedup index is rebuilt only from retained messages (op2).
    file_stream.restart();
    assert_eq!(file_stream.ack_floor("c1"), Some(StreamOffset(2)));
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(
        file_stream
            .append(&envelope("op2-dup", Some("key-2")), b"two")
            .unwrap(),
        StreamOffset(2)
    );
    // key-1 was discarded before restart, so retrying it appends a new sequence.
    let s3 = file_stream
        .append(&envelope("op1-retry", Some("key-1")), b"one")
        .unwrap();
    assert_eq!(s3, StreamOffset(3));

    let mut mem_cfg = StreamConfig::new("volatile", "volatile.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-c");
    mem_stream
        .append(&envelope("m1", Some("mk1")), b"data")
        .unwrap();
    mem_stream.ack("c1", StreamOffset(1)).unwrap();
    mem_stream.restart();

    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.ack_floor("c1"), None);
}

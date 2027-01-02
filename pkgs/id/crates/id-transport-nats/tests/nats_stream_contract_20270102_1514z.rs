//! Contract tests for `id_transport_nats::NatsStream` (#10215).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-c".to_owned(),
        authorization_scope: "service".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn descriptor_reflects_storage_durability_and_duplicate_window_capability() {
    let default_cfg = StreamConfig::new("events", "events.>");
    assert_eq!(default_cfg.storage, StorageType::File);
    assert_eq!(default_cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(default_cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let file_stream = NatsStream::new(default_cfg, "tenant:cloud-c");
    let desc = file_stream.descriptor();
    assert_eq!(desc.kind, PortKind::MessageStream);
    assert_eq!(desc.resource_id, "nats-stream:events");
    assert!(desc.guarantees.ordered);
    assert!(desc.guarantees.durable);
    assert!(!desc.guarantees.exactly_once);
    assert!(
        desc.optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );

    let mut mem_cfg = StreamConfig::new("ephemeral", "eph.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.duplicate_window_ms = 0;
    let mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-c");
    assert!(!mem_stream.descriptor().guarantees.durable);
    let req = OperationRequest {
        required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        mem_stream.negotiate(&req),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::IDEMPOTENT_APPEND,
            port: PortKind::MessageStream,
        })
    );
}

#[test]
fn max_msg_size_rejects_oversized_payload_before_mutation() {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msg_size = 8;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c");

    let err = stream.append(&make_envelope("big", Some("k1")), b"123456789");
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 8,
            requested: 9,
        })
    );
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.stored_bytes(), 0);
}

#[test]
fn dedup_window_coalesces_retries_and_expires_deterministically() {
    let mut cfg = StreamConfig::new("dedup", "dedup.>");
    cfg.duplicate_window_ms = 5_000;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c");

    let first = stream.append(&make_envelope("op-1", Some("idem-1")), b"payload-a");
    assert_eq!(first, Ok(StreamOffset(1)));

    stream.advance_clock(4_999);
    let retry_inside = stream.append(&make_envelope("op-1b", Some("idem-1")), b"payload-a");
    assert_eq!(retry_inside, Ok(StreamOffset(1)));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.last_seq(), 1);

    // At exact expiry (5000ms), key is evicted and a new sequence is assigned.
    stream.advance_clock(1);
    let retry_after = stream.append(&make_envelope("op-2", Some("idem-1")), b"payload-b");
    assert_eq!(retry_after, Ok(StreamOffset(2)));
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.last_seq(), 2);
}

#[test]
fn retention_limits_and_independent_cumulative_consumer_ack_floors() {
    let mut cfg = StreamConfig::new("retain", "retain.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(12);
    cfg.max_age_ms = Some(10_000);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-c");

    assert_eq!(
        stream.append(&make_envelope("m1", None), b"aaaa"),
        Ok(StreamOffset(1))
    );
    stream.advance_clock(1_000);
    assert_eq!(
        stream.append(&make_envelope("m2", None), b"bbbb"),
        Ok(StreamOffset(2))
    );
    stream.advance_clock(1_000);
    assert_eq!(
        stream.append(&make_envelope("m3", None), b"cccc"),
        Ok(StreamOffset(3))
    );
    stream.advance_clock(1_000);
    assert_eq!(
        stream.append(&make_envelope("m4", None), b"dddd"),
        Ok(StreamOffset(4))
    );

    // max_msgs=3 evicted seq 1.
    assert_eq!(stream.len(), 3);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);
    assert_eq!(stream.stored_bytes(), 12);

    // Independent consumers: c1 acks seq 3; c2 stays at 0 and replays from first_seq (2).
    assert_eq!(stream.ack("c1", StreamOffset(3)), Ok(()));
    assert_eq!(stream.ack("c1", StreamOffset(2)), Ok(()));
    assert_eq!(stream.ack_floor("c1"), Some(StreamOffset(3)));
    assert_eq!(stream.ack_floor("c2"), None);

    let c1_batch = stream.read("c1", 10);
    assert!(c1_batch.is_ok());
    if let Ok(records) = c1_batch {
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].offset, StreamOffset(4));
    }

    let c2_batch = stream.read("c2", 2);
    assert!(c2_batch.is_ok());
    if let Ok(records) = c2_batch {
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].offset, StreamOffset(2));
        assert_eq!(records[1].offset, StreamOffset(3));
    }

    // Age expiration discards remaining records when clock advances past max_age_ms.
    stream.advance_clock(10_000);
    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 5);
    assert_eq!(stream.discarded(), 4);
}

#[test]
fn restart_preserves_file_storage_and_wipes_memory_storage() {
    let mut file_stream = NatsStream::new(StreamConfig::new("durable", "d.>"), "tenant:cloud-c");
    assert_eq!(
        file_stream.append(&make_envelope("f1", Some("k-file")), b"hello"),
        Ok(StreamOffset(1))
    );
    assert_eq!(file_stream.ack("worker", StreamOffset(1)), Ok(()));
    file_stream.restart();
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.last_seq(), 1);
    assert_eq!(file_stream.ack_floor("worker"), Some(StreamOffset(1)));
    assert_eq!(
        file_stream.append(&make_envelope("f1-dup", Some("k-file")), b"hello"),
        Ok(StreamOffset(1))
    );

    let mut mem_cfg = StreamConfig::new("mem", "m.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-c");
    assert_eq!(
        mem_stream.append(&make_envelope("m1", Some("k-mem")), b"hello"),
        Ok(StreamOffset(1))
    );
    assert_eq!(mem_stream.ack("worker", StreamOffset(1)), Ok(()));
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("worker"), None);
}

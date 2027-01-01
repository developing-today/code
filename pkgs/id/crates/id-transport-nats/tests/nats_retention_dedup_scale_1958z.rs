//! Cloud scalability, retention eviction, O(1) dedup window expiry,
//! multi-consumer ack floor, and restart durability integration tests for
//! `id-transport-nats`.
//!
//! Refs #10215, #25105.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn retention_max_msgs_and_max_bytes_evict_oldest_and_track_discarded() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("events", "events.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    assert_eq!(
        stream.append(&envelope("m1", None), b"1234")?,
        StreamOffset(1)
    );
    assert_eq!(
        stream.append(&envelope("m2", None), b"5678")?,
        StreamOffset(2)
    );
    assert_eq!(
        stream.append(&envelope("m3", None), b"90")?,
        StreamOffset(3)
    );
    assert_eq!(stream.len(), 3);
    assert_eq!(stream.stored_bytes(), 10);
    assert_eq!(stream.discarded(), 0);

    // Adding 4 bytes exceeds both max_msgs (3) and max_bytes (10), discarding m1 (4 B).
    assert_eq!(
        stream.append(&envelope("m4", None), b"abcd")?,
        StreamOffset(4)
    );
    assert_eq!(stream.len(), 3);
    assert_eq!(stream.stored_bytes(), 10);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 4);
    assert_eq!(stream.discarded(), 1);

    // A lagging consumer jumps directly to first_seq (2).
    let batch = stream.read("lagging", 10)?;
    let offsets: Vec<u64> = batch.iter().map(|r| r.offset.0).collect();
    assert_eq!(offsets, vec![2, 3, 4]);
    Ok(())
}

#[test]
fn retention_max_age_ms_evicts_at_exact_boundary_on_advance_clock() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("aged", "aged.>");
    cfg.max_age_ms = Some(1_000);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    stream.append(&envelope("t0", None), b"a")?;
    stream.advance_clock(500);
    stream.append(&envelope("t500", None), b"b")?;

    stream.advance_clock(499);
    assert_eq!(stream.now_ms(), 999);
    assert_eq!(stream.len(), 2);

    stream.advance_clock(1);
    assert_eq!(stream.now_ms(), 1_000);
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);

    stream.advance_clock(500);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), stream.last_seq() + 1);
    assert_eq!(stream.discarded(), 2);
    Ok(())
}

#[test]
fn dedup_window_expires_at_exact_boundary_and_reappends_fresh_seq() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("dedup", "dedup.>");
    cfg.duplicate_window_ms = 5_000;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    let first = stream.append(&envelope("op1", Some("key-1")), b"payload-a")?;
    assert_eq!(first, StreamOffset(1));

    stream.advance_clock(4_999);
    let retry_in_window = stream.append(&envelope("op1-retry", Some("key-1")), b"payload-a")?;
    assert_eq!(retry_in_window, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    stream.advance_clock(1);
    let after_window = stream.append(&envelope("op1-late", Some("key-1")), b"payload-b")?;
    assert_eq!(after_window, StreamOffset(2));
    assert_eq!(stream.len(), 2);
    Ok(())
}

#[test]
fn zero_duplicate_window_disables_idempotent_append_capability() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("no-dedup", "no-dedup.>");
    cfg.duplicate_window_ms = 0;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    assert!(
        !stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    let req = OperationRequest {
        required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        stream.negotiate(&req),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::IDEMPOTENT_APPEND,
            port: PortKind::MessageStream,
        })
    );

    let s1 = stream.append(&envelope("a", Some("dup")), b"x")?;
    let s2 = stream.append(&envelope("b", Some("dup")), b"x")?;
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(s2, StreamOffset(2));
    Ok(())
}

#[test]
fn multi_consumer_ack_floors_are_independent_and_monotonic() -> Result<(), PortError> {
    let mut stream = NatsStream::new(
        StreamConfig::new("fanout", "fanout.>"),
        "tenant:cloud-scale",
    );
    for i in 1..=5_u8 {
        stream.append(&envelope(&format!("e{i}"), None), &[i])?;
    }

    assert_eq!(stream.ack_floor("c-a"), None);
    stream.ack("c-a", StreamOffset(3))?;
    assert_eq!(stream.ack_floor("c-a"), Some(StreamOffset(3)));
    assert_eq!(stream.ack_floor("c-b"), None);

    // Backward ack never moves floor backwards.
    stream.ack("c-a", StreamOffset(1))?;
    assert_eq!(stream.ack_floor("c-a"), Some(StreamOffset(3)));

    let a_page = stream.read("c-a", 1)?;
    assert_eq!(a_page.len(), 1);
    assert_eq!(a_page[0].offset, StreamOffset(4));

    let b_page = stream.read("c-b", 2)?;
    let b_offsets: Vec<u64> = b_page.iter().map(|r| r.offset.0).collect();
    assert_eq!(b_offsets, vec![1, 2]);
    Ok(())
}

#[test]
fn file_storage_restart_preserves_records_consumers_and_rebuilds_dedup() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("durable", "durable.>");
    cfg.storage = StorageType::File;
    cfg.duplicate_window_ms = 10_000;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");
    assert!(stream.descriptor().guarantees.durable);

    stream.append(&envelope("k1", Some("id-1")), b"one")?;
    stream.advance_clock(6_000);
    stream.append(&envelope("k2", Some("id-2")), b"two")?;
    stream.ack("worker-a", StreamOffset(1))?;

    stream.advance_clock(5_000); // now = 11_000: id-1 expired, id-2 still in window
    stream.restart();

    assert_eq!(stream.len(), 2);
    assert_eq!(stream.last_seq(), 2);
    assert_eq!(stream.ack_floor("worker-a"), Some(StreamOffset(1)));

    // id-2 dedup survives restart; id-1 was outside window so it appends seq 3.
    assert_eq!(
        stream.append(&envelope("k2-retry", Some("id-2")), b"two")?,
        StreamOffset(2)
    );
    assert_eq!(
        stream.append(&envelope("k1-late", Some("id-1")), b"one")?,
        StreamOffset(3)
    );
    Ok(())
}

#[test]
fn memory_storage_restart_clears_state_and_resets_sequence() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    cfg.storage = StorageType::Memory;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");
    assert!(!stream.descriptor().guarantees.durable);

    stream.append(&envelope("m1", Some("k")), b"hello")?;
    stream.ack("reader", StreamOffset(1))?;
    stream.restart();

    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.ack_floor("reader"), None);
    assert_eq!(
        stream.append(&envelope("m2", Some("k")), b"world")?,
        StreamOffset(1)
    );
    Ok(())
}

#[test]
fn max_msg_size_rejects_oversized_payload_before_mutation() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    assert_eq!(
        stream.append(&envelope("ok", None), &[0xAA; 16])?,
        StreamOffset(1)
    );
    let err = stream.append(&envelope("too-big", None), &[0xBB; 17]);
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 16,
            requested: 17,
        })
    );
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.stored_bytes(), 16);
    Ok(())
}

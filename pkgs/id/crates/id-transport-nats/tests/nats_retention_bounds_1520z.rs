//! Integration contract tests for `id_transport_nats::NatsStream`.
//!
//! Covers `max_bytes` / `max_msgs` retention eviction and consumer offset jumps,
//! `max_msg_size` rejection boundaries, `duplicate_window_ms == 0` capability
//! toggling, `StorageType::File` vs `StorageType::Memory` restart semantics, and
//! independent cumulative multi-consumer ack floors.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn env(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-perf".to_owned(),
        authorization_scope: "operator".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn max_msg_size_boundary_accepts_exact_limit_and_rejects_overflow() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    let exact = [b'x'; 16];
    let offset = stream.append(&env("op-exact", None), &exact)?;
    assert_eq!(offset, StreamOffset(1));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 16);

    let too_big = [b'y'; 17];
    let err = stream.append(&env("op-over", None), &too_big);
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 16,
            requested: 17,
        })
    );
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.len(), 1);
    Ok(())
}

#[test]
fn max_bytes_and_max_msgs_evict_oldest_and_advance_first_seq() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("retention", "retention.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    stream.append(&env("op-1", None), b"aaaa")?;
    stream.append(&env("op-2", None), b"bbbb")?;
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 1);

    // Adding 4 bytes pushes stored_bytes to 12 > 10, evicting seq 1.
    stream.append(&env("op-3", None), b"cccc")?;
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);

    // A lagging consumer resumes at the first retained sequence (2).
    let batch = stream.read("lagging", 10)?;
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].offset, StreamOffset(2));
    assert_eq!(batch[1].offset, StreamOffset(3));
    Ok(())
}

#[test]
fn zero_duplicate_window_disables_idempotent_append_capability() -> Result<(), PortError> {
    let mut cfg = StreamConfig::new("no-dedup", "no-dedup.>");
    cfg.duplicate_window_ms = 0;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    assert!(
        !stream
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    let first = stream.append(&env("op-1", Some("same-key")), b"one")?;
    let second = stream.append(&env("op-2", Some("same-key")), b"two")?;
    assert_eq!(first, StreamOffset(1));
    assert_eq!(second, StreamOffset(2));
    assert_eq!(stream.len(), 2);
    Ok(())
}

#[test]
fn file_and_memory_storage_differ_across_restart_and_dedup_rebuild() -> Result<(), PortError> {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 5_000;
    let mut durable = NatsStream::new(file_cfg, "tenant:cloud-perf");
    assert!(durable.descriptor().guarantees.durable);

    let seq1 = durable.append(&env("op-1", Some("k1")), b"payload-1")?;
    durable.ack("c1", seq1)?;
    durable.restart();

    assert_eq!(durable.len(), 1);
    assert_eq!(durable.last_seq(), 1);
    assert_eq!(durable.ack_floor("c1"), Some(StreamOffset(1)));
    // Dedup index was rebuilt from retained in-window record.
    let retry = durable.append(&env("op-1-retry", Some("k1")), b"payload-1")?;
    assert_eq!(retry, StreamOffset(1));
    assert_eq!(durable.len(), 1);

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut ephemeral = NatsStream::new(mem_cfg, "tenant:cloud-perf");
    assert!(!ephemeral.descriptor().guarantees.durable);

    let mseq = ephemeral.append(&env("m-1", Some("mk1")), b"mem")?;
    ephemeral.ack("c1", mseq)?;
    ephemeral.restart();

    assert!(ephemeral.is_empty());
    assert_eq!(ephemeral.stored_bytes(), 0);
    assert_eq!(ephemeral.last_seq(), 0);
    assert_eq!(ephemeral.first_seq(), 1);
    assert_eq!(ephemeral.ack_floor("c1"), None);
    Ok(())
}

#[test]
fn cumulative_acks_are_monotonic_and_isolated_per_consumer() -> Result<(), PortError> {
    let mut stream = NatsStream::new(StreamConfig::new("multi", "multi.>"), "tenant:cloud-perf");
    stream.append(&env("op-1", None), b"1")?;
    stream.append(&env("op-2", None), b"2")?;
    stream.append(&env("op-3", None), b"3")?;

    stream.ack("fast", StreamOffset(2))?;
    // Lower ack never regresses the floor.
    stream.ack("fast", StreamOffset(1))?;
    assert_eq!(stream.ack_floor("fast"), Some(StreamOffset(2)));
    assert_eq!(stream.ack_floor("slow"), None);

    let fast_remaining = stream.read("fast", 10)?;
    assert_eq!(fast_remaining.len(), 1);
    assert_eq!(fast_remaining[0].offset, StreamOffset(3));

    let slow_remaining = stream.read("slow", 10)?;
    assert_eq!(slow_remaining.len(), 3);
    assert_eq!(slow_remaining[0].offset, StreamOffset(1));
    Ok(())
}

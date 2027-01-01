//! Scale, retention, deduplication, and restart contract tests for
//! `id-transport-nats` (`NatsStream` behind `MessageStreamPort`) (Refs #10215).

use std::error::Error;

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn env(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn retention_limits_evict_oldest_and_track_stored_bytes_and_seq_jumps() -> Result<(), Box<dyn Error>>
{
    let mut cfg = StreamConfig::new("events", "events.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(10);
    cfg.max_age_ms = Some(1_000);
    let mut stream = NatsStream::new(cfg, "tenant:cloud");

    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.last_seq(), 0);
    assert_eq!(stream.discarded(), 0);

    // Append 3 messages of 4 bytes each -> byte cap (10) evicts seq 1, leaving seq 2 & 3 (8 bytes).
    assert_eq!(stream.append(&env("op1", None), b"aaaa")?, StreamOffset(1));
    assert_eq!(stream.append(&env("op2", None), b"bbbb")?, StreamOffset(2));
    assert_eq!(stream.append(&env("op3", None), b"cccc")?, StreamOffset(3));
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 1);

    // A new consumer catches up starting from first_seq (2).
    let recs = stream.read("c1", 10)?;
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].offset, StreamOffset(2));
    assert_eq!(recs[1].offset, StreamOffset(3));

    // Advance clock to exact max_age_ms (1_000) -> remaining records expire.
    stream.advance_clock(1_000);
    assert_eq!(stream.now_ms(), 1_000);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.discarded(), 3);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.last_seq(), 3);
    Ok(())
}

#[test]
fn dedup_window_and_zero_window_capability_advertisement() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("dedup", "dedup.>");
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
    cfg.duplicate_window_ms = 500;

    let mut stream = NatsStream::new(cfg, "tenant:cloud");
    assert!(
        stream
            .descriptor()
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );

    let first = stream.append(&env("op1", Some("k1")), b"v1")?;
    assert_eq!(first, StreamOffset(1));
    stream.advance_clock(499);
    // Strictly inside window -> returns original offset without incrementing last_seq.
    let dup = stream.append(&env("op1-retry", Some("k1")), b"v1")?;
    assert_eq!(dup, StreamOffset(1));
    assert_eq!(stream.last_seq(), 1);

    // At exact window boundary (500ms) -> dedup expired, new sequence assigned.
    stream.advance_clock(1);
    let after = stream.append(&env("op2", Some("k1")), b"v2")?;
    assert_eq!(after, StreamOffset(2));
    assert_eq!(stream.last_seq(), 2);

    // Setting duplicate_window_ms = 0 removes IDEMPOTENT_APPEND capability.
    let mut no_dedup_cfg = StreamConfig::new("nodedup", "nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let mut no_dedup = NatsStream::new(no_dedup_cfg, "tenant:cloud");
    assert!(
        !no_dedup
            .descriptor()
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );
    assert_eq!(
        no_dedup.append(&env("a", Some("same")), b"x")?,
        StreamOffset(1)
    );
    assert_eq!(
        no_dedup.append(&env("b", Some("same")), b"x")?,
        StreamOffset(2)
    );
    Ok(())
}

#[test]
fn file_and_memory_storage_restart_and_consumer_ack_floors() -> Result<(), Box<dyn Error>> {
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud");
    assert!(file_stream.descriptor().guarantees.durable);

    let _ = file_stream.append(&env("op1", Some("k1")), b"one")?;
    let _ = file_stream.append(&env("op2", Some("k2")), b"two")?;
    assert_eq!(file_stream.ack_floor("c-a"), None);

    file_stream.ack("c-a", StreamOffset(2))?;
    // Cumulative ack floor never regresses.
    file_stream.ack("c-a", StreamOffset(1))?;
    assert_eq!(file_stream.ack_floor("c-a"), Some(StreamOffset(2)));
    assert_eq!(file_stream.ack_floor("c-b"), None);

    // Restart on File storage retains messages, floors, seq, and in-window dedup.
    file_stream.restart();
    assert_eq!(file_stream.len(), 2);
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(file_stream.ack_floor("c-a"), Some(StreamOffset(2)));
    assert_eq!(
        file_stream.append(&env("op1-dup", Some("k1")), b"one")?,
        StreamOffset(1)
    );
    assert_eq!(file_stream.read("c-a", 10)?.len(), 0);
    assert_eq!(file_stream.read("c-b", 10)?.len(), 2);

    // Memory storage clears all state on restart and declares durable == false.
    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud");
    assert!(!mem_stream.descriptor().guarantees.durable);
    let _ = mem_stream.append(&env("m1", Some("mk1")), b"mem")?;
    mem_stream.ack("c-m", StreamOffset(1))?;
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("c-m"), None);
    Ok(())
}

#[test]
fn payload_exceeding_max_msg_size_is_rejected_before_storing() {
    let mut cfg = StreamConfig::new("capped", "capped.>");
    cfg.max_msg_size = 4;
    let mut stream = NatsStream::new(cfg, "tenant:cloud");

    let err = stream.append(&env("big", None), b"12345");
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
}

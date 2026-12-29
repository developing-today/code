//! Regression tests for `id_transport_nats::NatsStream` covering
//! payload size limits, multi-consumer independent ack floors, age/byte/count
//! retention eviction, consumer gap jumps after discard, and File vs Memory
//! restart durability semantics (Refs #10215).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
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
fn payload_size_limit_refuses_oversize_without_advancing_sequence()
-> Result<(), Box<dyn std::error::Error>> {
    let mut cfg = StreamConfig::new("events", "events.>");
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
    cfg.max_msg_size = 4;

    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");
    assert_eq!(stream.descriptor().limits.max_message_bytes, Some(4));

    let err = stream.append(&make_envelope("too-big", Some("k1")), b"12345");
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
    assert_eq!(stream.first_seq(), 1);
    assert_eq!(stream.stored_bytes(), 0);

    // Exact boundary payload succeeds and gets sequence 1.
    let seq = stream.append(&make_envelope("exact", Some("k1")), b"1234")?;
    assert_eq!(seq, StreamOffset(1));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 4);
    Ok(())
}

#[test]
fn independent_consumers_redelivery_and_retention_gap_jump()
-> Result<(), Box<dyn std::error::Error>> {
    let mut cfg = StreamConfig::new("audit", "audit.>");
    cfg.max_msgs = Some(2);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    assert_eq!(
        stream.append(&make_envelope("op1", None), b"one")?,
        StreamOffset(1)
    );
    assert_eq!(
        stream.append(&make_envelope("op2", None), b"two")?,
        StreamOffset(2)
    );

    // Read does not advance consumer floor (at-least-once redelivery).
    let first_read = stream.read("alpha", 10)?;
    let second_read = stream.read("alpha", 10)?;
    assert_eq!(first_read.len(), 2);
    assert_eq!(first_read, second_read);
    assert_eq!(stream.ack_floor("alpha"), None);

    // Consumer alpha acks offset 1; consumer beta remains untouched.
    stream.ack("alpha", StreamOffset(1))?;
    assert_eq!(stream.ack_floor("alpha"), Some(StreamOffset(1)));
    assert_eq!(stream.ack_floor("beta"), None);
    assert_eq!(stream.read("alpha", 10)?.len(), 1);
    assert_eq!(stream.read("beta", 10)?.len(), 2);

    // Appending op3 and op4 evicts seq 1 and 2; beta jumps directly to seq 3.
    assert_eq!(
        stream.append(&make_envelope("op3", None), b"three")?,
        StreamOffset(3)
    );
    assert_eq!(
        stream.append(&make_envelope("op4", None), b"four")?,
        StreamOffset(4)
    );
    assert_eq!(stream.discarded(), 2);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 4);

    let beta_after_eviction = stream.read("beta", 10)?;
    assert_eq!(beta_after_eviction.len(), 2);
    assert_eq!(beta_after_eviction[0].offset, StreamOffset(3));
    assert_eq!(beta_after_eviction[1].offset, StreamOffset(4));
    Ok(())
}

#[test]
fn age_retention_and_memory_vs_file_restart_semantics() -> Result<(), Box<dyn std::error::Error>> {
    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    mem_cfg.max_age_ms = Some(500);
    let mut mem = NatsStream::new(mem_cfg, "tenant:cloud-perf");
    assert!(!mem.descriptor().guarantees.durable);
    assert!(mem.descriptor().advertises(CapabilityId::IDEMPOTENT_APPEND));

    mem.append(&make_envelope("m1", Some("mk1")), b"hello")?;
    mem.ack("c1", StreamOffset(1))?;
    mem.advance_clock(499);
    assert_eq!(mem.len(), 1);
    mem.advance_clock(1);
    assert!(mem.is_empty());
    assert_eq!(mem.discarded(), 1);
    assert_eq!(mem.first_seq(), 2);

    mem.append(&make_envelope("m2", Some("mk2")), b"world")?;
    mem.restart();
    assert!(mem.is_empty());
    assert_eq!(mem.last_seq(), 0);
    assert_eq!(mem.first_seq(), 1);
    assert_eq!(mem.stored_bytes(), 0);
    assert_eq!(mem.ack_floor("c1"), None);

    // File storage retains messages, consumer ack floors, and sequence counter across restart.
    let mut file_cfg = StreamConfig::new("durable", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_age_ms = Some(1_000);
    let mut file = NatsStream::new(file_cfg, "tenant:cloud-perf");
    assert!(file.descriptor().guarantees.durable);

    let s1 = file.append(&make_envelope("f1", Some("fk1")), b"alpha")?;
    file.advance_clock(600);
    let s2 = file.append(&make_envelope("f2", Some("fk2")), b"beta")?;
    file.ack("worker", s1)?;
    file.restart();

    assert_eq!(file.len(), 2);
    assert_eq!(file.last_seq(), 2);
    assert_eq!(file.ack_floor("worker"), Some(s1));
    assert_eq!(
        file.append(&make_envelope("f2-dup", Some("fk2")), b"beta")?,
        s2
    );
    let unread = file.read("worker", 10)?;
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].offset, s2);
    Ok(())
}

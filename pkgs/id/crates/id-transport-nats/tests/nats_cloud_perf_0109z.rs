//! Multi-consumer lag isolation, exact size boundary, and dedup window tests for
//! `id-transport-nats` (Refs #5855, #5781).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, PortError,
    StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn env_for(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:lane-c-0109z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_ack_floors_isolate_lag_and_survive_file_restart() -> Result<(), Box<dyn Error>> {
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);

    let mut cfg = StreamConfig::new("cloud-fanout-0109z", "cloud.fanout.>");
    cfg.storage = StorageType::File;
    cfg.max_msgs = Some(6);
    cfg.max_msg_size = 32;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-0109z");

    for idx in 1..=8_u64 {
        let offset = stream.append(&env_for(&format!("evt-{idx}"), None), b"12345678")?;
        assert_eq!(offset, StreamOffset(idx));
    }

    assert_eq!(stream.len(), 6);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 8);
    assert_eq!(stream.discarded(), 2);
    assert_eq!(stream.stored_bytes(), 48);

    // Two consumers advance independently and retain separate ack floors across restart.
    stream.ack("fast-worker", StreamOffset(7))?;
    stream.ack("slow-auditor", StreamOffset(4))?;
    stream.restart();

    assert_eq!(stream.len(), 6);
    assert_eq!(stream.ack_floor("fast-worker"), Some(StreamOffset(7)));
    assert_eq!(stream.ack_floor("slow-auditor"), Some(StreamOffset(4)));

    let fast_backlog = stream.read("fast-worker", 10)?;
    assert_eq!(fast_backlog.len(), 1);
    assert_eq!(fast_backlog[0].offset, StreamOffset(8));

    let slow_backlog = stream.read("slow-auditor", 10)?;
    assert_eq!(slow_backlog.len(), 4);
    assert_eq!(slow_backlog[0].offset, StreamOffset(5));
    assert_eq!(slow_backlog[3].offset, StreamOffset(8));
    Ok(())
}

#[test]
fn exact_size_boundary_and_dedup_window_isolation_on_memory_stream() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-dedup-0109z", "cloud.dedup.>");
    cfg.storage = StorageType::Memory;
    cfg.max_msg_size = 8;
    cfg.duplicate_window_ms = 5_000;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-0109z");

    // Payload matching max_msg_size exactly is admitted; +1 byte is rejected cleanly.
    let key_a = env_for("op-a", Some("k-a-0109z"));
    assert_eq!(stream.append(&key_a, b"exact008")?, StreamOffset(1));
    let oversized = stream.append(&env_for("op-big", None), b"oversize9");
    assert!(matches!(
        oversized,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 8,
            requested: 9,
        })
    ));

    // Replay just before window expiry deduplicates; expiry allows fresh append.
    stream.advance_clock(4_999);
    assert_eq!(stream.append(&key_a, b"exact008")?, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    stream.advance_clock(1);
    assert_eq!(stream.append(&key_a, b"exact008")?, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Distinct idempotency key appends independently without colliding with key_a.
    let key_b = env_for("op-b", Some("k-b-0109z"));
    assert_eq!(stream.append(&key_b, b"beta0008")?, StreamOffset(3));
    assert_eq!(stream.len(), 3);
    assert_eq!(stream.stored_bytes(), 24);

    // Memory-backed stream clears buffered entries and byte accounting on restart.
    stream.restart();
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    Ok(())
}

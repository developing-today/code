//! High-fanout consumer ack-floor isolation, idempotency dedup window
//! boundaries, retention eviction under burst load, and restart durability
//! contract tests for `id-transport-nats` (Refs #10215).
//! Host-side Rust transport contract test suite operating above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, PortError,
    StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn make_envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:lane-c-1259z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_ack_floors_remain_independent_and_monotonic() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-fanout", "cloud.fanout.>");
    cfg.max_msgs = Some(64);
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1259z");

    for idx in 1..=6_u64 {
        let env = make_envelope(&format!("op-{idx}"), None);
        let offset = stream.append(&env, format!("msg-{idx}").as_bytes())?;
        assert_eq!(offset, StreamOffset(idx));
    }

    // Fast consumer advances to offset 4; attempting a backward ack stays at 4.
    stream.ack("fast", StreamOffset(4))?;
    stream.ack("fast", StreamOffset(2))?;
    assert_eq!(stream.ack_floor("fast"), Some(StreamOffset(4)));

    // Slow consumer lags at offset 1; fresh consumer sees all 6 records.
    stream.ack("slow", StreamOffset(1))?;
    let fast_batch = stream.read("fast", 10)?;
    let slow_batch = stream.read("slow", 2)?;
    let fresh_batch = stream.read("fresh", 10)?;

    assert_eq!(fast_batch.len(), 2);
    assert_eq!(fast_batch[0].offset, StreamOffset(5));
    assert_eq!(slow_batch.len(), 2);
    assert_eq!(slow_batch[0].offset, StreamOffset(2));
    assert_eq!(fresh_batch.len(), 6);
    assert_eq!(fresh_batch[0].offset, StreamOffset(1));
    Ok(())
}

#[test]
fn idempotency_dedup_window_expires_at_boundary_and_zero_window_disables_dedup()
-> Result<(), Box<dyn Error>> {
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);

    let mut cfg = StreamConfig::new("cloud-dedup", "cloud.dedup.>");
    cfg.duplicate_window_ms = 5_000;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1259z");

    let env1 = make_envelope("op-1", Some("idem-key-a"));
    let first = stream.append(&env1, b"payload-1")?;
    assert_eq!(first, StreamOffset(1));

    // Inside the duplicate window, retry returns original sequence without appending.
    stream.advance_clock(4_999);
    let retry = stream.append(&env1, b"payload-1")?;
    assert_eq!(retry, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    // At/past the duplicate window boundary, the key expires and appends a new sequence.
    stream.advance_clock(1);
    let after_expiry = stream.append(&env1, b"payload-1")?;
    assert_eq!(after_expiry, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Zero duplicate window disables deduplication immediately.
    let mut no_dedup_cfg = StreamConfig::new("cloud-nodedup", "cloud.nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let mut no_dedup = NatsStream::new(no_dedup_cfg, "tenant:lane-c-1259z");
    let s1 = no_dedup.append(&env1, b"p")?;
    let s2 = no_dedup.append(&env1, b"p")?;
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(s2, StreamOffset(2));
    Ok(())
}

#[test]
fn retention_eviction_limit_refusal_and_storage_restart_durability() -> Result<(), Box<dyn Error>> {
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    let mut cfg = StreamConfig::new("cloud-durable", "cloud.durable.>");
    cfg.storage = StorageType::File;
    cfg.max_msgs = Some(3);
    cfg.max_msg_size = 8;
    let mut file_stream = NatsStream::new(cfg, "tenant:lane-c-1259z");

    // Oversized payload is refused before mutating stream state.
    let oversized = file_stream.append(&make_envelope("op-big", None), b"123456789");
    assert!(matches!(
        oversized,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 8,
            requested: 9,
        })
    ));
    assert!(file_stream.is_empty());

    for idx in 1..=5_u64 {
        let _ = file_stream.append(&make_envelope(&format!("op-{idx}"), None), b"1234")?;
    }
    assert_eq!(file_stream.len(), 3);
    assert_eq!(file_stream.first_seq(), 3);
    assert_eq!(file_stream.last_seq(), 5);
    assert_eq!(file_stream.discarded(), 2);
    assert_eq!(file_stream.stored_bytes(), 12);

    file_stream.ack("durable-consumer", StreamOffset(3))?;
    file_stream.restart();
    assert_eq!(file_stream.len(), 3);
    assert_eq!(file_stream.last_seq(), 5);
    assert_eq!(
        file_stream.ack_floor("durable-consumer"),
        Some(StreamOffset(3))
    );

    // Memory storage clears records, consumers, and sequence counter on restart.
    let mut mem_cfg = StreamConfig::new("cloud-mem", "cloud.mem.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:lane-c-1259z");
    let _ = mem_stream.append(&make_envelope("op-m1", None), b"hello")?;
    mem_stream.ack("ephemeral", StreamOffset(1))?;
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.last_seq(), 0);
    assert!(mem_stream.ack_floor("ephemeral").is_none());
    Ok(())
}

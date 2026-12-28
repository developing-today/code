//! High-volume retention, idempotency, consumer ack, and restart durability tests
//! for `id-transport-nats`.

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
        tenant_scope: "tenant:scale-0507z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn retention_limits_dedup_window_and_consumer_ack_floor_hold_under_load()
-> Result<(), Box<dyn std::error::Error>> {
    let mut cfg = StreamConfig::new("id-scale-events", "id.events.>");
    cfg.max_msgs = Some(50);
    cfg.max_bytes = Some(5_000);
    cfg.duplicate_window_ms = DEFAULT_DUPLICATE_WINDOW_MS;
    cfg.max_msg_size = 256;

    let mut stream = NatsStream::new(cfg, "tenant:scale-0507z");
    assert!(stream.is_empty());
    assert_eq!(stream.now_ms(), 0);
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    // Oversized payload is refused before mutating stream state.
    let too_big = vec![b'x'; 257];
    let oversized_err = stream.append(&make_envelope("op-oversized", None), &too_big);
    assert!(matches!(
        oversized_err,
        Err(PortError::LimitExceeded { .. })
    ));
    assert!(stream.is_empty());

    // Append 120 distinct messages; retention caps retained count at 50.
    for idx in 0..120u64 {
        let op = format!("op-{idx:04}");
        let key = format!("idem-{idx:04}");
        let payload = format!("payload-{idx:04}");
        let offset = stream.append(&make_envelope(&op, Some(&key)), payload.as_bytes())?;
        assert_eq!(offset, StreamOffset(idx + 1));
    }
    assert_eq!(stream.len(), 50);
    assert_eq!(stream.last_seq(), 120);
    assert_eq!(stream.first_seq(), 71);
    assert_eq!(stream.discarded(), 70);
    assert!(stream.stored_bytes() <= 5_000);

    // Duplicate within duplicate_window_ms returns original sequence without advancing last_seq.
    let dup = stream.append(&make_envelope("op-dup", Some("idem-0119")), b"payload-0119")?;
    assert_eq!(dup, StreamOffset(120));
    assert_eq!(stream.last_seq(), 120);

    // Consumer reads retained slice and advances ack floor monotonically.
    let batch = stream.read("worker-a", 10)?;
    assert_eq!(batch.len(), 10);
    assert_eq!(batch[0].offset, StreamOffset(71));
    stream.ack("worker-a", StreamOffset(80))?;
    assert_eq!(stream.ack_floor("worker-a"), Some(StreamOffset(80)));
    // Older ack must not regress the floor.
    stream.ack("worker-a", StreamOffset(75))?;
    assert_eq!(stream.ack_floor("worker-a"), Some(StreamOffset(80)));

    // After duplicate window elapses, the same key appends a fresh record.
    stream.advance_clock(DEFAULT_DUPLICATE_WINDOW_MS);
    let fresh = stream.append(&make_envelope("op-fresh", Some("idem-0119")), b"retry")?;
    assert_eq!(fresh, StreamOffset(121));
    Ok(())
}

#[test]
fn file_storage_survives_restart_while_memory_storage_clears_state()
-> Result<(), Box<dyn std::error::Error>> {
    let mut file_stream = NatsStream::new(
        StreamConfig::new("durable-stream", "id.durable"),
        "tenant:scale-0507z",
    );
    let seq = file_stream.append(&make_envelope("op-1", Some("k-1")), b"durable")?;
    file_stream.ack("c1", seq)?;
    file_stream.restart();
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.last_seq(), 1);
    assert_eq!(file_stream.ack_floor("c1"), Some(StreamOffset(1)));

    let mut mem_cfg = StreamConfig::new("ephemeral-stream", "id.ephemeral");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:scale-0507z");
    mem_stream.append(&make_envelope("op-2", Some("k-2")), b"ephemeral")?;
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.stored_bytes(), 0);
    Ok(())
}

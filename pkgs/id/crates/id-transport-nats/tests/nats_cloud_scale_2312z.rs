//! Cloud scale retention, FIFO byte/age eviction, File vs Memory restart
//! durability, and multi-consumer fanout isolation tests for
//! `id-transport-nats` (Refs #10215, Refs #5855, Refs #5781).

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
        tenant_scope: "tenant:lane-c-2312z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn byte_and_age_retention_evict_fifo_and_preserve_monotonic_last_seq() -> Result<(), Box<dyn Error>>
{
    let mut cfg = StreamConfig::new("cloud-retention-2312z", "cloud.retention.>");
    cfg.max_bytes = Some(16);
    cfg.max_age_ms = Some(10_000);
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-2312z");

    // Four 8-byte messages exceed max_bytes=16, keeping only the newest two.
    for idx in 1..=4_u64 {
        let off = stream.append(&make_envelope(&format!("op-{idx}"), None), b"12345678")?;
        assert_eq!(off, StreamOffset(idx));
        stream.advance_clock(1_000);
    }

    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 16);
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 4);
    assert_eq!(stream.discarded(), 2);

    // Advancing clock beyond max_age_ms expires all retained messages while last_seq stays 4.
    stream.advance_clock(20_000);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), 5);
    assert_eq!(stream.last_seq(), 4);
    assert_eq!(stream.discarded(), 4);
    Ok(())
}

#[test]
fn file_vs_memory_restart_durability_and_dedup_rebuild() -> Result<(), Box<dyn Error>> {
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);

    let mut file_cfg = StreamConfig::new("cloud-file-2312z", "cloud.file.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 5_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:lane-c-2312z");

    let env = make_envelope("op-durable", Some("dedup-2312z"));
    let s1 = file_stream.append(&env, b"durable-body")?;
    assert_eq!(s1, StreamOffset(1));
    file_stream.ack("worker-a", StreamOffset(1))?;

    // File storage preserves messages and in-window dedup state across restart.
    file_stream.restart();
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.last_seq(), 1);
    let dup = file_stream.append(&env, b"durable-body")?;
    assert_eq!(dup, StreamOffset(1));
    assert_eq!(file_stream.len(), 1);

    // Memory storage clears retained messages on restart.
    let mut mem_cfg = StreamConfig::new("cloud-mem-2312z", "cloud.mem.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:lane-c-2312z");
    let _ = mem_stream.append(&make_envelope("op-mem", None), b"ephemeral")?;
    assert_eq!(mem_stream.len(), 1);
    mem_stream.restart();
    assert!(mem_stream.is_empty());
    Ok(())
}

#[test]
fn multi_consumer_burst_fanout_and_oversized_refusal_isolation() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-fanout-2312z", "cloud.fanout.>");
    cfg.max_msg_size = 10;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-2312z");

    for idx in 1..=5_u64 {
        let _ = stream.append(&make_envelope(&format!("burst-{idx}"), None), b"ok-payload")?;
    }

    // Oversized message is refused without mutating sequence or stored length.
    let err = stream.append(&make_envelope("oversized", None), b"0123456789X");
    assert!(matches!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 10,
            requested: 11,
        })
    ));
    assert_eq!(stream.len(), 5);
    assert_eq!(stream.last_seq(), 5);

    // Independent consumer ack floors remain isolated and monotonic.
    stream.ack("fast-reader", StreamOffset(3))?;
    stream.ack("fast-reader", StreamOffset(1))?;
    stream.ack("slow-reader", StreamOffset(1))?;
    assert_eq!(stream.ack_floor("fast-reader"), Some(StreamOffset(3)));
    assert_eq!(stream.ack_floor("slow-reader"), Some(StreamOffset(1)));
    assert_eq!(stream.read("fast-reader", 10)?.len(), 2);
    assert_eq!(stream.read("slow-reader", 10)?.len(), 4);
    Ok(())
}

//! Combined byte/age/message retention pressure, payload-size bounds, and
//! memory-vs-file restart durability contract tests for `id-transport-nats`
//! (Refs #10215).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:lane-c-1558z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn combined_max_bytes_and_max_age_evict_oldest_and_track_discarded() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-retention-1558z", "cloud.retention.>");
    cfg.max_bytes = Some(20);
    cfg.max_age_ms = Some(10_000);
    cfg.max_msgs = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1558z");

    // Append three 8-byte payloads: third append exceeds max_bytes=20 and evicts seq 1.
    for idx in 1..=3_u64 {
        let off = stream.append(&envelope(&format!("b-{idx}"), None), b"12345678")?;
        assert_eq!(off, StreamOffset(idx));
    }
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 16);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 1);

    // Advance past max_age_ms=10_000; next append triggers age eviction of seq 2 and 3.
    stream.advance_clock(10_001);
    let off4 = stream.append(&envelope("b-4", None), b"12345678")?;
    assert_eq!(off4, StreamOffset(4));
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.discarded(), 3);
    Ok(())
}

#[test]
fn memory_storage_loses_state_on_restart_while_file_storage_preserves_it()
-> Result<(), Box<dyn Error>> {
    let mut mem_cfg = StreamConfig::new("cloud-mem-1558z", "cloud.mem.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:lane-c-1558z");
    mem_stream.append(&envelope("m-1", Some("k-1")), b"ephemeral")?;
    mem_stream.ack("c1", StreamOffset(1))?;
    assert!(!mem_stream.is_empty());

    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.ack_floor("c1"), None);

    let mut file_cfg = StreamConfig::new("cloud-file-1558z", "cloud.file.>");
    file_cfg.storage = StorageType::File;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:lane-c-1558z");
    file_stream.append(&envelope("f-1", Some("k-2")), b"durable")?;
    file_stream.ack("c1", StreamOffset(1))?;

    file_stream.restart();
    assert_eq!(file_stream.len(), 1);
    assert_eq!(file_stream.last_seq(), 1);
    assert_eq!(file_stream.ack_floor("c1"), Some(StreamOffset(1)));
    Ok(())
}

#[test]
fn max_msg_size_rejects_oversized_payload_without_advancing_sequence() -> Result<(), Box<dyn Error>>
{
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);
    let mut cfg = StreamConfig::new("cloud-size-1558z", "cloud.size.>");
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1558z");

    let oversized = vec![b'x'; 17];
    let err = stream.append(&envelope("too-big", None), &oversized);
    assert!(err.is_err());
    assert!(stream.is_empty());
    assert_eq!(stream.last_seq(), 0);

    let exact = vec![b'y'; 16];
    let ok = stream.append(&envelope("exact-fit", None), &exact)?;
    assert_eq!(ok, StreamOffset(1));
    assert_eq!(stream.stored_bytes(), 16);
    Ok(())
}

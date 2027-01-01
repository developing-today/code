//! Additive scale, byte/age retention, and multi-consumer isolation tests for
//! `id_transport_nats::NatsStream` (`#10215`).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, PortError,
    StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, idem: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: idem.map(str::to_owned),
        tenant_scope: "tenant:scale-0455z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn max_bytes_and_max_age_retention_keep_accounting_exact() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-retention-0455z", "cloud.ret.>");
    cfg.storage = StorageType::File;
    cfg.max_bytes = Some(20);
    cfg.max_age_ms = Some(10_000);
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:scale-0455z");

    // Append 3 messages of 8 bytes each (24 bytes > 20-byte budget -> evicts seq 1).
    assert_eq!(
        stream.append(&envelope("m1", None), b"11111111")?,
        StreamOffset(1)
    );
    assert_eq!(
        stream.append(&envelope("m2", None), b"22222222")?,
        StreamOffset(2)
    );
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 16);

    assert_eq!(
        stream.append(&envelope("m3", None), b"33333333")?,
        StreamOffset(3)
    );
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 3);
    assert_eq!(stream.discarded(), 1);
    assert_eq!(stream.stored_bytes(), 16);

    // Advance clock past max_age_ms and append a fresh message so aged entries expire.
    stream.advance_clock(10_001);
    assert_eq!(stream.now_ms(), 10_001);
    assert_eq!(
        stream.append(&envelope("m4", None), b"4444")?,
        StreamOffset(4)
    );
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 4);
    assert_eq!(stream.stored_bytes(), 4);

    // File-backed stream preserves seq 4 and consumer ack floor across restart.
    stream.ack("worker-a", StreamOffset(4))?;
    stream.restart();
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.ack_floor("worker-a"), Some(StreamOffset(4)));
    Ok(())
}

#[test]
fn dedup_window_size_guard_and_memory_restart_isolation() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-mem-0455z", "cloud.mem.>");
    cfg.storage = StorageType::Memory;
    cfg.max_msg_size = 10;
    cfg.duplicate_window_ms = 2_500;
    let mut stream = NatsStream::new(cfg, "tenant:scale-0455z");

    let env_a = envelope("op-1", Some("idem-1"));
    assert_eq!(stream.append(&env_a, b"0123456789")?, StreamOffset(1));

    // +1 byte over max_msg_size is refused with structured LimitExceeded.
    let err = stream.append(&envelope("op-big", None), b"0123456789X");
    assert!(matches!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 10,
            requested: 11,
        })
    ));

    // Within duplicate_window_ms, same idempotency key returns original offset.
    stream.advance_clock(2_499);
    assert_eq!(stream.append(&env_a, b"0123456789")?, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    // Past duplicate_window_ms, same key allocates a fresh offset.
    stream.advance_clock(1);
    assert_eq!(stream.append(&env_a, b"0123456789")?, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Memory storage drops buffered messages on restart.
    stream.restart();
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    Ok(())
}

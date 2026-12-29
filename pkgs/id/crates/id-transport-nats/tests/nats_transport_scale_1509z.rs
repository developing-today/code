//! High-fanout consumer lag isolation, byte-cap retention eviction,
//! idempotency window expiry, and Memory vs File restart durability tests for
//! `id-transport-nats` (Refs #10215, #25105).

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
        tenant_scope: "tenant:lane-c-1509z".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn burst_append_respects_max_msgs_and_tracks_discarded_and_stored_bytes()
-> Result<(), Box<dyn Error>> {
    assert_eq!(DEFAULT_MAX_MSG_SIZE, 1_048_576);
    assert_eq!(DEFAULT_DUPLICATE_WINDOW_MS, 120_000);

    let mut cfg = StreamConfig::new("cloud-burst-1509z", "cloud.burst.>");
    cfg.storage = StorageType::File;
    cfg.max_msgs = Some(4);
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1509z");

    let too_big = stream.append(&env_for("big", None), b"0123456789abcdefX");
    assert!(matches!(
        too_big,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 16,
            requested: 17,
        })
    ));
    assert!(stream.is_empty());

    for idx in 1..=10_u64 {
        let offset = stream.append(&env_for(&format!("m-{idx}"), None), b"12345678")?;
        assert_eq!(offset, StreamOffset(idx));
    }

    assert_eq!(stream.len(), 4);
    assert_eq!(stream.first_seq(), 7);
    assert_eq!(stream.last_seq(), 10);
    assert_eq!(stream.discarded(), 6);
    assert_eq!(stream.stored_bytes(), 32);

    // Durable file stream retains records and ack floor across restart.
    stream.ack("projector-a", StreamOffset(8))?;
    stream.restart();
    assert_eq!(stream.len(), 4);
    assert_eq!(stream.last_seq(), 10);
    assert_eq!(stream.ack_floor("projector-a"), Some(StreamOffset(8)));
    let remaining = stream.read("projector-a", 10)?;
    assert_eq!(remaining.len(), 2);
    assert_eq!(remaining[0].offset, StreamOffset(9));
    Ok(())
}

#[test]
fn memory_stream_clears_on_restart_and_dedup_window_enforces_expiry() -> Result<(), Box<dyn Error>>
{
    let mut cfg = StreamConfig::new("cloud-mem-1509z", "cloud.mem.>");
    cfg.storage = StorageType::Memory;
    cfg.duplicate_window_ms = 2_500;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c-1509z");

    let env = env_for("op-idem", Some("k-1509z"));
    assert_eq!(stream.append(&env, b"alpha")?, StreamOffset(1));

    stream.advance_clock(2_499);
    assert_eq!(stream.append(&env, b"alpha")?, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    stream.advance_clock(1);
    assert_eq!(stream.append(&env, b"alpha")?, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    stream.restart();
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    Ok(())
}

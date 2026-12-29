//! High-volume retention, multi-consumer ack-floor monotonicity, dedup window,
//! restart durability, and oversize-payload guard tests for `id-transport-nats`
//! (slice 9110-08, Refs #10215).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, PortError,
    StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:lane-c-0841z".to_owned(),
        authorization_scope: "operator".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_pagination_and_retention_eviction_keep_ack_floors_monotonic()
-> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("cloud-scale-0841z", "id.cloud.>");
    cfg.max_msgs = Some(8);
    cfg.max_bytes = Some(256);

    let mut stream = NatsStream::new(cfg, "tenant:lane-c-0841z");
    let payload = [0xAB_u8; 20];

    for idx in 1..=12_u64 {
        let op = format!("op-{idx}");
        let offset = stream.append(&envelope(&op, None), &payload)?;
        assert_eq!(offset, StreamOffset(idx));
    }

    assert_eq!(stream.last_seq(), 12);
    assert_eq!(stream.len(), 8);
    assert_eq!(stream.first_seq(), 5);
    assert_eq!(stream.discarded(), 4);
    assert_eq!(stream.stored_bytes(), 160);

    let first_page = stream.read("fast-consumer", 3)?;
    let first_seqs: Vec<u64> = first_page.iter().map(|r| r.offset.0).collect();
    assert_eq!(first_seqs, vec![5, 6, 7]);

    stream.ack("fast-consumer", StreamOffset(7))?;
    assert_eq!(stream.ack_floor("fast-consumer"), Some(StreamOffset(7)));

    // Acking an older offset must never regress the consumer floor.
    stream.ack("fast-consumer", StreamOffset(5))?;
    assert_eq!(stream.ack_floor("fast-consumer"), Some(StreamOffset(7)));

    let remaining = stream.read("fast-consumer", 10)?;
    let remaining_seqs: Vec<u64> = remaining.iter().map(|r| r.offset.0).collect();
    assert_eq!(remaining_seqs, vec![8, 9, 10, 11, 12]);

    // An independent slow consumer starts from the oldest retained sequence.
    assert_eq!(stream.ack_floor("slow-consumer"), None);
    let slow_page = stream.read("slow-consumer", 4)?;
    let slow_seqs: Vec<u64> = slow_page.iter().map(|r| r.offset.0).collect();
    assert_eq!(slow_seqs, vec![5, 6, 7, 8]);
    Ok(())
}

#[test]
fn max_age_expiry_dedup_window_and_storage_restart_semantics() -> Result<(), Box<dyn Error>> {
    let mut file_cfg = StreamConfig::new("age-dedup-0841z", "id.age.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_age_ms = Some(5_000);
    file_cfg.duplicate_window_ms = 2_000;

    let mut stream = NatsStream::new(file_cfg, "tenant:lane-c-0841z");
    let seq1 = stream.append(&envelope("op-1", Some("dedup-k1")), b"alpha")?;
    assert_eq!(seq1, StreamOffset(1));

    // Inside the duplicate window, retries return the original sequence.
    stream.advance_clock(1_500);
    let dup = stream.append(&envelope("op-1-retry", Some("dedup-k1")), b"alpha")?;
    assert_eq!(dup, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    // File storage retains records and rebuilds in-window dedup keys across restarts.
    stream.restart();
    let dup_after_restart =
        stream.append(&envelope("op-1-post-restart", Some("dedup-k1")), b"alpha")?;
    assert_eq!(dup_after_restart, StreamOffset(1));
    assert_eq!(stream.len(), 1);

    // Once past duplicate_window_ms, the same key appends a fresh sequence.
    stream.advance_clock(600);
    let seq2 = stream.append(&envelope("op-2", Some("dedup-k1")), b"beta")?;
    assert_eq!(seq2, StreamOffset(2));
    assert_eq!(stream.len(), 2);

    // Advancing past max_age_ms for seq 1 evicts only seq 1 on the next append.
    stream.advance_clock(3_000);
    let seq3 = stream.append(&envelope("op-3", Some("dedup-k2")), b"gamma")?;
    assert_eq!(seq3, StreamOffset(3));
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.discarded(), 1);
    assert_eq!(stream.len(), 2);

    // Memory storage drops records, sequences, and consumer ack floors on restart.
    let mut mem_cfg = StreamConfig::new("mem-ephemeral-0841z", "id.mem.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:lane-c-0841z");
    let m1 = mem_stream.append(&envelope("m-1", None), b"one")?;
    let m2 = mem_stream.append(&envelope("m-2", None), b"two")?;
    assert_eq!(m1, StreamOffset(1));
    assert_eq!(m2, StreamOffset(2));
    mem_stream.ack("mem-c1", StreamOffset(2))?;
    assert_eq!(mem_stream.ack_floor("mem-c1"), Some(StreamOffset(2)));

    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.len(), 0);
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.ack_floor("mem-c1"), None);
    Ok(())
}

#[test]
fn oversize_payload_rejected_without_mutating_stream_accounting() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("size-guard-0841z", "id.size.>");
    cfg.max_msg_size = 64;

    let mut stream = NatsStream::new(cfg, "tenant:lane-c-0841z");
    let ok_seq = stream.append(&envelope("fit", None), &[0x11_u8; 32])?;
    assert_eq!(ok_seq, StreamOffset(1));

    let err = stream.append(&envelope("too-big", None), &[0x22_u8; 65]);
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 64,
            requested: 65,
        })
    );
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.stored_bytes(), 32);
    assert_eq!(stream.discarded(), 0);
    Ok(())
}

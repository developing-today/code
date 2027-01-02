//! Additive cloud-scale retention, deterministic clock TTL, duplicate-window
//! expiry, and byte-budget FIFO eviction tests for `id-transport-nats`
//! (`NatsStream` behind `MessageStreamPort`) (Refs #10215).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

fn env(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-perf".to_owned(),
        authorization_scope: "worker".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn clock_driven_max_age_evicts_at_exact_ttl_boundary() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("ttl-stream", "ttl.>");
    assert_eq!(cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);
    cfg.max_age_ms = Some(1_000);
    cfg.storage = StorageType::File;

    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");
    assert!(stream.is_empty());
    assert_eq!(stream.now_ms(), 0);
    assert_eq!(stream.first_seq(), 1);

    assert_eq!(stream.append(&env("a1", None), b"first")?, StreamOffset(1));
    stream.advance_clock(400);
    assert_eq!(stream.now_ms(), 400);
    assert_eq!(stream.append(&env("a2", None), b"second")?, StreamOffset(2));

    // At t=999ms, a1 (at_ms=0) is 1ms shy of TTL and remains retained.
    stream.advance_clock(599);
    assert_eq!(stream.now_ms(), 999);
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.discarded(), 0);

    // At t=1000ms, a1 expires while a2 (at_ms=400) remains retained.
    stream.advance_clock(1);
    assert_eq!(stream.now_ms(), 1_000);
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.last_seq(), 2);
    assert_eq!(stream.discarded(), 1);
    assert_eq!(stream.stored_bytes(), 6);

    // At t=1400ms, a2 also expires; first_seq advances to last_seq + 1.
    stream.advance_clock(400);
    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.last_seq(), 2);
    assert_eq!(stream.discarded(), 2);
    assert_eq!(stream.stored_bytes(), 0);
    Ok(())
}

#[test]
fn duplicate_window_boundary_and_zero_window_disable_dedup() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("dedup-clock", "dedup.>");
    cfg.duplicate_window_ms = 500;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    assert_eq!(
        stream.append(&env("op-1", Some("idem-a")), b"v1")?,
        StreamOffset(1)
    );

    // Inside window (t=499ms): duplicate key returns original offset.
    stream.advance_clock(499);
    assert_eq!(
        stream.append(&env("op-1-dup", Some("idem-a")), b"v1")?,
        StreamOffset(1)
    );
    assert_eq!(stream.len(), 1);

    // At exact boundary (t=500ms): window expired, same key appends fresh sequence.
    stream.advance_clock(1);
    assert_eq!(
        stream.append(&env("op-1-fresh", Some("idem-a")), b"v2")?,
        StreamOffset(2)
    );
    assert_eq!(stream.len(), 2);

    // Zero duplicate window turns deduplication completely off.
    let mut no_dedup_cfg = StreamConfig::new("no-dedup", "nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let mut no_dedup = NatsStream::new(no_dedup_cfg, "tenant:cloud-perf");
    assert_eq!(
        no_dedup.append(&env("z1", Some("same-key")), b"x")?,
        StreamOffset(1)
    );
    assert_eq!(
        no_dedup.append(&env("z2", Some("same-key")), b"x")?,
        StreamOffset(2)
    );
    assert_eq!(no_dedup.len(), 2);
    Ok(())
}

#[test]
fn max_bytes_evicts_oldest_records_fifo_and_tracks_accounting() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("byte-cap", "bytes.>");
    cfg.max_bytes = Some(10);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    assert_eq!(stream.append(&env("b1", None), b"1234")?, StreamOffset(1));
    assert_eq!(stream.append(&env("b2", None), b"5678")?, StreamOffset(2));
    assert_eq!(stream.stored_bytes(), 8);
    assert_eq!(stream.discarded(), 0);

    // Appending 5 bytes brings total to 13 > 10, evicting b1 (4 bytes) -> 9 bytes left.
    assert_eq!(stream.append(&env("b3", None), b"abcde")?, StreamOffset(3));
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.first_seq(), 2);
    assert_eq!(stream.stored_bytes(), 9);
    assert_eq!(stream.discarded(), 1);

    let remaining = stream.read("reader", 10)?;
    assert_eq!(remaining.len(), 2);
    assert_eq!(remaining[0].offset, StreamOffset(2));
    assert_eq!(remaining[1].offset, StreamOffset(3));
    Ok(())
}

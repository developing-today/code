//! High-fanout consumer ack isolation, byte-budget retention, dedup-window
//! expiration, and restart durability contract tests for `id-transport-nats`
//! (Refs #10215, Refs #9110).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn make_envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale-1342z".to_owned(),
        authorization_scope: "lane-c-worker".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn byte_budget_eviction_and_independent_consumer_floors() -> Result<(), String> {
    let mut cfg = StreamConfig::new("cloud-events", "cloud.>");
    cfg.max_bytes = Some(128);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale-1342z");

    let payload = [0xABu8; 32];
    for seq in 1..=8u64 {
        let off = stream
            .append(&make_envelope(&format!("op-{seq}"), None), &payload)
            .map_err(|err| format!("append {seq} failed: {err}"))?;
        if off != StreamOffset(seq) {
            return Err(format!("expected offset {seq}, got {off:?}"));
        }
    }

    if stream.len() != 4 || stream.stored_bytes() != 128 || stream.first_seq() != 5 {
        return Err(format!(
            "unexpected retention state: len={} bytes={} first={}",
            stream.len(),
            stream.stored_bytes(),
            stream.first_seq()
        ));
    }
    if stream.discarded() != 4 || stream.last_seq() != 8 {
        return Err(format!(
            "unexpected counters: discarded={} last={}",
            stream.discarded(),
            stream.last_seq()
        ));
    }

    // Fast consumer acks through 7; slow consumer stays behind eviction horizon.
    stream
        .ack("fast-worker", StreamOffset(7))
        .map_err(|err| format!("ack fast-worker failed: {err}"))?;
    stream
        .ack("slow-worker", StreamOffset(2))
        .map_err(|err| format!("ack slow-worker failed: {err}"))?;

    // Out-of-order lower ack must never move ack floor backwards.
    stream
        .ack("fast-worker", StreamOffset(5))
        .map_err(|err| format!("ack fast-worker regression failed: {err}"))?;
    if stream.ack_floor("fast-worker") != Some(StreamOffset(7)) {
        return Err(format!(
            "fast-worker ack floor regressed: {:?}",
            stream.ack_floor("fast-worker")
        ));
    }

    let fast_batch = stream
        .read("fast-worker", 10)
        .map_err(|err| format!("read fast-worker failed: {err}"))?;
    if fast_batch.len() != 1 || fast_batch[0].offset != StreamOffset(8) {
        return Err(format!("unexpected fast batch: {fast_batch:?}"));
    }

    let slow_batch = stream
        .read("slow-worker", 10)
        .map_err(|err| format!("read slow-worker failed: {err}"))?;
    if slow_batch.len() != 4 || slow_batch[0].offset != StreamOffset(5) {
        return Err(format!(
            "slow-worker did not resume at first retained seq 5: {slow_batch:?}"
        ));
    }
    Ok(())
}

#[test]
fn dedup_window_boundary_zero_window_capability_and_payload_limit() -> Result<(), String> {
    let mut cfg = StreamConfig::new("dedup-stream", "dedup.>");
    cfg.duplicate_window_ms = 1_000;
    cfg.max_msg_size = 64;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale-1342z");

    let has_idempotent = stream
        .descriptor()
        .capabilities
        .iter()
        .any(|c| *c == CapabilityId::IDEMPOTENT_APPEND);
    if !has_idempotent {
        return Err("expected IDEMPOTENT_APPEND when duplicate_window_ms > 0".to_owned());
    }

    let oversized = [0xCDu8; 65];
    match stream.append(&make_envelope("too-big", Some("k-big")), &oversized) {
        Err(PortError::LimitExceeded {
            declared: 64,
            requested: 65,
            ..
        }) => {}
        other => return Err(format!("expected LimitExceeded(64, 65), got {other:?}")),
    }
    if !stream.is_empty() || stream.last_seq() != 0 {
        return Err("oversized append mutated stream state".to_owned());
    }

    let first = stream
        .append(&make_envelope("op-1", Some("key-a")), b"hello")
        .map_err(|err| format!("first append failed: {err}"))?;
    stream.advance_clock(999);
    let dup = stream
        .append(&make_envelope("op-1-retry", Some("key-a")), b"hello")
        .map_err(|err| format!("dedup retry failed: {err}"))?;
    if dup != first || stream.len() != 1 {
        return Err(format!("expected dedup hit {first:?}, got {dup:?}"));
    }

    stream.advance_clock(1);
    let after_window = stream
        .append(&make_envelope("op-1-late", Some("key-a")), b"hello")
        .map_err(|err| format!("post-window append failed: {err}"))?;
    if after_window != StreamOffset(2) || stream.len() != 2 {
        return Err(format!(
            "expected new offset 2 after dedup expiry, got {after_window:?}"
        ));
    }

    let mut no_dedup_cfg = StreamConfig::new("no-dedup", "nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let no_dedup_stream = NatsStream::new(no_dedup_cfg, "tenant:cloud-scale-1342z");
    if no_dedup_stream
        .descriptor()
        .capabilities
        .iter()
        .any(|c| *c == CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err("zero duplicate_window_ms must not advertise IDEMPOTENT_APPEND".to_owned());
    }
    Ok(())
}

#[test]
fn file_versus_memory_storage_restart_durability() -> Result<(), String> {
    let mut file_stream = NatsStream::new(
        StreamConfig::new("durable-log", "durable.>"),
        "tenant:cloud-scale-1342z",
    );
    file_stream
        .append(&make_envelope("f1", Some("fk1")), b"persist-me")
        .map_err(|err| format!("file append failed: {err}"))?;
    file_stream
        .ack("c-file", StreamOffset(1))
        .map_err(|err| format!("file ack failed: {err}"))?;
    file_stream.restart();
    if file_stream.len() != 1
        || file_stream.last_seq() != 1
        || file_stream.ack_floor("c-file") != Some(StreamOffset(1))
    {
        return Err("file-backed stream lost state across restart".to_owned());
    }

    let mut mem_cfg = StreamConfig::new("ephemeral-log", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale-1342z");
    mem_stream
        .append(&make_envelope("m1", Some("mk1")), b"drop-me")
        .map_err(|err| format!("memory append failed: {err}"))?;
    mem_stream
        .ack("c-mem", StreamOffset(1))
        .map_err(|err| format!("memory ack failed: {err}"))?;
    mem_stream.restart();
    if !mem_stream.is_empty()
        || mem_stream.last_seq() != 0
        || mem_stream.ack_floor("c-mem").is_some()
    {
        return Err("memory-backed stream retained state across restart".to_owned());
    }
    Ok(())
}

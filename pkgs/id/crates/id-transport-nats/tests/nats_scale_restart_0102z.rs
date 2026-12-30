//! Multi-consumer ack isolation, simultaneous retention pressure, File vs. Memory
//! restart semantics, and max_msg_size boundary tests for `id_transport_nats` (#10215).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn env(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:lane-c".to_owned(),
        authorization_scope: "cloud-worker".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_ack_isolation_non_regression_and_offset_jump_recovery() -> Result<(), String> {
    let mut cfg = StreamConfig::new("cloud-events", "cloud.>");
    cfg.max_msgs = Some(3);
    cfg.max_bytes = Some(12);
    let mut stream = NatsStream::new(cfg, "tenant:lane-c");

    for i in 1..=5u64 {
        let payload = format!("m{i:03}"); // 4 bytes each -> max_bytes=12 keeps at most 3
        let off = stream
            .append(&env(&format!("op-{i}"), None), payload.as_bytes())
            .map_err(|err| format!("append {i} failed: {err}"))?;
        if off != StreamOffset(i) {
            return Err(format!("expected seq {i}, got {off:?}"));
        }
    }

    if stream.len() != 3
        || stream.stored_bytes() != 12
        || stream.first_seq() != 3
        || stream.last_seq() != 5
        || stream.discarded() != 2
    {
        return Err(format!(
            "unexpected retention metrics: len={} bytes={} first={} last={} discarded={}",
            stream.len(),
            stream.stored_bytes(),
            stream.first_seq(),
            stream.last_seq(),
            stream.discarded()
        ));
    }

    // Slow consumer with stale floor 1 resumes cleanly at first_seq (3).
    stream
        .ack("slow", StreamOffset(1))
        .map_err(|err| format!("slow ack failed: {err}"))?;
    let slow_batch = stream
        .read("slow", 10)
        .map_err(|err| format!("slow read failed: {err}"))?;
    if slow_batch.len() != 3 || slow_batch[0].offset != StreamOffset(3) {
        return Err("slow consumer must jump to first retained seq 3".to_owned());
    }

    // Fast consumer acks up to 5; backwards ack to 2 must not regress its floor.
    stream
        .ack("fast", StreamOffset(5))
        .map_err(|err| format!("fast ack failed: {err}"))?;
    stream
        .ack("fast", StreamOffset(2))
        .map_err(|err| format!("backwards ack failed: {err}"))?;
    if stream.ack_floor("fast") != Some(StreamOffset(5)) {
        return Err("ack floor must never regress".to_owned());
    }
    if stream.ack_floor("slow") != Some(StreamOffset(1)) {
        return Err("fast consumer ack must not affect slow consumer floor".to_owned());
    }
    if !stream
        .read("fast", 10)
        .map_err(|err| format!("fast read failed: {err}"))?
        .is_empty()
    {
        return Err("caught-up fast consumer must receive empty read".to_owned());
    }
    Ok(())
}

#[test]
fn file_vs_memory_restart_durability_and_dedup_index_rebuild() -> Result<(), String> {
    let mut file_cfg = StreamConfig::new("durable-log", "log.>");
    file_cfg.storage = StorageType::File;
    file_cfg.duplicate_window_ms = 10_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:lane-c");

    let s1 = file_stream
        .append(&env("op-a", Some("k-old")), b"one")
        .map_err(|err| format!("append a failed: {err}"))?;
    file_stream.advance_clock(6_000);
    let s2 = file_stream
        .append(&env("op-b", Some("k-fresh")), b"two")
        .map_err(|err| format!("append b failed: {err}"))?;
    file_stream
        .ack("worker-1", s1)
        .map_err(|err| format!("ack failed: {err}"))?;

    // Advance so k-old is outside window (at_ms=0 + 10_000 <= 11_000) while k-fresh is inside.
    file_stream.advance_clock(5_000);
    file_stream.restart();

    if file_stream.len() != 2
        || file_stream.last_seq() != 2
        || file_stream.ack_floor("worker-1") != Some(s1)
    {
        return Err("File restart must preserve records, last_seq, and consumer floors".to_owned());
    }

    // k-fresh still deduplicates to s2; k-old expired before rebuild so it appends seq 3.
    let dup = file_stream
        .append(&env("op-b-retry", Some("k-fresh")), b"two")
        .map_err(|err| format!("fresh retry failed: {err}"))?;
    if dup != s2 || file_stream.len() != 2 {
        return Err("in-window key must still deduplicate after File restart".to_owned());
    }
    let reappended = file_stream
        .append(&env("op-a-late", Some("k-old")), b"one")
        .map_err(|err| format!("expired key append failed: {err}"))?;
    if reappended != StreamOffset(3) || file_stream.len() != 3 {
        return Err("expired key must append new sequence after File restart".to_owned());
    }

    // Memory storage loses records, consumers, and sequence counter on restart.
    let mut mem_cfg = StreamConfig::new("ephemeral-log", "tmp.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:lane-c");
    mem_stream
        .append(&env("mem-1", Some("mk")), b"hi")
        .map_err(|err| format!("mem append failed: {err}"))?;
    mem_stream
        .ack("c1", StreamOffset(1))
        .map_err(|err| format!("mem ack failed: {err}"))?;
    mem_stream.restart();
    if !mem_stream.is_empty()
        || mem_stream.stored_bytes() != 0
        || mem_stream.last_seq() != 0
        || mem_stream.ack_floor("c1").is_some()
    {
        return Err("Memory restart must clear records, bytes, sequence, and consumers".to_owned());
    }
    Ok(())
}

#[test]
fn zero_dedup_window_withdraws_capability_and_max_msg_size_enforces_exact_limit()
-> Result<(), String> {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.duplicate_window_ms = 0;
    cfg.max_msg_size = 8;
    let mut stream = NatsStream::new(cfg, "tenant:lane-c");

    if stream
        .descriptor()
        .advertises(CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err("duplicate_window_ms=0 must not advertise IDEMPOTENT_APPEND".to_owned());
    }

    // Same idempotency key appends twice when dedup is disabled.
    let first = stream
        .append(&env("d1", Some("same-key")), b"12345678")
        .map_err(|err| format!("exact max_msg_size append failed: {err}"))?;
    let second = stream
        .append(&env("d2", Some("same-key")), b"12345678")
        .map_err(|err| format!("second append with dedup disabled failed: {err}"))?;
    if first != StreamOffset(1) || second != StreamOffset(2) || stream.len() != 2 {
        return Err("dedup-disabled stream must append duplicate keys".to_owned());
    }

    // 9-byte payload exceeds max_msg_size=8 and must fail without mutating state.
    match stream.append(&env("too-big", None), b"123456789") {
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 8,
            requested: 9,
        }) => {}
        other => return Err(format!("expected LimitExceeded(8, 9), got {other:?}")),
    }
    if stream.len() != 2 || stream.last_seq() != 2 {
        return Err("rejected oversized payload must not mutate stream state".to_owned());
    }
    Ok(())
}

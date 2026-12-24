//! Public-API contract tests for NatsStream retention, deduplication, multi-consumer ack, and restart semantics.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale".to_owned(),
        authorization_scope: "operator".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn dedup_window_and_age_retention_enforce_exact_clock_boundaries() -> Result<(), String> {
    let mut cfg = StreamConfig::new("events", "events.>");
    cfg.duplicate_window_ms = 5_000;
    cfg.max_age_ms = Some(10_000);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    if !stream
        .descriptor()
        .advertises(CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err("non-zero duplicate window must advertise IDEMPOTENT_APPEND".to_owned());
    }

    let first = stream
        .append(&envelope("op-1", Some("dedup-k")), b"alpha")
        .map_err(|err| format!("first append failed: {err}"))?;
    stream.advance_clock(4_999);
    let dup = stream
        .append(&envelope("op-1-retry", Some("dedup-k")), b"alpha")
        .map_err(|err| format!("in-window retry failed: {err}"))?;
    if dup != first || stream.len() != 1 || stream.last_seq() != 1 {
        return Err(format!(
            "in-window retry should return original offset {first:?}, got {dup:?} (len={})",
            stream.len()
        ));
    }

    stream.advance_clock(1);
    let after_window = stream
        .append(&envelope("op-2", Some("dedup-k")), b"beta")
        .map_err(|err| format!("post-window append failed: {err}"))?;
    if after_window != StreamOffset(2) || stream.len() != 2 {
        return Err(format!(
            "retry at exact window expiry must append seq 2, got {after_window:?}"
        ));
    }

    stream.advance_clock(5_000);
    if stream.len() != 1 || stream.first_seq() != 2 || stream.discarded() != 1 {
        return Err(format!(
            "expected seq 1 expired by max_age_ms: len={}, first_seq={}, discarded={}",
            stream.len(),
            stream.first_seq(),
            stream.discarded()
        ));
    }
    Ok(())
}

#[test]
fn multi_consumer_ack_floors_are_independent_monotonic_and_handle_retention_jumps()
-> Result<(), String> {
    let mut cfg = StreamConfig::new("fanout", "fanout.>");
    cfg.max_msgs = Some(3);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    for idx in 1_u64..=5 {
        stream
            .append(&envelope(&format!("op-{idx}"), None), b"pkt")
            .map_err(|err| format!("append {idx} failed: {err}"))?;
    }

    let slow_batch = stream
        .read("slow", 10)
        .map_err(|err| format!("slow read failed: {err}"))?;
    let offsets: Vec<u64> = slow_batch.iter().map(|r| r.offset.0).collect();
    if offsets != vec![3, 4, 5] {
        return Err(format!(
            "expected retained offsets [3, 4, 5], got {offsets:?}"
        ));
    }

    stream
        .ack("fast", StreamOffset(4))
        .map_err(|err| format!("fast ack failed: {err}"))?;
    stream
        .ack("fast", StreamOffset(2))
        .map_err(|err| format!("regressing ack failed: {err}"))?;
    if stream.ack_floor("fast") != Some(StreamOffset(4)) {
        return Err(format!(
            "ack floor must be monotonic at 4, got {:?}",
            stream.ack_floor("fast")
        ));
    }
    if stream.ack_floor("slow").is_some() {
        return Err("unacked consumer must not have an ack floor yet".to_owned());
    }

    let fast_remaining = stream
        .read("fast", 10)
        .map_err(|err| format!("fast read failed: {err}"))?;
    if fast_remaining.len() != 1 || fast_remaining[0].offset != StreamOffset(5) {
        return Err(format!(
            "fast consumer should see only seq 5, got {fast_remaining:?}"
        ));
    }
    let capped = stream
        .read("slow", 2)
        .map_err(|err| format!("capped read failed: {err}"))?;
    if capped.len() != 2
        || capped[0].offset != StreamOffset(3)
        || capped[1].offset != StreamOffset(4)
    {
        return Err(format!(
            "read(max=2) should cap without advancing floor: {capped:?}"
        ));
    }
    Ok(())
}

#[test]
fn file_and_memory_storage_restarts_and_size_limit_match_contract() -> Result<(), String> {
    let mut file_cfg = StreamConfig::new("durable-log", "durable.>");
    file_cfg.max_msg_size = 4;
    file_cfg.duplicate_window_ms = 60_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");
    if !file_stream.descriptor().guarantees.durable {
        return Err("file-backed NatsStream must declare durable=true".to_owned());
    }

    let err = file_stream.append(&envelope("too-big", None), b"12345");
    if !matches!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 4,
            requested: 5,
        })
    ) {
        return Err(format!(
            "expected LimitExceeded for 5-byte payload, got {err:?}"
        ));
    }
    if file_stream.last_seq() != 0 || file_stream.stored_bytes() != 0 {
        return Err("rejected oversized payload must not mutate stream state".to_owned());
    }

    let s1 = file_stream
        .append(&envelope("ok-1", Some("k1")), b"abcd")
        .map_err(|e| format!("valid append failed: {e}"))?;
    file_stream
        .ack("worker-a", s1)
        .map_err(|e| format!("ack failed: {e}"))?;
    file_stream.restart();

    if file_stream.len() != 1
        || file_stream.last_seq() != 1
        || file_stream.ack_floor("worker-a") != Some(StreamOffset(1))
    {
        return Err("file-backed restart must preserve records, seq, and ack floors".to_owned());
    }
    let replay_dup = file_stream
        .append(&envelope("ok-1-retry", Some("k1")), b"abcd")
        .map_err(|e| format!("post-restart dedup failed: {e}"))?;
    if replay_dup != s1 {
        return Err("file-backed restart must rebuild in-window dedup index".to_owned());
    }

    let mut mem_cfg = StreamConfig::new("ephemeral", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");
    if mem_stream.descriptor().guarantees.durable {
        return Err("memory-backed NatsStream must declare durable=false".to_owned());
    }
    let m1 = mem_stream
        .append(&envelope("m-1", Some("mk1")), b"hi")
        .map_err(|e| format!("memory append failed: {e}"))?;
    mem_stream
        .ack("worker-b", m1)
        .map_err(|e| format!("memory ack failed: {e}"))?;
    mem_stream.restart();
    if !mem_stream.is_empty()
        || mem_stream.last_seq() != 0
        || mem_stream.stored_bytes() != 0
        || mem_stream.ack_floor("worker-b").is_some()
    {
        return Err(
            "memory-backed restart must clear records, bytes, seq, and consumers".to_owned(),
        );
    }
    Ok(())
}

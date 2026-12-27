//! High-volume retention pressure, dedup window boundaries, restart durability,
//! and max_msg_size enforcement tests for `id_transport_nats` (Refs #10215).

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:scale-1202z".to_owned(),
        authorization_scope: "cloud-worker".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn high_volume_age_and_count_retention_with_consumer_catchup() -> Result<(), String> {
    let mut cfg = StreamConfig::new("scale-stream", "scale.>");
    cfg.max_msgs = Some(64);
    cfg.max_age_ms = Some(1_000);
    let mut stream = NatsStream::new(cfg, "tenant:scale-1202z");

    for i in 1..=200u64 {
        let payload = format!("rec-{i:04}");
        let off = stream
            .append(&envelope(&format!("op-{i}"), None), payload.as_bytes())
            .map_err(|err| format!("append {i} failed: {err}"))?;
        if off != StreamOffset(i) {
            return Err(format!("expected offset {i}, got {off:?}"));
        }
        stream.advance_clock(10);
    }

    if stream.len() != 64 {
        return Err(format!(
            "expected 64 retained records, got {}",
            stream.len()
        ));
    }
    if stream.first_seq() != 137 || stream.last_seq() != 200 || stream.discarded() != 136 {
        return Err(format!(
            "unexpected sequence window: first={} last={} discarded={}",
            stream.first_seq(),
            stream.last_seq(),
            stream.discarded()
        ));
    }

    // Advance clock past max_age_ms for older retained entries (oldest was at 1360ms, now=2000ms).
    stream.advance_clock(600);
    // Append one fresh record at t=2600ms to trigger retention sweep (cutoff = 1600ms).
    let fresh = stream
        .append(&envelope("op-201", None), b"rec-0201")
        .map_err(|err| format!("fresh append failed: {err}"))?;
    if fresh != StreamOffset(201) {
        return Err(format!("expected seq 201, got {fresh:?}"));
    }
    if stream.first_seq() <= 137 {
        return Err(format!(
            "age retention should have evicted records older than 1000ms, first_seq={}",
            stream.first_seq()
        ));
    }

    // New consumer replays strictly from first_seq() in ascending order.
    let batch = stream
        .read("late-joiner", 100)
        .map_err(|err| format!("late-joiner read failed: {err}"))?;
    if batch.is_empty() || batch[0].offset != StreamOffset(stream.first_seq()) {
        return Err("new consumer must start at first_seq()".to_owned());
    }
    for pair in batch.windows(2) {
        if pair[1].offset.0 != pair[0].offset.0 + 1 {
            return Err("stream offsets must be strictly contiguous".to_owned());
        }
    }

    // Acking up to 200 leaves only seq 201 for that consumer.
    stream
        .ack("late-joiner", StreamOffset(200))
        .map_err(|err| format!("ack failed: {err}"))?;
    let tail = stream
        .read("late-joiner", 10)
        .map_err(|err| format!("tail read failed: {err}"))?;
    if tail.len() != 1 || tail[0].offset != StreamOffset(201) {
        return Err(format!(
            "expected single tail record 201, got {} records",
            tail.len()
        ));
    }
    Ok(())
}

#[test]
fn dedup_window_boundary_and_zero_window_capability_advertisement() -> Result<(), String> {
    let mut cfg = StreamConfig::new("dedup-stream", "dedup.>");
    cfg.duplicate_window_ms = 500;
    let mut stream = NatsStream::new(cfg, "tenant:scale-1202z");

    if !stream
        .descriptor()
        .advertises(CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err("non-zero duplicate window must advertise IDEMPOTENT_APPEND".to_owned());
    }

    let first = stream
        .append(&envelope("op-a", Some("k-1")), b"payload-1")
        .map_err(|err| format!("first append failed: {err}"))?;
    stream.advance_clock(499);
    let retry_in_window = stream
        .append(&envelope("op-a-retry", Some("k-1")), b"payload-1")
        .map_err(|err| format!("in-window retry failed: {err}"))?;
    if retry_in_window != first || stream.len() != 1 {
        return Err(
            "retry inside duplicate window must return original offset without appending"
                .to_owned(),
        );
    }

    stream.advance_clock(2); // now = 501 > 500
    let after_window = stream
        .append(&envelope("op-a-late", Some("k-1")), b"payload-1")
        .map_err(|err| format!("post-window append failed: {err}"))?;
    if after_window == first || stream.len() != 2 {
        return Err("retry after duplicate window must append a new record".to_owned());
    }

    let mut no_dedup_cfg = StreamConfig::new("no-dedup", "nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let no_dedup = NatsStream::new(no_dedup_cfg, "tenant:scale-1202z");
    if no_dedup
        .descriptor()
        .advertises(CapabilityId::IDEMPOTENT_APPEND)
    {
        return Err("zero duplicate window must not advertise IDEMPOTENT_APPEND".to_owned());
    }
    Ok(())
}

#[test]
fn file_vs_memory_restart_and_max_msg_size_boundary() -> Result<(), String> {
    let mut file_cfg = StreamConfig::new("file-stream", "file.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_msg_size = 16;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:scale-1202z");

    let exact_ok = file_stream
        .append(&envelope("op-exact", Some("k-file")), &[b'x'; 16])
        .map_err(|err| format!("exact max_msg_size append failed: {err}"))?;
    if exact_ok != StreamOffset(1) {
        return Err("exact max_msg_size payload should succeed at seq 1".to_owned());
    }

    let oversized = file_stream.append(&envelope("op-big", None), &[b'y'; 17]);
    if !matches!(oversized, Err(PortError::LimitExceeded { .. })) {
        return Err(
            "payload exceeding max_msg_size must return PortError::LimitExceeded".to_owned(),
        );
    }
    if file_stream.len() != 1 || file_stream.last_seq() != 1 {
        return Err("rejected oversized append must not mutate stream state".to_owned());
    }

    file_stream
        .ack("durable-c", StreamOffset(1))
        .map_err(|err| format!("ack failed: {err}"))?;
    file_stream.restart();

    if file_stream.len() != 1
        || file_stream.last_seq() != 1
        || file_stream.ack_floor("durable-c") != Some(StreamOffset(1))
    {
        return Err(
            "File storage restart must preserve records, seq counter, and ack floors".to_owned(),
        );
    }
    let dedup_after_restart = file_stream
        .append(&envelope("op-exact-retry", Some("k-file")), &[b'x'; 16])
        .map_err(|err| format!("post-restart dedup failed: {err}"))?;
    if dedup_after_restart != StreamOffset(1) || file_stream.len() != 1 {
        return Err(
            "File storage restart must rebuild dedup index for retained records".to_owned(),
        );
    }

    let mut mem_cfg = StreamConfig::new("mem-stream", "mem.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:scale-1202z");
    let _ = mem_stream
        .append(&envelope("op-mem", Some("k-mem")), b"ephemeral")
        .map_err(|err| format!("mem append failed: {err}"))?;
    mem_stream
        .ack("mem-c", StreamOffset(1))
        .map_err(|err| format!("mem ack failed: {err}"))?;
    mem_stream.restart();

    if !mem_stream.is_empty()
        || mem_stream.last_seq() != 0
        || mem_stream.ack_floor("mem-c").is_some()
    {
        return Err(
            "Memory storage restart must clear records, seq counter, and ack floors".to_owned(),
        );
    }
    Ok(())
}

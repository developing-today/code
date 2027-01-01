//! Cloud-scale regression suite for `id-transport-nats` (Refs #10215).
//!
//! Covers storage durability across restart, combined retention limits
//! (`max_age_ms`, `max_msgs`, `max_bytes`), independent multi-consumer ack
//! floors and gap recovery, exact duplicate-window boundary and negotiation,
//! `max_msg_size` boundary enforcement, and high-volume pagination with
//! clock saturation safety.

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{
    DEFAULT_DUPLICATE_WINDOW_MS, DEFAULT_MAX_MSG_SIZE, NatsStream, StorageType, StreamConfig,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_envelope(op_id: &str, dedup_key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op_id.to_owned(),
        idempotency_key: dedup_key.map(str::to_owned),
        tenant_scope: "tenant:cloud-perf".to_owned(),
        authorization_scope: "writer".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op_id}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn file_vs_memory_storage_descriptor_guarantees_and_restart_semantics() -> TestResult {
    let file_cfg = StreamConfig::new("events-file", "events.>");
    assert_eq!(file_cfg.storage, StorageType::File);
    assert_eq!(file_cfg.duplicate_window_ms, DEFAULT_DUPLICATE_WINDOW_MS);
    assert_eq!(file_cfg.max_msg_size, DEFAULT_MAX_MSG_SIZE);

    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-perf");
    let file_desc = file_stream.descriptor();
    assert_eq!(file_desc.kind, PortKind::MessageStream);
    assert_eq!(file_desc.resource_id, "nats-stream:events-file");
    assert_eq!(file_desc.scope, "tenant:cloud-perf");
    assert!(file_desc.guarantees.ordered);
    assert!(file_desc.guarantees.durable);
    assert!(!file_desc.guarantees.atomic_outbox);
    assert!(!file_desc.guarantees.exactly_once);
    assert_eq!(
        file_desc.limits.max_message_bytes,
        Some(DEFAULT_MAX_MSG_SIZE)
    );

    let s1 = file_stream.append(&make_envelope("op-1", Some("k-1")), b"alpha")?;
    let s2 = file_stream.append(&make_envelope("op-2", Some("k-2")), b"beta")?;
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(s2, StreamOffset(2));
    file_stream.ack("worker-a", s1)?;

    file_stream.restart();
    assert_eq!(file_stream.len(), 2);
    assert_eq!(file_stream.last_seq(), 2);
    assert_eq!(file_stream.ack_floor("worker-a"), Some(StreamOffset(1)));
    // In-window dedup survives file restart.
    let dup = file_stream.append(&make_envelope("op-1-retry", Some("k-1")), b"alpha")?;
    assert_eq!(dup, s1);
    assert_eq!(file_stream.len(), 2);

    let mut mem_cfg = StreamConfig::new("events-mem", "events.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-perf");
    assert!(!mem_stream.descriptor().guarantees.durable);
    let m1 = mem_stream.append(&make_envelope("m-1", Some("mk-1")), b"payload")?;
    assert_eq!(m1, StreamOffset(1));
    mem_stream.ack("worker-m", m1)?;

    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.ack_floor("worker-m"), None);
    let m2 = mem_stream.append(&make_envelope("m-1-after", Some("mk-1")), b"payload")?;
    assert_eq!(m2, StreamOffset(1));
    Ok(())
}

#[test]
fn combined_max_age_max_msgs_and_max_bytes_retention_under_load() -> TestResult {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_age_ms = Some(500);
    cfg.max_msgs = Some(24);
    cfg.max_bytes = Some(200);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    for idx in 1..=256_u64 {
        let op = format!("op-{idx}");
        let payload = vec![b'x'; 10];
        let offset = stream.append(&make_envelope(&op, None), &payload)?;
        assert_eq!(offset, StreamOffset(idx));
        assert!(stream.len() <= 20);
        assert!(stream.stored_bytes() <= 200);
        assert_eq!(stream.last_seq(), idx);
        let retained = u64::try_from(stream.len())?;
        assert_eq!(stream.discarded(), idx - retained);
        if !stream.is_empty() {
            assert_eq!(stream.first_seq(), idx - retained + 1);
        }
        if idx % 16 == 0 {
            stream.advance_clock(100);
        }
    }

    // Advance past max_age_ms to evict all remaining records.
    stream.advance_clock(600);
    assert!(stream.is_empty());
    assert_eq!(stream.stored_bytes(), 0);
    assert_eq!(stream.first_seq(), stream.last_seq() + 1);
    assert_eq!(stream.discarded(), 256);
    Ok(())
}

#[test]
fn multi_consumer_independent_ack_floors_gap_recovery_and_zero_max_read() -> TestResult {
    let mut cfg = StreamConfig::new("multi-consumer", "mc.>");
    cfg.max_msgs = Some(15);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    for idx in 1..=10_u64 {
        let op = format!("msg-{idx}");
        stream.append(&make_envelope(&op, None), op.as_bytes())?;
    }

    // Zero-max read returns empty without creating or advancing a consumer.
    assert!(stream.read("fast", 0)?.is_empty());
    assert_eq!(stream.ack_floor("fast"), None);

    // Independent ack floors for 4 consumers.
    stream.ack("fast", StreamOffset(10))?;
    stream.ack("mid", StreamOffset(6))?;
    stream.ack("slow", StreamOffset(2))?;

    // Stale ack must never rewind.
    stream.ack("fast", StreamOffset(4))?;
    assert_eq!(stream.ack_floor("fast"), Some(StreamOffset(10)));

    assert!(stream.read("fast", 5)?.is_empty());
    let mid_batch = stream.read("mid", 2)?;
    assert_eq!(mid_batch.len(), 2);
    assert_eq!(mid_batch[0].offset, StreamOffset(7));
    assert_eq!(mid_batch[1].offset, StreamOffset(8));

    // Append 15 more messages (total 25, retained 11..=25) so slow's floor falls behind first_seq.
    for idx in 11..=25_u64 {
        let op = format!("msg-{idx}");
        stream.append(&make_envelope(&op, None), op.as_bytes())?;
    }
    assert_eq!(stream.first_seq(), 11);

    // Slow consumer resumes cleanly at first_seq (11), seeing the gap.
    let slow_resume = stream.read("slow", 3)?;
    assert_eq!(slow_resume.len(), 3);
    assert_eq!(slow_resume[0].offset, StreamOffset(11));
    assert_eq!(slow_resume[2].offset, StreamOffset(13));

    // Brand-new late consumer also replays from first_seq (11).
    let late_batch = stream.read("late", 2)?;
    assert_eq!(late_batch.len(), 2);
    assert_eq!(late_batch[0].offset, StreamOffset(11));
    Ok(())
}

#[test]
fn dedup_window_boundary_exact_expiry_republish_and_zero_window_negotiation() -> TestResult {
    let mut cfg = StreamConfig::new("dedup-boundary", "dedup.>");
    cfg.duplicate_window_ms = 250;
    cfg.max_msgs = Some(2);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    let s1 = stream.append(&make_envelope("a", Some("key-a")), b"v1")?;
    stream.advance_clock(249);
    // Still inside window: 0 + 250 > 249.
    assert_eq!(
        stream.append(&make_envelope("a-dup", Some("key-a")), b"v1")?,
        s1
    );

    // Exactly at window boundary: 0 + 250 <= 250 -> expires and appends a new sequence.
    stream.advance_clock(1);
    let s2 = stream.append(&make_envelope("a-new", Some("key-a")), b"v2")?;
    assert_eq!(s2, StreamOffset(2));

    // Evict s1 and s2 via max_msgs=2 by appending two more records, then restart File stream.
    let s3 = stream.append(&make_envelope("b", Some("key-b")), b"v3")?;
    let s4 = stream.append(&make_envelope("c", Some("key-c")), b"v4")?;
    assert_eq!(s3, StreamOffset(3));
    assert_eq!(s4, StreamOffset(4));
    assert_eq!(stream.first_seq(), 3);

    // File restart rebuilds dedup only from retained records (s3, s4), so key-a is forgotten.
    stream.restart();
    assert_eq!(
        stream.append(&make_envelope("b-dup", Some("key-b")), b"v3")?,
        s3
    );
    let s5 = stream.append(&make_envelope("a-post-restart", Some("key-a")), b"v5")?;
    assert_eq!(s5, StreamOffset(5));

    // Zero duplicate window stops advertising IDEMPOTENT_APPEND and fails negotiation.
    let mut no_dedup_cfg = StreamConfig::new("no-dedup", "nodedup.>");
    no_dedup_cfg.duplicate_window_ms = 0;
    let no_dedup = NatsStream::new(no_dedup_cfg, "tenant:cloud-perf");
    assert!(
        !no_dedup
            .descriptor()
            .advertises(CapabilityId::IDEMPOTENT_APPEND)
    );
    let req = OperationRequest {
        required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        no_dedup.negotiate(&req),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::IDEMPOTENT_APPEND,
            port: PortKind::MessageStream,
        })
    );
    Ok(())
}

#[test]
fn max_msg_size_boundary_exact_accept_and_oversize_reject_without_seq_advance() -> TestResult {
    let mut cfg = StreamConfig::new("size-guard", "size.>");
    cfg.max_msg_size = 64;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    let exact = vec![0x5a_u8; 64];
    let s1 = stream.append(&make_envelope("exact", Some("k-exact")), &exact)?;
    assert_eq!(s1, StreamOffset(1));
    assert_eq!(stream.stored_bytes(), 64);

    let oversize = vec![0x5a_u8; 65];
    let err = stream.append(&make_envelope("too-big", Some("k-oversize")), &oversize);
    assert_eq!(
        err,
        Err(PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 64,
            requested: 65,
        })
    );
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.stored_bytes(), 64);

    // Rejected key must not have been recorded in dedup.
    let small_same_key = stream.append(&make_envelope("small-retry", Some("k-oversize")), b"ok")?;
    assert_eq!(small_same_key, StreamOffset(2));
    Ok(())
}

#[test]
fn high_volume_append_read_ack_throughput_and_clock_saturation_safety() -> TestResult {
    let mut cfg = StreamConfig::new("high-vol", "vol.>");
    cfg.max_age_ms = Some(10_000);
    let mut stream = NatsStream::new(cfg, "tenant:cloud-perf");

    for idx in 1..=2_000_u64 {
        let op = format!("hv-{idx}");
        let payload = idx.to_le_bytes();
        let off = stream.append(&make_envelope(&op, None), &payload)?;
        assert_eq!(off, StreamOffset(idx));
    }
    assert_eq!(stream.len(), 2_000);
    assert_eq!(stream.stored_bytes(), 16_000);

    // Paginate through all 2,000 records in 50-record windows.
    let mut seen = 0_u64;
    loop {
        let batch = stream.read("bulk-reader", 50)?;
        if batch.is_empty() {
            break;
        }
        for rec in &batch {
            seen += 1;
            assert_eq!(rec.offset, StreamOffset(seen));
        }
        if let Some(last) = batch.last() {
            stream.ack("bulk-reader", last.offset)?;
        }
    }
    assert_eq!(seen, 2_000);
    assert_eq!(stream.ack_floor("bulk-reader"), Some(StreamOffset(2_000)));

    // Saturating clock advance must not overflow and must evict aged records cleanly.
    stream.advance_clock(u64::MAX);
    assert_eq!(stream.now_ms(), u64::MAX);
    assert!(stream.is_empty());
    assert_eq!(stream.discarded(), 2_000);
    Ok(())
}

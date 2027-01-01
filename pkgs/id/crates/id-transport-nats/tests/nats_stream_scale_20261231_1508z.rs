//! Multi-consumer cursor isolation, payload-size boundary enforcement,
//! File vs. Memory restart durability, and high-fanout dedup/eviction scale
//! tests for `id-transport-nats` (`NatsStream` behind `MessageStreamPort`)
//! (Refs #10215).

use std::error::Error;

use id_core::port::{
    DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, Port,
    PortError, StreamOffset,
};
use id_transport_nats::{NatsStream, StorageType, StreamConfig};

fn envelope(op: &str, key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: key.map(str::to_owned),
        tenant_scope: "tenant:cloud-scale".to_owned(),
        authorization_scope: "member".to_owned(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{op}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn multi_consumer_independent_ack_floors_and_monotonicity() -> Result<(), Box<dyn Error>> {
    let mut stream = NatsStream::new(
        StreamConfig::new("fanout", "fanout.>"),
        "tenant:cloud-scale",
    );

    for seq in 1_u64..=20 {
        let offset = stream.append(
            &envelope(&format!("op-{seq}"), None),
            format!("payload-{seq:02}").as_bytes(),
        )?;
        assert_eq!(offset, StreamOffset(seq));
    }

    assert!(stream.read("fast", 0)?.is_empty());

    // Read is at-least-once and does not advance the consumer's ack floor.
    let first_page = stream.read("fast", 5)?;
    assert_eq!(first_page.len(), 5);
    assert_eq!(first_page[0].offset, StreamOffset(1));
    assert_eq!(first_page[4].offset, StreamOffset(5));
    assert_eq!(stream.ack_floor("fast"), None);

    let redelivered = stream.read("fast", 5)?;
    assert_eq!(redelivered[0].offset, StreamOffset(1));

    // Consumers advance independently and floors never move backwards.
    stream.ack("fast", StreamOffset(15))?;
    stream.ack("medium", StreamOffset(8))?;
    stream.ack("slow", StreamOffset(2))?;
    stream.ack("fast", StreamOffset(4))?;

    assert_eq!(stream.ack_floor("fast"), Some(StreamOffset(15)));
    assert_eq!(stream.ack_floor("medium"), Some(StreamOffset(8)));
    assert_eq!(stream.ack_floor("slow"), Some(StreamOffset(2)));

    let fast_rem = stream.read("fast", 10)?;
    assert_eq!(fast_rem.len(), 5);
    assert_eq!(fast_rem[0].offset, StreamOffset(16));
    assert_eq!(fast_rem[4].offset, StreamOffset(20));

    let med_rem = stream.read("medium", 4)?;
    assert_eq!(med_rem.len(), 4);
    assert_eq!(med_rem[0].offset, StreamOffset(9));
    assert_eq!(med_rem[3].offset, StreamOffset(12));

    let slow_rem = stream.read("slow", 3)?;
    assert_eq!(slow_rem.len(), 3);
    assert_eq!(slow_rem[0].offset, StreamOffset(3));
    assert_eq!(slow_rem[2].offset, StreamOffset(5));
    Ok(())
}

#[test]
fn max_msg_size_limit_exceeded_leaves_stream_state_and_dedup_untouched()
-> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("bounded", "bounded.>");
    cfg.max_msg_size = 16;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");
    assert_eq!(stream.descriptor().limits.max_message_bytes, Some(16));

    // Exact boundary succeeds.
    let exact = [b'a'; 16];
    assert_eq!(
        stream.append(&envelope("ok-16", Some("k-exact")), &exact)?,
        StreamOffset(1)
    );

    // 1 byte over limit is rejected before mutating sequence or dedup state.
    let oversize = [b'b'; 17];
    let Err(err) = stream.append(&envelope("too-big", Some("k-retry")), &oversize) else {
        return Err("expected LimitExceeded for 17-byte payload".into());
    };
    assert_eq!(
        err,
        PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 16,
            requested: 17,
        }
    );
    assert_eq!(stream.len(), 1);
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.stored_bytes(), 16);

    // Reusing the same idempotency key with a valid payload succeeds cleanly.
    let valid_retry = [b'c'; 12];
    assert_eq!(
        stream.append(&envelope("retry-ok", Some("k-retry")), &valid_retry)?,
        StreamOffset(2)
    );
    assert_eq!(stream.len(), 2);
    assert_eq!(stream.stored_bytes(), 28);
    Ok(())
}

#[test]
fn file_restart_rebuilds_dedup_for_retained_only_and_memory_restart_wipes_all()
-> Result<(), Box<dyn Error>> {
    let mut file_cfg = StreamConfig::new("durable-cloud", "durable.>");
    file_cfg.storage = StorageType::File;
    file_cfg.max_msgs = Some(2);
    file_cfg.duplicate_window_ms = 1_000;
    let mut file_stream = NatsStream::new(file_cfg, "tenant:cloud-scale");
    assert!(file_stream.descriptor().guarantees.durable);

    assert_eq!(
        file_stream.append(&envelope("m1", Some("k1")), b"one")?,
        StreamOffset(1)
    );
    assert_eq!(
        file_stream.append(&envelope("m2", Some("k2")), b"two")?,
        StreamOffset(2)
    );
    assert_eq!(
        file_stream.append(&envelope("m3", Some("k3")), b"thr")?,
        StreamOffset(3)
    );
    // k1 was evicted by max_msgs = 2.
    assert_eq!(file_stream.first_seq(), 2);
    assert_eq!(file_stream.discarded(), 1);
    file_stream.ack("worker-a", StreamOffset(2))?;

    file_stream.restart();

    // Retained keys still deduplicate after restart; consumer ack floor survives.
    assert_eq!(
        file_stream.append(&envelope("m2-dup", Some("k2")), b"two")?,
        StreamOffset(2)
    );
    assert_eq!(
        file_stream.append(&envelope("m3-dup", Some("k3")), b"thr")?,
        StreamOffset(3)
    );
    assert_eq!(file_stream.ack_floor("worker-a"), Some(StreamOffset(2)));

    // Evicted key k1 is no longer in the rebuilt dedup index, so it appends anew.
    assert_eq!(
        file_stream.append(&envelope("m1-again", Some("k1")), b"one")?,
        StreamOffset(4)
    );
    assert_eq!(file_stream.last_seq(), 4);

    // Memory storage loses all records, consumers, and sequence state on restart.
    let mut mem_cfg = StreamConfig::new("ephemeral-cloud", "ephemeral.>");
    mem_cfg.storage = StorageType::Memory;
    let mut mem_stream = NatsStream::new(mem_cfg, "tenant:cloud-scale");
    assert!(!mem_stream.descriptor().guarantees.durable);

    assert_eq!(
        mem_stream.append(&envelope("e1", Some("ek1")), b"alpha")?,
        StreamOffset(1)
    );
    assert_eq!(
        mem_stream.append(&envelope("e2", Some("ek2")), b"beta")?,
        StreamOffset(2)
    );
    mem_stream.ack("worker-b", StreamOffset(1))?;

    mem_stream.restart();
    assert!(mem_stream.is_empty());
    assert_eq!(mem_stream.stored_bytes(), 0);
    assert_eq!(mem_stream.last_seq(), 0);
    assert_eq!(mem_stream.first_seq(), 1);
    assert_eq!(mem_stream.ack_floor("worker-b"), None);
    assert!(mem_stream.read("worker-b", 10)?.is_empty());
    Ok(())
}

#[test]
fn high_fanout_dedup_expiry_and_eviction_accounting() -> Result<(), Box<dyn Error>> {
    let mut cfg = StreamConfig::new("high-fanout", "events.>");
    cfg.max_msgs = Some(32);
    cfg.duplicate_window_ms = 100;
    let mut stream = NatsStream::new(cfg, "tenant:cloud-scale");

    for idx in 1_u64..=128 {
        let key = format!("key-{idx:03}");
        let payload = format!("evt-{idx:03}");
        let offset = stream.append(
            &envelope(&format!("op-{idx}"), Some(&key)),
            payload.as_bytes(),
        )?;
        assert_eq!(offset, StreamOffset(idx));
        if idx % 16 == 0 {
            stream.advance_clock(25);
        }
    }

    assert_eq!(stream.len(), 32);
    assert_eq!(stream.discarded(), 96);
    assert_eq!(stream.first_seq(), 97);
    assert_eq!(stream.last_seq(), 128);

    // Recent key still inside the 100ms window deduplicates to its original offset.
    assert_eq!(
        stream.append(&envelope("dup-128", Some("key-128")), b"evt-128")?,
        StreamOffset(128)
    );
    assert_eq!(stream.last_seq(), 128);

    // Old key from t=0 (now_ms == 200 >= 100) has expired and appends as seq 129.
    assert_eq!(
        stream.append(&envelope("reappend-001", Some("key-001")), b"evt-001")?,
        StreamOffset(129)
    );
    assert_eq!(stream.len(), 32);
    assert_eq!(stream.first_seq(), 98);
    assert_eq!(stream.last_seq(), 129);
    assert_eq!(stream.discarded(), 97);
    Ok(())
}

//! NATS JetStream-shaped ordered-stream contract tests (slice 9110-08,
//! #10215), evidence first, per the issue.
//!
//! Oracle (model, from the issue): a contract-only ordered stream test
//! passes duplicate and restart traces without a Kafka or NATS client.
//! The verifier is an independent in-memory reference model, written in
//! this file straight from the semantics the adapter documents:
//! sequences from 1, a bounded duplicate window, limits-based
//! retention, cumulative acks, and what a restart keeps for each storage
//! type. The adapter must agree with the model step for step.
//!
//! The same port-level script also runs through the Kafka-like double
//! from slice 9110-02 (#10160). Both adapters deliver the same payloads
//! in the same order, which shows the second adapter fits the stable
//! port without changing its core semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "support/kafka_like_ordered_stream.rs"]
mod kafka_like_ordered_stream;

use std::collections::{BTreeMap, VecDeque};

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortError, PortKind, StreamOffset,
};
use id_transport_nats::{DEFAULT_DUPLICATE_WINDOW_MS, NatsStream, StorageType, StreamConfig};
use kafka_like_ordered_stream::KafkaLikeOrderedStream;

/// The independent reference model.
#[derive(Debug, Clone)]
struct Model {
    file: bool,
    window: u64,
    max_msgs: Option<usize>,
    max_age: Option<u64>,
    now: u64,
    last: u64,
    /// (sequence, appended at, key, payload)
    log: VecDeque<(u64, u64, Option<String>, Vec<u8>)>,
    seen: BTreeMap<String, (u64, u64)>,
    floors: BTreeMap<String, u64>,
}

impl Model {
    fn new(config: &StreamConfig) -> Self {
        Self {
            file: config.storage == StorageType::File,
            window: config.duplicate_window_ms,
            max_msgs: config.max_msgs.map(|n| usize::try_from(n).unwrap()),
            max_age: config.max_age_ms,
            now: 0,
            last: 0,
            log: VecDeque::new(),
            seen: BTreeMap::new(),
            floors: BTreeMap::new(),
        }
    }

    fn expire(&mut self) {
        if let Some(age) = self.max_age {
            self.log.retain(|(_, at, _, _)| at + age > self.now);
        }
        if let Some(max) = self.max_msgs {
            while self.log.len() > max {
                self.log.pop_front();
            }
        }
        let (now, window) = (self.now, self.window);
        self.seen.retain(|_, (_, at)| *at + window > now);
    }

    fn tick(&mut self, ms: u64) {
        self.now += ms;
        self.expire();
    }

    fn append(&mut self, key: Option<&str>, payload: &[u8]) -> u64 {
        self.expire();
        let key = key.filter(|_| self.window > 0);
        if let Some(seq) = key.and_then(|k| self.seen.get(k)).map(|(seq, _)| *seq) {
            return seq;
        }
        self.last += 1;
        self.log.push_back((
            self.last,
            self.now,
            key.map(str::to_string),
            payload.to_vec(),
        ));
        if let Some(k) = key {
            self.seen.insert(k.to_string(), (self.last, self.now));
        }
        self.expire();
        self.last
    }

    fn read(&self, consumer: &str, max: usize) -> Vec<(u64, Vec<u8>)> {
        let floor = self.floors.get(consumer).copied().unwrap_or(0);
        self.log
            .iter()
            .filter(|(seq, ..)| *seq > floor)
            .take(max)
            .map(|(seq, _, _, payload)| (*seq, payload.clone()))
            .collect()
    }

    fn ack(&mut self, consumer: &str, seq: u64) {
        let floor = self.floors.entry(consumer.to_string()).or_insert(0);
        *floor = (*floor).max(seq);
    }

    fn restart(&mut self) {
        if self.file {
            self.seen.clear();
            for (seq, at, key, _) in &self.log {
                if let Some(k) = key {
                    if at + self.window > self.now {
                        self.seen.entry(k.clone()).or_insert((*seq, *at));
                    }
                }
            }
        } else {
            self.log.clear();
            self.seen.clear();
            self.floors.clear();
            self.last = 0;
        }
    }
}

fn envelope(operation_id: &str, idempotency_key: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: operation_id.to_string(),
        idempotency_key: idempotency_key.map(str::to_string),
        tenant_scope: "tenant:test".to_string(),
        authorization_scope: "member".to_string(),
        deadline_unix_ms: None,
        trace_id: format!("trace-{operation_id}"),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

/// One step of a trace, applied to both the adapter and the model.
#[derive(Debug, Clone, Copy)]
enum Step {
    Append(&'static str, Option<&'static str>, &'static [u8]),
    Tick(u64),
    Read(&'static str),
    Ack(&'static str, u64),
    Restart,
}

/// Run `steps` against a fresh adapter and model, checking every
/// observation. Returns the adapter for follow-up assertions.
fn run(config: &StreamConfig, steps: &[Step]) -> NatsStream {
    let mut stream = NatsStream::new(config.clone(), "tenant:test");
    let mut model = Model::new(config);
    for (i, step) in steps.iter().enumerate() {
        match *step {
            Step::Append(op, key, payload) => {
                let got = stream.append(&envelope(op, key), payload).unwrap();
                let want = model.append(key, payload);
                assert_eq!(got, StreamOffset(want), "step {i}: append {op}");
            }
            Step::Tick(ms) => {
                stream.advance_clock(ms);
                model.tick(ms);
            }
            Step::Read(consumer) => {
                let got: Vec<(u64, Vec<u8>)> = stream
                    .read(consumer, 100)
                    .unwrap()
                    .into_iter()
                    .map(|r| (r.offset.0, r.payload))
                    .collect();
                assert_eq!(got, model.read(consumer, 100), "step {i}: read {consumer}");
            }
            Step::Ack(consumer, seq) => {
                stream.ack(consumer, StreamOffset(seq)).unwrap();
                model.ack(consumer, seq);
            }
            Step::Restart => {
                stream.restart();
                model.restart();
            }
        }
        assert_eq!(stream.len(), model.log.len(), "step {i}: retained count");
        assert_eq!(stream.last_seq(), model.last, "step {i}: last sequence");
    }
    stream
}

#[test]
fn negotiation_grants_only_what_the_stream_declares() {
    let stream = NatsStream::new(StreamConfig::new("orders", "orders.>"), "tenant:test");
    let descriptor = stream.descriptor();
    assert_eq!(descriptor.kind, PortKind::MessageStream);
    assert!(descriptor.guarantees.ordered);
    assert!(descriptor.guarantees.durable, "file storage is durable");
    assert!(
        !descriptor.guarantees.exactly_once,
        "bounded dedup never claims exactly-once"
    );

    let profile = stream
        .negotiate(&OperationRequest {
            required_capabilities: vec![
                CapabilityId::ORDERED_STREAM,
                CapabilityId::IDEMPOTENT_APPEND,
            ],
            protocol_version: PORT_CONTRACT_VERSION,
        })
        .unwrap();
    assert!(profile.grants(CapabilityId::ORDERED_STREAM));
    assert!(profile.grants(CapabilityId::IDEMPOTENT_APPEND));

    let refused = stream
        .negotiate(&OperationRequest {
            required_capabilities: vec![CapabilityId::ATOMIC_OUTBOX],
            protocol_version: PORT_CONTRACT_VERSION,
        })
        .unwrap_err();
    assert_eq!(
        refused,
        PortError::UnsupportedCapability {
            capability: CapabilityId::ATOMIC_OUTBOX,
            port: PortKind::MessageStream,
        }
    );

    // With deduplication off, an operation that needs idempotent
    // append is refused before any side effect.
    let mut no_dedup = StreamConfig::new("orders", "orders.>");
    no_dedup.duplicate_window_ms = 0;
    no_dedup.storage = StorageType::Memory;
    let plain = NatsStream::new(no_dedup, "tenant:test");
    assert!(
        !plain.descriptor().guarantees.durable,
        "memory storage is not durable"
    );
    let err = plain
        .negotiate(&OperationRequest {
            required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
            protocol_version: PORT_CONTRACT_VERSION,
        })
        .unwrap_err();
    assert!(matches!(err, PortError::UnsupportedCapability { .. }));
    assert!(plain.is_empty());

    let old = plain
        .negotiate(&OperationRequest {
            required_capabilities: vec![CapabilityId::ORDERED_STREAM],
            protocol_version: PORT_CONTRACT_VERSION - 1,
        })
        .unwrap_err();
    assert!(matches!(old, PortError::VersionMismatch { .. }));
}

#[test]
fn duplicate_trace_dedups_inside_the_window_and_appends_after_it() {
    let config = StreamConfig::new("orders", "orders.>");
    let stream = run(
        &config,
        &[
            Step::Append("op-a", Some("k-a"), b"a"),
            Step::Append("op-b", Some("k-b"), b"b"),
            // A producer retry inside the window: same sequence, no record.
            Step::Tick(1_000),
            Step::Append("op-a-retry", Some("k-a"), b"a"),
            // Two distinct operations without a key both land.
            Step::Append("op-c", None, b"c"),
            Step::Append("op-c2", None, b"c"),
            Step::Read("consumer-1"),
            // Redelivery: nothing acked, so the same records come back.
            Step::Read("consumer-1"),
            Step::Ack("consumer-1", 2),
            Step::Read("consumer-1"),
            // A fresh consumer replays from the first retained sequence.
            Step::Read("consumer-2"),
            // A retry after the window has passed is a new record.
            Step::Tick(DEFAULT_DUPLICATE_WINDOW_MS),
            Step::Append("op-a-late-retry", Some("k-a"), b"a"),
            Step::Read("consumer-1"),
        ],
    );
    assert_eq!(
        stream.len(),
        5,
        "one in-window retry deduplicated, one late retry landed"
    );
    assert_eq!(stream.ack_floor("consumer-1"), Some(StreamOffset(2)));
    assert_eq!(stream.ack_floor("consumer-2"), None);
}

#[test]
fn acks_are_cumulative_and_never_move_backwards() {
    let config = StreamConfig::new("orders", "orders.>");
    let stream = run(
        &config,
        &[
            Step::Append("a", None, b"a"),
            Step::Append("b", None, b"b"),
            Step::Append("c", None, b"c"),
            Step::Ack("c1", 2),
            Step::Ack("c1", 1),
            Step::Read("c1"),
            Step::Ack("c1", 3),
            Step::Read("c1"),
        ],
    );
    assert_eq!(stream.ack_floor("c1"), Some(StreamOffset(3)));
    assert!(stream.read("c1", 10).unwrap().is_empty());
}

#[test]
fn file_storage_restart_keeps_records_floors_and_in_window_dedup() {
    let config = StreamConfig::new("orders", "orders.>");
    let stream = run(
        &config,
        &[
            Step::Append("op-a", Some("k-a"), b"a"),
            Step::Append("op-b", Some("k-b"), b"b"),
            Step::Append("op-c", Some("k-c"), b"c"),
            Step::Ack("worker", 1),
            Step::Restart,
            // The consumer resumes after its floor; b and c are redelivered.
            Step::Read("worker"),
            // A producer retry after the restart, still inside the
            // window, is recognised from the stored record.
            Step::Tick(5_000),
            Step::Append("op-b-retry", Some("k-b"), b"b"),
            // Sequences carry on from where they were.
            Step::Append("op-d", None, b"d"),
            Step::Read("worker"),
        ],
    );
    assert_eq!(stream.last_seq(), 4);
    assert_eq!(stream.ack_floor("worker"), Some(StreamOffset(1)));
}

#[test]
fn restart_forgets_keys_whose_records_were_discarded() {
    let mut config = StreamConfig::new("orders", "orders.>");
    config.max_msgs = Some(1);
    let stream = run(
        &config,
        &[
            Step::Append("op-a", Some("k-a"), b"a"),
            Step::Append("op-b", Some("k-b"), b"b"),
            // Before the restart the dedup index still knows k-a.
            Step::Append("op-a-retry", Some("k-a"), b"a"),
            Step::Restart,
            // After it, k-a's record is gone and so is the key: the
            // retry appends again. This is the bound the adapter states.
            Step::Append("op-a-retry-2", Some("k-a"), b"a"),
        ],
    );
    assert_eq!(stream.last_seq(), 3);
}

#[test]
fn memory_storage_restart_loses_everything() {
    let mut config = StreamConfig::new("orders", "orders.>");
    config.storage = StorageType::Memory;
    let stream = run(
        &config,
        &[
            Step::Append("op-a", Some("k-a"), b"a"),
            Step::Append("op-b", None, b"b"),
            Step::Ack("worker", 1),
            Step::Restart,
            Step::Read("worker"),
            // The key is forgotten and sequences start again at 1.
            Step::Append("op-a-retry", Some("k-a"), b"a"),
            Step::Read("worker"),
        ],
    );
    assert_eq!(stream.last_seq(), 1);
    assert_eq!(stream.ack_floor("worker"), None);
}

#[test]
fn retention_discards_oldest_and_a_lagging_consumer_sees_the_gap() {
    let mut config = StreamConfig::new("events", "events.>");
    config.max_msgs = Some(3);
    let stream = run(
        &config,
        &[
            Step::Append("1", None, b"1"),
            Step::Append("2", None, b"2"),
            Step::Ack("slow", 1),
            Step::Append("3", None, b"3"),
            Step::Append("4", None, b"4"),
            Step::Append("5", None, b"5"),
            // Sequence 2 was discarded before "slow" acked it; the read
            // jumps from the floor (1) straight to 3.
            Step::Read("slow"),
        ],
    );
    let read = stream.read("slow", 10).unwrap();
    assert_eq!(read.first().unwrap().offset, StreamOffset(3));
    assert_eq!(stream.first_seq(), 3);
    assert_eq!(stream.discarded(), 2);
}

#[test]
fn age_limit_discards_records_as_the_clock_moves() {
    let mut config = StreamConfig::new("events", "events.>");
    config.max_age_ms = Some(10_000);
    let stream = run(
        &config,
        &[
            Step::Append("1", None, b"1"),
            Step::Tick(6_000),
            Step::Append("2", None, b"2"),
            Step::Tick(4_000),
            Step::Read("c"),
            Step::Tick(6_000),
            Step::Read("c"),
        ],
    );
    assert!(stream.is_empty());
    assert_eq!(stream.first_seq(), 3, "an empty stream reports last + 1");
}

#[test]
fn oversized_messages_hit_the_declared_limit_before_any_write() {
    let mut stream = NatsStream::new(StreamConfig::new("orders", "orders.>"), "tenant:test");
    let payload = vec![0u8; 1_048_577];
    let err = stream
        .append(&envelope("op-big", Some("k-big")), &payload)
        .unwrap_err();
    assert_eq!(
        err,
        PortError::LimitExceeded {
            limit: "max_message_bytes",
            declared: 1_048_576,
            requested: 1_048_577,
        }
    );
    assert!(stream.is_empty());
    // The refused key was not remembered.
    let seq = stream
        .append(&envelope("op-small", Some("k-big")), b"ok")
        .unwrap();
    assert_eq!(seq, StreamOffset(1));
}

/// The same port-level script, written only against
/// [`MessageStreamPort`]. It returns the payloads a consumer sees,
/// in order, after each read.
fn port_script<S: MessageStreamPort>(stream: &mut S) -> Vec<Vec<Vec<u8>>> {
    let mut seen = Vec::new();
    stream.append(&envelope("a", Some("k-a")), b"a").unwrap();
    stream.append(&envelope("b", Some("k-b")), b"b").unwrap();
    stream
        .append(&envelope("a-retry", Some("k-a")), b"a")
        .unwrap();
    stream.append(&envelope("c", None), b"c").unwrap();
    let first = stream.read("c1", 10).unwrap();
    seen.push(first.iter().map(|r| r.payload.clone()).collect());
    // Ack through the second record the consumer saw, by its offset.
    let second_offset = first[1].offset;
    stream.ack("c1", second_offset).unwrap();
    seen.push(
        stream
            .read("c1", 10)
            .unwrap()
            .into_iter()
            .map(|r| r.payload)
            .collect(),
    );
    seen.push(
        stream
            .read("c2", 2)
            .unwrap()
            .into_iter()
            .map(|r| r.payload)
            .collect(),
    );
    seen
}

#[test]
fn both_adapters_deliver_the_same_payloads_through_the_same_port() {
    let mut kafka_like = KafkaLikeOrderedStream::new("stream:test", "tenant:test");
    let mut nats = NatsStream::new(StreamConfig::new("orders", "orders.>"), "tenant:test");
    let from_kafka_like = port_script(&mut kafka_like);
    let from_nats = port_script(&mut nats);
    assert_eq!(from_kafka_like, from_nats);
    assert_eq!(
        from_nats,
        vec![
            vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            vec![b"c".to_vec()],
            vec![b"a".to_vec(), b"b".to_vec()],
        ]
    );
    // Offsets are adapter-local: the double counts from 0, JetStream
    // from 1. Callers compare offsets only within one adapter.
    assert_eq!(kafka_like.len(), nats.len());
}

#[test]
fn traces_are_deterministic() {
    let mut config = StreamConfig::new("events", "events.>");
    config.max_msgs = Some(2);
    let steps = [
        Step::Append("1", Some("k1"), b"1"),
        Step::Tick(10),
        Step::Append("2", Some("k2"), b"2"),
        Step::Append("3", None, b"3"),
        Step::Ack("c", 2),
        Step::Restart,
        Step::Read("c"),
    ];
    let a = run(&config, &steps);
    let b = run(&config, &steps);
    assert_eq!(a.read("c", 10).unwrap(), b.read("c", 10).unwrap());
    assert_eq!(a.last_seq(), b.last_seq());
}

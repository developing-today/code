//! A NATS `JetStream`-shaped ordered-stream adapter behind the stable
//! message-stream port (slice 9110-08, #10215).
//!
//! **Contract proof only.** This crate shows that a second
//! ordered-stream adapter fits [`MessageStreamPort`] without any change
//! to the port's core semantics. It models `JetStream`'s stream and
//! consumer behaviour in memory. It does not link a NATS client, open a
//! socket or select a deployment, and nothing should wire it into a
//! production path: the issue's start trigger for a production adapter
//! is a named product consumer, and none has been named.
//!
//! # How `JetStream` maps onto the port
//!
//! | Port concept | `JetStream` concept modelled here |
//! |---|---|
//! | [`StreamOffset`] | The stream sequence. It starts at 1 and never repeats while the stream exists. |
//! | `append` with an idempotency key | A publish carrying a `Nats-Msg-Id` header. |
//! | `read(consumer, max)` | A pull fetch on a durable consumer named `consumer`, starting after its ack floor. |
//! | `ack(consumer, offset)` | An `AckAll` acknowledgement: every sequence up to and including `offset` is done. |
//!
//! # Semantics, stated plainly
//!
//! - **Ack.** Acks are cumulative per consumer and never move the floor
//!   backwards. Consumers are independent: one consumer's ack does not
//!   affect another's floor.
//! - **Ordering.** Records are delivered in stream-sequence order. The
//!   adapter has one subject and so one ordering scope.
//! - **Redelivery.** `read` does not advance a consumer. Anything not
//!   acked is returned again on the next read, so delivery is
//!   at-least-once. `JetStream`'s `ack_wait` and `max_deliver` timers are
//!   not modelled. Under the port, redelivery is driven by the reader,
//!   not by a timer.
//! - **Deduplication.** A retry carrying the same idempotency key
//!   returns the original sequence and appends nothing, but only inside
//!   the stream's duplicate window. That window is two minutes by
//!   default. A retry after the window has passed appends a second
//!   record. Deduplication is therefore bounded. It is the reason the
//!   adapter never claims exactly-once. With the window set to zero the
//!   adapter stops advertising [`CapabilityId::IDEMPOTENT_APPEND`], and
//!   negotiation refuses an operation that requires it.
//! - **Replay.** A new consumer starts at the stream's first retained
//!   sequence, so it replays everything the stream still holds.
//! - **Retention.** The limits policy discards the oldest records. A
//!   record goes when it is older than `max_age_ms`, when the stream
//!   holds more than `max_msgs` records, or when the stream holds more
//!   than `max_bytes` payload bytes. Discarding never waits for
//!   consumers. A consumer whose floor falls behind the first retained
//!   sequence resumes at that sequence, and it sees the loss as a jump
//!   in offsets.
//! - **Restart.** [`NatsStream::restart`] models a server restart. File
//!   storage keeps the records, every consumer's ack floor and the
//!   sequence counter. It rebuilds the dedup index from the retained
//!   records still inside the window, so a retry whose original record
//!   was discarded is no longer recognised. Memory storage loses the
//!   records, the consumers, the dedup index and the sequence counter.
//!   The descriptor declares `durable` only for file storage.
//! - **Limits.** A payload larger than `max_msg_size` is refused with
//!   [`PortError::LimitExceeded`] before anything is stored. The default
//!   is 1 MiB, the NATS server's default `max_payload`.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};

use id_core::port::{
    CapabilityId, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION, Port,
    PortDescriptor, PortError, PortKind, PortLimits, SemanticGuarantees, StreamOffset,
    StreamRecord,
};

/// `JetStream`'s default duplicate window: two minutes.
pub const DEFAULT_DUPLICATE_WINDOW_MS: u64 = 120_000;

/// The NATS server's default `max_payload`: 1 MiB.
pub const DEFAULT_MAX_MSG_SIZE: u64 = 1_048_576;

/// Where the stream keeps its records, which decides what survives
/// [`NatsStream::restart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageType {
    /// File storage: records, consumers and the sequence counter
    /// survive a restart.
    File,
    /// Memory storage: a restart loses everything.
    Memory,
}

/// The stream's configuration, using `JetStream`'s names. A limit set to
/// `None` is unlimited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamConfig {
    /// The stream name. It becomes the port's resource id.
    pub name: String,
    /// The one subject the stream captures.
    pub subject: String,
    /// File or memory storage.
    pub storage: StorageType,
    /// The most records the stream keeps.
    pub max_msgs: Option<u64>,
    /// The most payload bytes the stream keeps.
    pub max_bytes: Option<u64>,
    /// The oldest a record may be, in milliseconds, before it is
    /// discarded.
    pub max_age_ms: Option<u64>,
    /// How long an idempotency key is remembered, in milliseconds.
    /// Zero turns deduplication off.
    pub duplicate_window_ms: u64,
    /// The largest payload accepted, in bytes.
    pub max_msg_size: u64,
}

impl StreamConfig {
    /// A file-backed stream with no retention limits, the default
    /// duplicate window and the default message size limit.
    pub fn new(name: &str, subject: &str) -> Self {
        Self {
            name: name.to_string(),
            subject: subject.to_string(),
            storage: StorageType::File,
            max_msgs: None,
            max_bytes: None,
            max_age_ms: None,
            duplicate_window_ms: DEFAULT_DUPLICATE_WINDOW_MS,
            max_msg_size: DEFAULT_MAX_MSG_SIZE,
        }
    }
}

/// One stored record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    seq: u64,
    at_ms: u64,
    msg_id: Option<String>,
    operation_id: String,
    payload: Vec<u8>,
}

/// The in-memory `JetStream`-shaped stream. Time is explicit: the
/// stream's clock starts at zero and moves only through
/// [`NatsStream::advance_clock`], so every trace is deterministic.
#[derive(Debug, Clone)]
pub struct NatsStream {
    descriptor: PortDescriptor,
    config: StreamConfig,
    now_ms: u64,
    last_seq: u64,
    messages: VecDeque<Stored>,
    stored_bytes: u64,
    /// Idempotency key to (sequence, time first seen).
    dedup: BTreeMap<String, (u64, u64)>,
    /// FIFO expiry queue of (time first seen, idempotency key) for O(1) amortized eviction.
    dedup_expiry: VecDeque<(u64, String)>,
    /// Durable consumer name to ack floor (0 means nothing acked).
    consumers: BTreeMap<String, u64>,
    discarded: u64,
}

fn payload_len(payload: &[u8]) -> u64 {
    u64::try_from(payload.len()).unwrap_or(u64::MAX)
}

fn descriptor_for(config: &StreamConfig, scope: &str) -> PortDescriptor {
    let mut optional_capabilities = vec![CapabilityId::ORDERED_STREAM];
    if config.duplicate_window_ms > 0 {
        optional_capabilities.push(CapabilityId::IDEMPOTENT_APPEND);
    }
    PortDescriptor {
        kind: PortKind::MessageStream,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: format!("nats-stream:{}", config.name),
        scope: scope.to_string(),
        required_capabilities: Vec::new(),
        optional_capabilities,
        guarantees: SemanticGuarantees {
            ordered: true,
            durable: config.storage == StorageType::File,
            atomic_commit: false,
            atomic_outbox: false,
            exactly_once: false,
        },
        limits: PortLimits {
            max_record_bytes: None,
            max_batch_records: None,
            max_message_bytes: Some(config.max_msg_size),
        },
    }
}

impl NatsStream {
    /// A stream with `config`, bound to the tenant `scope`.
    pub fn new(config: StreamConfig, scope: &str) -> Self {
        Self {
            descriptor: descriptor_for(&config, scope),
            config,
            now_ms: 0,
            last_seq: 0,
            messages: VecDeque::new(),
            stored_bytes: 0,
            dedup: BTreeMap::new(),
            dedup_expiry: VecDeque::new(),
            consumers: BTreeMap::new(),
            discarded: 0,
        }
    }

    /// The stream's configuration.
    pub const fn config(&self) -> &StreamConfig {
        &self.config
    }

    /// The stream's clock, in milliseconds since it was created.
    pub const fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// Move the clock forward by `ms` and apply the age limit.
    pub fn advance_clock(&mut self, ms: u64) {
        self.now_ms = self.now_ms.saturating_add(ms);
        self.enforce_limits();
    }

    /// Records currently retained.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Whether the stream retains no records.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Payload bytes currently retained.
    pub const fn stored_bytes(&self) -> u64 {
        self.stored_bytes
    }

    /// The first retained sequence, or `last_seq + 1` when the stream
    /// is empty (`JetStream` reports the same).
    pub fn first_seq(&self) -> u64 {
        self.messages
            .front()
            .map_or_else(|| self.last_seq.saturating_add(1), |m| m.seq)
    }

    /// The last sequence ever assigned. It does not go down when
    /// records are discarded.
    pub const fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// Records discarded by the retention limits so far.
    pub const fn discarded(&self) -> u64 {
        self.discarded
    }

    /// A consumer's ack floor, if the consumer exists. A consumer comes
    /// into existence on its first ack.
    pub fn ack_floor(&self, consumer: &str) -> Option<StreamOffset> {
        self.consumers.get(consumer).copied().map(StreamOffset)
    }

    /// Model a server restart. See the crate docs for what each
    /// storage type keeps.
    pub fn restart(&mut self) {
        match self.config.storage {
            StorageType::File => {
                self.dedup.clear();
                self.dedup_expiry.clear();
                if self.config.duplicate_window_ms > 0 {
                    for message in &self.messages {
                        if let Some(key) = &message.msg_id
                            && self.in_window(message.at_ms)
                            && let Entry::Vacant(slot) = self.dedup.entry(key.clone())
                        {
                            slot.insert((message.seq, message.at_ms));
                            self.dedup_expiry.push_back((message.at_ms, key.clone()));
                        }
                    }
                }
            }
            StorageType::Memory => {
                self.messages.clear();
                self.stored_bytes = 0;
                self.dedup.clear();
                self.dedup_expiry.clear();
                self.consumers.clear();
                self.last_seq = 0;
            }
        }
    }

    const fn in_window(&self, at_ms: u64) -> bool {
        at_ms.saturating_add(self.config.duplicate_window_ms) > self.now_ms
    }

    fn discard_front(&mut self) {
        if let Some(old) = self.messages.pop_front() {
            self.stored_bytes = self.stored_bytes.saturating_sub(payload_len(&old.payload));
            self.discarded = self.discarded.saturating_add(1);
        }
    }

    fn enforce_retention_limits(&mut self) {
        if let Some(max_age) = self.config.max_age_ms {
            while self
                .messages
                .front()
                .is_some_and(|m| m.at_ms.saturating_add(max_age) <= self.now_ms)
            {
                self.discard_front();
            }
        }
        if let Some(max_msgs) = self.config.max_msgs {
            while u64::try_from(self.messages.len()).unwrap_or(u64::MAX) > max_msgs {
                self.discard_front();
            }
        }
        if let Some(max_bytes) = self.config.max_bytes {
            while self.stored_bytes > max_bytes && !self.messages.is_empty() {
                self.discard_front();
            }
        }
    }

    fn expire_dedup(&mut self) {
        let window = self.config.duplicate_window_ms;
        let now = self.now_ms;
        while let Some((seen_ms, _)) = self.dedup_expiry.front() {
            if seen_ms.saturating_add(window) > now {
                break;
            }
            if let Some((seen_ms, key)) = self.dedup_expiry.pop_front()
                && self
                    .dedup
                    .get(&key)
                    .is_some_and(|(_, current_seen)| *current_seen == seen_ms)
            {
                self.dedup.remove(&key);
            }
        }
    }

    fn enforce_limits(&mut self) {
        self.enforce_retention_limits();
        self.expire_dedup();
    }
}

impl Port for NatsStream {
    fn descriptor(&self) -> &PortDescriptor {
        &self.descriptor
    }
}

impl MessageStreamPort for NatsStream {
    fn append(
        &mut self,
        envelope: &OperationEnvelope,
        payload: &[u8],
    ) -> Result<StreamOffset, PortError> {
        let size = payload_len(payload);
        if size > self.config.max_msg_size {
            return Err(PortError::LimitExceeded {
                limit: "max_message_bytes",
                declared: self.config.max_msg_size,
                requested: size,
            });
        }
        // Expire dedup entries and aged records before looking up the
        // key, so a retry exactly at the window's end appends again.
        self.enforce_limits();
        let msg_id = if self.config.duplicate_window_ms > 0 {
            envelope.idempotency_key.clone()
        } else {
            None
        };
        if let Some(key) = &msg_id
            && let Some((seq, _)) = self.dedup.get(key)
        {
            return Ok(StreamOffset(*seq));
        }
        self.last_seq = self.last_seq.saturating_add(1);
        let seq = self.last_seq;
        self.messages.push_back(Stored {
            seq,
            at_ms: self.now_ms,
            msg_id: msg_id.clone(),
            operation_id: envelope.operation_id.clone(),
            payload: payload.to_vec(),
        });
        self.stored_bytes = self.stored_bytes.saturating_add(size);
        if let Some(key) = msg_id {
            self.dedup_expiry.push_back((self.now_ms, key.clone()));
            self.dedup.insert(key, (seq, self.now_ms));
        }
        self.enforce_retention_limits();
        Ok(StreamOffset(seq))
    }

    fn read(&self, consumer: &str, max: u32) -> Result<Vec<StreamRecord>, PortError> {
        let floor = self.consumers.get(consumer).copied().unwrap_or(0);
        let take = usize::try_from(max).unwrap_or(usize::MAX);
        let start = self.messages.partition_point(|m| m.seq <= floor);
        Ok(self
            .messages
            .range(start..)
            .take(take)
            .map(|m| StreamRecord {
                offset: StreamOffset(m.seq),
                operation_id: m.operation_id.clone(),
                payload: m.payload.clone(),
            })
            .collect())
    }

    fn ack(&mut self, consumer: &str, offset: StreamOffset) -> Result<(), PortError> {
        if let Some(floor) = self.consumers.get_mut(consumer) {
            if offset.0 > *floor {
                *floor = offset.0;
            }
        } else {
            self.consumers.insert(consumer.to_string(), offset.0);
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_core::port::DataClassification;

    fn env(op: &str, key: Option<&str>) -> OperationEnvelope {
        OperationEnvelope {
            operation_id: op.to_string(),
            idempotency_key: key.map(str::to_string),
            tenant_scope: "tenant:test".to_string(),
            authorization_scope: "member".to_string(),
            deadline_unix_ms: None,
            trace_id: format!("trace-{op}"),
            protocol_version: PORT_CONTRACT_VERSION,
            data_classification: DataClassification::Internal,
        }
    }

    #[test]
    fn message_stream_negotiation_does_not_offer_blob_or_outbox_authority() {
        use id_core::port::OperationRequest;

        fn require_message_stream<T: MessageStreamPort>(_stream: &T) {}

        let stream = NatsStream::new(StreamConfig::new("s", "s.>"), "tenant:test");
        require_message_stream(&stream);
        assert_eq!(stream.descriptor().kind, PortKind::MessageStream);
        let request = |capability| OperationRequest {
            required_capabilities: vec![capability],
            protocol_version: PORT_CONTRACT_VERSION,
        };
        assert!(
            stream
                .negotiate(&request(CapabilityId::ORDERED_STREAM))
                .is_ok()
        );
        for capability in [CapabilityId::RANGE_READ, CapabilityId::ATOMIC_OUTBOX] {
            assert_eq!(
                stream.negotiate(&request(capability)),
                Err(PortError::UnsupportedCapability {
                    capability,
                    port: PortKind::MessageStream,
                })
            );
        }
        assert!(!stream.descriptor().guarantees.atomic_outbox);
        assert!(!stream.descriptor().guarantees.exactly_once);
    }

    #[test]
    fn sequences_start_at_one_and_survive_discards() {
        let mut config = StreamConfig::new("s", "s.>");
        config.max_msgs = Some(2);
        let mut stream = NatsStream::new(config, "tenant:test");
        assert_eq!(stream.first_seq(), 1);
        for op in ["a", "b", "c"] {
            stream.append(&env(op, None), op.as_bytes()).unwrap();
        }
        assert_eq!(stream.first_seq(), 2);
        assert_eq!(stream.last_seq(), 3);
        assert_eq!(stream.discarded(), 1);
    }

    #[test]
    fn a_zero_window_turns_deduplication_off() {
        let mut config = StreamConfig::new("s", "s.>");
        config.duplicate_window_ms = 0;
        let mut stream = NatsStream::new(config, "tenant:test");
        assert!(
            !stream
                .descriptor()
                .advertises(CapabilityId::IDEMPOTENT_APPEND)
        );
        let a = stream.append(&env("a", Some("k")), b"a").unwrap();
        let b = stream.append(&env("a2", Some("k")), b"a").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn byte_limit_discards_oldest() {
        let mut config = StreamConfig::new("s", "s.>");
        config.max_bytes = Some(5);
        let mut stream = NatsStream::new(config, "tenant:test");
        stream.append(&env("a", None), b"aaa").unwrap();
        stream.append(&env("b", None), b"bbb").unwrap();
        assert_eq!(stream.len(), 1);
        assert_eq!(stream.stored_bytes(), 3);
        assert_eq!(stream.first_seq(), 2);
    }

    #[test]
    fn binary_search_read_skips_acked_prefix_and_handles_caught_up_consumers() {
        let mut stream = NatsStream::new(StreamConfig::new("s", "s.>"), "tenant:test");
        for i in 1..=10 {
            let op = format!("op-{i}");
            stream.append(&env(&op, None), op.as_bytes()).unwrap();
        }
        stream.ack("c1", StreamOffset(6)).unwrap();
        let batch = stream.read("c1", 2).unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0].offset, StreamOffset(7));
        assert_eq!(batch[1].offset, StreamOffset(8));

        stream.ack("c1", StreamOffset(10)).unwrap();
        assert!(stream.read("c1", 4).unwrap().is_empty());
        // Monotonic floor: stale ack must not rewind.
        stream.ack("c1", StreamOffset(3)).unwrap();
        assert_eq!(stream.ack_floor("c1"), Some(StreamOffset(10)));
    }

    #[test]
    fn fifo_dedup_expiry_evicts_at_window_boundary_and_survives_file_restart() {
        let mut config = StreamConfig::new("s", "s.>");
        config.duplicate_window_ms = 100;
        let mut stream = NatsStream::new(config, "tenant:test");

        let s1 = stream.append(&env("a", Some("k1")), b"1").unwrap();
        stream.advance_clock(50);
        let s2 = stream.append(&env("b", Some("k2")), b"2").unwrap();
        assert_eq!(stream.append(&env("a-dup", Some("k1")), b"1").unwrap(), s1);

        // At t=100, k1 expires (0 + 100 <= 100) while k2 remains active (50 + 100 > 100).
        stream.advance_clock(50);
        let s3 = stream.append(&env("a-new", Some("k1")), b"1").unwrap();
        assert_ne!(s3, s1);
        assert_eq!(stream.append(&env("b-dup", Some("k2")), b"2").unwrap(), s2);

        // File restart rebuilds both dedup map and expiry queue.
        stream.restart();
        assert_eq!(stream.append(&env("b-dup2", Some("k2")), b"2").unwrap(), s2);
        stream.advance_clock(50);
        let s4 = stream.append(&env("b-new", Some("k2")), b"2").unwrap();
        assert_ne!(s4, s2);
    }
}

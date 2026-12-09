#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::port::{
    CapabilityId, DataClassification, MessageStreamPort, OperationEnvelope, PORT_CONTRACT_VERSION,
    Port, PortDescriptor, PortError, PortKind, PortLimits, SemanticGuarantees, StreamOffset,
    StreamRecord,
};

struct MemStream {
    desc: PortDescriptor,
    records: Vec<StreamRecord>,
    idempotency: BTreeMap<String, StreamOffset>,
    cursors: BTreeMap<String, u64>,
}

impl MemStream {
    fn new() -> Self {
        Self {
            desc: PortDescriptor {
                kind: PortKind::MessageStream,
                contract_version: PORT_CONTRACT_VERSION,
                resource_id: "mem-stream".to_owned(),
                scope: "test".to_owned(),
                required_capabilities: vec![
                    CapabilityId::ORDERED_STREAM,
                    CapabilityId::IDEMPOTENT_APPEND,
                ],
                optional_capabilities: vec![],
                guarantees: SemanticGuarantees {
                    ordered: true,
                    ..SemanticGuarantees::default()
                },
                limits: PortLimits::default(),
            },
            records: Vec::new(),
            idempotency: BTreeMap::new(),
            cursors: BTreeMap::new(),
        }
    }
}

impl Port for MemStream {
    fn descriptor(&self) -> &PortDescriptor {
        &self.desc
    }
}

impl MessageStreamPort for MemStream {
    fn append(
        &mut self,
        envelope: &OperationEnvelope,
        payload: &[u8],
    ) -> Result<StreamOffset, PortError> {
        if let Some(key) = &envelope.idempotency_key
            && let Some(&existing) = self.idempotency.get(key)
        {
            return Ok(existing);
        }
        let offset = StreamOffset(self.records.len() as u64);
        self.records.push(StreamRecord {
            offset,
            operation_id: envelope.operation_id.clone(),
            payload: payload.to_vec(),
        });
        if let Some(key) = &envelope.idempotency_key {
            self.idempotency.insert(key.clone(), offset);
        }
        Ok(offset)
    }

    fn read(&self, consumer: &str, max: u32) -> Result<Vec<StreamRecord>, PortError> {
        let start =
            usize::try_from(*self.cursors.get(consumer).unwrap_or(&0)).unwrap_or(usize::MAX);
        Ok(self
            .records
            .iter()
            .skip(start)
            .take(max as usize)
            .cloned()
            .collect())
    }

    fn ack(&mut self, consumer: &str, offset: StreamOffset) -> Result<(), PortError> {
        let next = offset.0.saturating_add(1);
        let entry = self.cursors.entry(consumer.to_owned()).or_insert(0);
        if next > *entry {
            *entry = next;
        }
        Ok(())
    }
}

fn env(op: &str, idem: Option<&str>) -> OperationEnvelope {
    OperationEnvelope {
        operation_id: op.to_owned(),
        idempotency_key: idem.map(str::to_owned),
        tenant_scope: "t1".to_owned(),
        authorization_scope: "w".to_owned(),
        deadline_unix_ms: None,
        trace_id: "tr".to_owned(),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Internal,
    }
}

#[test]
fn message_stream_port_deduplicates_idempotent_appends_and_advances_only_on_ack() {
    let mut stream = MemStream::new();
    let o0 = stream.append(&env("op-1", Some("k1")), b"first").unwrap();
    let o0_retry = stream.append(&env("op-1", Some("k1")), b"first").unwrap();
    let o1 = stream.append(&env("op-2", Some("k2")), b"second").unwrap();
    assert_eq!(o0, StreamOffset(0));
    assert_eq!(o0_retry, o0);
    assert_eq!(o1, StreamOffset(1));

    // Reading without ack redelivers the same records.
    let first_read = stream.read("c1", 10).unwrap();
    let second_read = stream.read("c1", 10).unwrap();
    assert_eq!(first_read.len(), 2);
    assert_eq!(first_read, second_read);

    // Acking offset 0 advances only past offset 0.
    stream.ack("c1", o0).unwrap();
    let after_ack = stream.read("c1", 10).unwrap();
    assert_eq!(after_ack.len(), 1);
    assert_eq!(after_ack[0].offset, o1);
}

//! Usage: `id-graph-export < record.cbor > projection.json` (no arguments).
//!
//! Verify one canonical graph envelope before emitting any JSON. The signer
//! label is a signed claim, not a trust decision. Callers must authorize the
//! key and graph separately and retain the CBOR as the primary evidence.

use std::io::{self, Read, Write};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use id_core::graph::record::open;
use id_core::graph::term::{ObjectRef, Term};
use id_core::hash_profile::ProfileDispatch;
use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, Id};
use id_core::signed_envelope::{Envelope, EnvelopeId};

/// Local export budget, independent of the native protocol's term limits.
const MAX_INPUT: usize = 1 << 20;

fn content_id(id: ContentId) -> String {
    Id::Content(id).to_text()
}

fn envelope_id(id: EnvelopeId) -> String {
    content_id(*id.content_id())
}

fn term(value: &Term) -> Value {
    match value {
        Term::Typed { type_tag, bytes } => {
            json!({"kind": "typed", "tag": type_tag, "hex": hex_encode(bytes)})
        }
        Term::Object(ObjectRef::Content(id)) => {
            json!({"kind": "content", "id": content_id(*id)})
        }
        Term::Object(ObjectRef::Envelope(id)) => {
            json!({"kind": "envelope", "id": envelope_id(*id)})
        }
    }
}

fn project(input: impl Read) -> Result<Value> {
    let mut bytes = Vec::new();
    input
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .context("reading graph envelope")?;
    ensure!(bytes.len() <= MAX_INPUT, "graph envelope exceeds 1 MiB");
    let envelope = Envelope::decode(&bytes).context("decoding graph envelope")?;
    let opened = open(envelope, &ProfileDispatch::default()).context("verifying graph record")?;
    let body = &opened.envelope.body;
    // Preserve signed order and duplicates. An assertion is (record, array index).
    let triples: Vec<_> = opened
        .assertions()
        .map(|assertion| assertion.triple.terms().map(term))
        .collect();
    Ok(json!({
        "schema": "id.graph-export/v1",
        "record": envelope_id(opened.id),
        "graph": hex_encode(opened.record.graph.as_bytes()),
        "source_record": opened.record.source_record.map(envelope_id),
        "triples": triples,
        "domain": body.domain,
        "context": body.context,
        "signer": body.signer_id,
        "key": hex_encode(&body.key),
        "suite": body.suite,
        "subject": body.subject.map(content_id),
        "predecessor": body.predecessor.map(envelope_id),
        "payload_id": content_id(*body.payload_id.content_id()),
        "payload_length": body.payload_length,
        "signature": hex_encode(&opened.envelope.signature)
    }))
}

fn main() -> Result<()> {
    ensure!(
        std::env::args_os().len() == 1,
        "usage: id-graph-export < record.cbor > projection.json"
    );
    let projection = project(io::stdin().lock())?;
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &projection)?;
    writeln!(output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use id_core::graph::record::GraphRecord;
    use id_core::graph::term::Triple;
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::LogicalGraphId;

    #[test]
    fn test_signed_order_kinds_and_provenance() -> Result<()> {
        // Oracle: the signed record's native IDs and exact term bytes.
        let content = ContentId::new(HashProfile::RawBlake3_256, [0xab; 32]);
        let source = EnvelopeId::from_content_id(content);
        let triple = Triple::new(
            Term::Object(ObjectRef::Content(content)),
            Term::typed(u64::MAX, vec![0xff, 0]),
            Term::Object(ObjectRef::Envelope(source)),
        );
        let graph = LogicalGraphId::new([5; 32]);
        let mut record = GraphRecord::new(graph, vec![triple.clone(), triple]);
        record.source_record = Some(source);
        let signed = record.sign("test", "alice", &SigningKey::from_bytes(&[7; 32]))?;
        let mut bytes = signed.envelope.canonical_bytes()?;
        let result = project(bytes.as_slice())?;
        let id = format!("content/raw-blake3-256.{}", "ab".repeat(32));
        assert_eq!(result["record"], envelope_id(signed.id));
        assert_eq!(result["source_record"], id);
        assert_eq!(result["graph"], "05".repeat(32));
        let expected = json!([
            {"kind": "content", "id": id},
            {"kind": "typed", "tag": u64::MAX, "hex": "ff00"},
            {"kind": "envelope", "id": id}
        ]);
        assert_eq!(result["triples"], json!([expected, expected]));

        // A changed signature, trailing bytes or excess input must yield no projection.
        let mut forged = signed.envelope;
        forged.signature[0] ^= 1;
        assert!(project(forged.canonical_bytes()?.as_slice()).is_err());
        bytes.push(0);
        assert!(project(bytes.as_slice()).is_err());
        assert!(project(io::repeat(0)).is_err());
        Ok(())
    }
}


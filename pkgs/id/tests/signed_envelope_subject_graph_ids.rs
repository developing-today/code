#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
    StaticSignerDirectory,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT_A: &str = "tenant-a";
const TENANT_B: &str = "tenant-b";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_env(
    domain: &str,
    signer: &str,
    k: &SigningKey,
    tenant: &str,
    payload: Vec<u8>,
) -> Envelope {
    let body = Body {
        domain: domain.to_string(),
        context: tenant.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, k).unwrap()
}

fn ctx(principal: &str, tenant: &str) -> AdmissionContext {
    AdmissionContext::new(principal, tenant, "admission:write").unwrap()
}

#[test]
fn distinct_subject_and_graph_fields_produce_distinct_envelope_ids() {
    let alice = key(11);
    let payload = b"same-payload".to_vec();
    let pid = PayloadId::of(RAW, &payload).unwrap();

    let make = |subject: Option<ContentId>, graph: Option<LogicalGraphId>| {
        Envelope::sign(
            Body {
                domain: DOMAIN.to_string(),
                context: TENANT_A.to_string(),
                subject,
                graph,
                predecessor: None,
                signer_id: "alice".to_string(),
                key: alice.verifying_key().to_bytes(),
                suite: SUITE_ED25519.to_string(),
                payload_id: pid.clone(),
                payload_length: payload.len() as u64,
            },
            payload.clone(),
            &alice,
        )
        .unwrap()
    };

    let subj = ContentId::of_bytes(RAW, b"subj-1").unwrap();
    let graph = LogicalGraphId::new([0x67; 32]);
    let base = make(None, None);
    let with_subj = make(Some(subj), None);
    let with_graph = make(None, Some(graph));
    let with_both = make(Some(subj), Some(graph));

    let id_base = base.id(RAW).unwrap();
    let id_subj = with_subj.id(RAW).unwrap();
    let id_graph = with_graph.id(RAW).unwrap();
    let id_both = with_both.id(RAW).unwrap();

    assert_ne!(id_base, id_subj);
    assert_ne!(id_base, id_graph);
    assert_ne!(id_subj, id_graph);
    assert_ne!(id_subj, id_both);

    let decoded = Envelope::decode(&with_both.canonical_bytes().unwrap()).unwrap();
    assert_eq!(decoded.body.subject, Some(subj));
    assert_eq!(decoded.body.graph, Some(graph));
    assert_eq!(decoded.id(RAW).unwrap(), id_both);
}

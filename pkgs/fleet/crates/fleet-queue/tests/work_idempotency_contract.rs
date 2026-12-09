use fleet_queue::work::operations::idempotency::{
    IdentityBlock, Provenance, ReceiptStatus, Scope, FORWARDER_KEY_PREFIX, MAX_KEY_BYTES,
    WARNING_OPERATION_ID_SUPERSEDED,
};

#[test]
fn idempotency_constants_are_pinned() {
    assert_eq!(FORWARDER_KEY_PREFIX, "ghcmd:");
    assert_eq!(MAX_KEY_BYTES, 200);
    assert_eq!(WARNING_OPERATION_ID_SUPERSEDED, "operation_id_superseded");
}

#[test]
fn identity_block_serialization_is_deterministic() {
    let block = IdentityBlock {
        operation_id: "op-1".to_string(),
        scope: Scope {
            principal_ref: "principal:alice".to_string(),
            authority_id: "local".to_string(),
            idempotency_key: "key-1".to_string(),
        },
        request_digest: "sha256:abc".to_string(),
        kind: "start".to_string(),
        work_authority_id: "local".to_string(),
        work_id: "10192".to_string(),
        accepted_sequence: "1".to_string(),
        accepted_at: "2026-12-09T00:00:00Z".to_string(),
        provenance: Provenance {
            source_ref: "github:developing-today/code#10192".to_string(),
            source_event_ref: None,
            session_ref: Some("sess-1".to_string()),
            delivery_id: None,
        },
    };
    let bytes_a = block.to_bytes();
    let bytes_b = block.to_bytes();
    assert!(!bytes_a.is_empty());
    assert_eq!(bytes_a, bytes_b);
}

#[test]
fn receipt_status_terminal_and_transition_rules() {
    assert!(ReceiptStatus::Confirmed.is_terminal());
    assert!(ReceiptStatus::TerminalFailure.is_terminal());
    assert!(!ReceiptStatus::Pending.is_terminal());
    assert!(!ReceiptStatus::Delivering.is_terminal());

    assert!(ReceiptStatus::Pending.allows(ReceiptStatus::Delivering));
    assert!(ReceiptStatus::Delivering.allows(ReceiptStatus::Confirmed));
    assert!(!ReceiptStatus::Confirmed.allows(ReceiptStatus::Pending));

    for status in [
        ReceiptStatus::Pending,
        ReceiptStatus::Delivering,
        ReceiptStatus::RetryableFailure,
        ReceiptStatus::Confirmed,
        ReceiptStatus::Unknown,
        ReceiptStatus::Conflict,
        ReceiptStatus::TerminalFailure,
    ] {
        assert!(!status.as_str().is_empty());
    }
}

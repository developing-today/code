//! Contract tests for `id_pg` read modes, consistency, and `ReadError` mapping
//! (#5805, #13763, #15742).

use id_pg::{
    Consistency, DecodeError, Failure, Feature, ModeChoices, ReadError, ReadMode, Refusal,
    TransportError,
};

#[test]
fn mode_choices_has_no_default_and_updates_per_relation() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(ReadMode::Live.name(), "live");
    assert_eq!(ReadMode::Materialized.name(), "materialized");
    assert_eq!(Consistency::PerRequest.name(), "per_request");

    let mut choices = ModeChoices::new();
    assert_eq!(choices.mode_for("items"), Err(ReadError::ModeNotChosen));

    choices.choose("items", ReadMode::Live);
    assert_eq!(choices.mode_for("items"), Ok(ReadMode::Live));
    assert_eq!(choices.mode_for("other"), Err(ReadError::ModeNotChosen));

    choices.choose("items", ReadMode::Materialized);
    assert_eq!(choices.mode_for("items"), Ok(ReadMode::Materialized));

    let encoded = serde_json::to_string(&choices)?;
    let decoded: ModeChoices = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, choices);

    let bad_json = r#"{"modes":{"items":"live"},"extra":1}"#;
    assert!(serde_json::from_str::<ModeChoices>(bad_json).is_err());
    Ok(())
}

#[test]
fn read_error_codes_and_failure_mappings_preserve_invariants() {
    assert_eq!(ReadError::ModeNotChosen.code(), "not_available");
    assert_eq!(
        ReadError::ModeNotChosen.failure(),
        Some(Failure::Refused(Refusal::not_available()))
    );

    let wrong = ReadError::WrongMode {
        chosen: ReadMode::Live,
    };
    assert_eq!(wrong.code(), "not_available");
    assert_eq!(
        wrong.failure(),
        Some(Failure::Refused(Refusal::not_available()))
    );

    assert_eq!(ReadError::NotACollection.code(), "not_available");
    assert_eq!(ReadError::Status(401).code(), "credential_unavailable");
    assert_eq!(ReadError::Status(403).code(), "credential_unavailable");
    assert_eq!(ReadError::Status(429).code(), "rate_limited");
    assert_eq!(ReadError::Status(404).code(), "not_available");
    assert_eq!(ReadError::Status(503).code(), "adapter_unavailable");
    assert_eq!(ReadError::NonJsonBody.code(), "adapter_unavailable");
    assert_eq!(ReadError::Connection.code(), "adapter_unavailable");
    assert_eq!(ReadError::MalformedPage.code(), "adapter_unavailable");
    assert_eq!(ReadError::Deadline.code(), "timeout");

    assert_eq!(
        ReadError::MalformedPage.failure(),
        Some(Failure::NonJsonBody)
    );
    assert_eq!(ReadError::Deadline.failure(), Some(Failure::Deadline));
    assert_eq!(ReadError::Connection.failure(), Some(Failure::Connection));

    let mapping = ReadError::TypeMapping {
        column: "total".to_owned(),
        declared_type: "numeric".to_owned(),
    };
    assert_eq!(mapping.code(), "type_mapping_failed");
    assert_eq!(
        mapping.failure(),
        Some(Failure::TypeMapping {
            column: "total".to_owned(),
            declared_type: "numeric".to_owned(),
        })
    );

    assert_eq!(ReadError::SnapshotTooLarge.code(), "snapshot_too_large");
    assert_eq!(ReadError::SnapshotTooLarge.failure(), None);
}

#[test]
fn read_error_conversions_from_refusal_transport_and_decode_hold() {
    let refusal = Refusal::shape(Feature::OffsetUnsupported);
    let from_refusal = ReadError::from(refusal.clone());
    assert_eq!(from_refusal, ReadError::Refused(refusal));
    assert_eq!(from_refusal.code(), "query_shape_refused");

    assert_eq!(
        ReadError::from(TransportError::Deadline),
        ReadError::Deadline
    );
    assert_eq!(
        ReadError::from(TransportError::Connection),
        ReadError::Connection
    );

    assert_eq!(
        ReadError::from(DecodeError::NotJson),
        ReadError::NonJsonBody
    );
    assert_eq!(
        ReadError::from(DecodeError::MalformedRow),
        ReadError::MalformedPage
    );
    assert_eq!(
        ReadError::from(DecodeError::TypeMapping {
            column: "created_at".to_owned(),
            declared_type: "date".to_owned(),
        }),
        ReadError::TypeMapping {
            column: "created_at".to_owned(),
            declared_type: "date".to_owned(),
        }
    );
}

//! Cloud error-collapse, read-mode gating, and value-safety regression tests
//! for `id-pg` (Refs #5805, Refs #13762, Refs #13763).

use id_pg::{
    Audience, Consistency, ErrorCode, Failure, Feature, ModeChoices, ReadError, ReadMode, Refusal,
    RefusalCode, TransportError, Value, classify_response,
};

#[test]
fn classify_response_treats_non_json_2xx_and_non_2xx_as_failures() {
    assert_eq!(classify_response(200, true), Ok(()));
    assert_eq!(classify_response(206, true), Ok(()));
    assert_eq!(classify_response(299, true), Ok(()));

    assert_eq!(classify_response(200, false), Err(Failure::NonJsonBody));
    assert_eq!(classify_response(204, false), Err(Failure::NonJsonBody));

    for status in [100u16, 301, 307, 400, 401, 403, 404, 429, 500, 503] {
        assert_eq!(
            classify_response(status, true),
            Err(Failure::Status(status))
        );
        assert_eq!(
            classify_response(status, false),
            Err(Failure::Status(status))
        );
    }
}

#[test]
fn grantee_collapse_produces_byte_identical_not_available_bodies() {
    let pre_network = Failure::Refused(Refusal::not_available()).to_error(Audience::Grantee);
    assert_eq!(pre_network.code(), ErrorCode::NotAvailable);
    assert!(!pre_network.has_detail());
    assert_eq!(pre_network.body(), r#"{"code":"not_available"}"#);

    for status in [400u16, 401, 403, 404, 406, 422] {
        let failure = Failure::Status(status);
        assert!(failure.collapses_for_grantee());

        let grantee_err = failure.to_error(Audience::Grantee);
        assert_eq!(grantee_err.code(), ErrorCode::NotAvailable);
        assert!(!grantee_err.has_detail());
        assert_eq!(grantee_err.body(), pre_network.body());

        let owner_err = failure.to_error(Audience::Owner);
        assert!(owner_err.has_detail());
        if status == 401 || status == 403 {
            assert_eq!(owner_err.code(), ErrorCode::CredentialUnavailable);
        } else {
            assert_eq!(owner_err.code(), ErrorCode::NotAvailable);
        }
    }
}

#[test]
fn retryability_load_classification_and_audience_labels_stay_consistent() {
    assert!(Audience::Owner.is_owner());
    assert!(!Audience::Owner.is_grantee());
    assert_eq!(Audience::Owner.as_str(), "owner");

    assert!(Audience::Grantee.is_grantee());
    assert!(!Audience::Grantee.is_owner());
    assert_eq!(Audience::Grantee.as_str(), "grantee");

    for failure in [
        Failure::Status(429),
        Failure::Status(500),
        Failure::Status(503),
        Failure::Deadline,
        Failure::Connection,
        Failure::CapacityLimit,
    ] {
        assert!(failure.is_network_or_load());
        assert!(!failure.collapses_for_grantee());
        let grantee_err = failure.to_error(Audience::Grantee);
        assert!(grantee_err.code().is_retryable());
        assert!(!grantee_err.code().is_client_error());
        assert!(!grantee_err.has_detail());
        assert!(failure.to_error(Audience::Owner).has_detail());
    }

    let type_err = Failure::TypeMapping {
        column: "amount\n\"raw\"".to_owned(),
        declared_type: "numeric".to_owned(),
    }
    .to_error(Audience::Grantee);
    assert_eq!(type_err.code(), ErrorCode::TypeMappingFailed);
    assert!(!type_err.code().is_retryable());
    assert!(!type_err.code().is_client_error());
    assert_eq!(
        type_err.body(),
        r#"{"code":"type_mapping_failed","column":"amount\n\"raw\"","type":"numeric"}"#
    );
    assert_eq!(format!("{type_err}"), type_err.body());
}

#[test]
fn mode_choices_and_read_error_mapping_enforce_explicit_opt_in() {
    let mut choices = ModeChoices::new();
    assert_eq!(choices.mode_for("orders"), Err(ReadError::ModeNotChosen));

    choices.choose("orders", ReadMode::Live);
    assert_eq!(choices.mode_for("orders"), Ok(ReadMode::Live));
    assert_eq!(ReadMode::Live.name(), "live");

    choices.choose("orders", ReadMode::Materialized);
    assert_eq!(choices.mode_for("orders"), Ok(ReadMode::Materialized));
    assert_eq!(ReadMode::Materialized.name(), "materialized");
    assert_eq!(Consistency::PerRequest.name(), "per_request");

    assert_eq!(ReadError::ModeNotChosen.code(), "not_available");
    assert_eq!(
        ReadError::ModeNotChosen.failure(),
        Some(Failure::Refused(Refusal::not_available()))
    );
    assert_eq!(
        ReadError::WrongMode {
            chosen: ReadMode::Live
        }
        .failure(),
        Some(Failure::Refused(Refusal::not_available()))
    );
    assert_eq!(ReadError::SnapshotTooLarge.code(), "snapshot_too_large");
    assert_eq!(ReadError::SnapshotTooLarge.failure(), None);

    let deadline_err: ReadError = TransportError::Deadline.into();
    assert_eq!(deadline_err.code(), "timeout");
    assert_eq!(deadline_err.failure(), Some(Failure::Deadline));

    let conn_err: ReadError = TransportError::Connection.into();
    assert_eq!(conn_err.code(), "adapter_unavailable");
    assert_eq!(conn_err.failure(), Some(Failure::Connection));

    let refused_err: ReadError = Refusal::shape(Feature::OffsetUnsupported).into();
    assert_eq!(refused_err.code(), RefusalCode::QueryShapeRefused.name());
    assert_eq!(
        refused_err.failure(),
        Some(Failure::Refused(Refusal::shape(Feature::OffsetUnsupported)))
    );
}

#[test]
fn value_predicates_distinguish_finite_scalars_null_and_lists() {
    assert!(Value::Null.is_null());
    assert!(!Value::Null.is_scalar());
    assert!(!Value::Null.is_finite_scalar());
    assert_eq!(Value::Null.kind_name(), "null");
    assert_eq!(Value::Null.list_len(), None);

    let finite = Value::Float(3.5_f64);
    assert!(finite.is_scalar());
    assert!(finite.is_finite_scalar());
    assert_eq!(finite.kind_name(), "float");

    for non_finite in [
        Value::Float(f64::NAN),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NEG_INFINITY),
    ] {
        assert!(non_finite.is_scalar());
        assert!(!non_finite.is_finite_scalar());
    }

    let list = Value::List(vec![
        Value::Int(1),
        Value::Bool(true),
        Value::Text("ok".to_owned()),
    ]);
    assert!(list.is_list());
    assert!(!list.is_scalar());
    assert!(!list.is_finite_scalar());
    assert_eq!(list.kind_name(), "list");
    assert_eq!(list.list_len(), Some(3));
}

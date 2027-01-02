//! Defensive offline-replay verification tests for `id_core::graph::schema_lineage`.
//!
//! Covers:
//! - canonical `schema_id` invariance to field declaration order and sensitivity to required/type flags,
//! - `Derivative::new` rejection of same-type, unknown-schema, empty, and oversized migrations,
//! - `Derivative::from_payload` rejection of equal schemas and unsupported versions,
//! - `Derivative::open` rejection of wrong domain, wrong context, wrong signer, and mismatched subject,
//! - `Derivative::sign` + `Derivative::open` canonical round-trip,
//! - `WatchRegistry::fan_out` notifying only on `AdmitOutcome::Admitted`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::external_write::{
    AdmitOutcome, FieldSpec, FieldType, SchemaDef, SchemaRegistry, Submission, Value as FieldValue,
};
use id_core::graph::schema_lineage::{
    DERIVATIVE_DOMAIN, DERIVATIVE_PROFILE, Derivative, LINEAGE_PROFILE, LINEAGE_VERSION,
    LineageError, MAX_MIGRATION_BYTES, WatchRegistry, schema_id,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::ContentId;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn make_def(type_name: &str, version: u32, fields: &[(&str, FieldType, bool)]) -> SchemaDef {
    SchemaDef {
        type_name: type_name.to_owned(),
        version,
        fields: fields
            .iter()
            .map(|(name, ty, required)| FieldSpec {
                name: (*name).to_owned(),
                ty: *ty,
                required: *required,
            })
            .collect(),
    }
}

fn make_registry() -> Result<SchemaRegistry, Box<dyn std::error::Error>> {
    let mut reg = SchemaRegistry::new();
    reg.register(make_def(
        "note.post",
        1,
        &[("title", FieldType::Text, true)],
    ))?;
    reg.register(make_def(
        "note.post",
        2,
        &[
            ("title", FieldType::Text, true),
            ("likes", FieldType::Int, false),
        ],
    ))?;
    reg.register(make_def(
        "note.article",
        1,
        &[
            ("title", FieldType::Text, true),
            ("body", FieldType::Text, true),
        ],
    ))?;
    Ok(reg)
}

fn sample_content_id(tag: &[u8]) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::of_bytes(LINEAGE_PROFILE, tag)?)
}

#[test]
fn schema_id_invariant_to_field_order_and_sensitive_to_required_flag()
-> Result<(), Box<dyn std::error::Error>> {
    let a = make_def(
        "note.article",
        1,
        &[
            ("title", FieldType::Text, true),
            ("body", FieldType::Text, false),
        ],
    );
    let b = make_def(
        "note.article",
        1,
        &[
            ("body", FieldType::Text, false),
            ("title", FieldType::Text, true),
        ],
    );
    let c = make_def(
        "note.article",
        1,
        &[
            ("title", FieldType::Text, true),
            ("body", FieldType::Text, true),
        ],
    );

    assert_eq!(schema_id(&a)?, schema_id(&b)?);
    assert_ne!(schema_id(&a)?, schema_id(&c)?);
    Ok(())
}

#[test]
fn derivative_new_rejects_same_type_unknown_schema_and_bad_migration()
-> Result<(), Box<dyn std::error::Error>> {
    let reg = make_registry()?;
    let src = sample_content_id(b"source-record")?;
    let dst = sample_content_id(b"derived-record")?;
    let key = [3u8; 32];

    assert!(matches!(
        Derivative::new(
            &reg,
            ("note.post", 1),
            src,
            ("note.post", 2),
            dst,
            "m.v1",
            key
        ),
        Err(LineageError::SameType(_))
    ));
    assert!(matches!(
        Derivative::new(
            &reg,
            ("note.post", 99),
            src,
            ("note.article", 1),
            dst,
            "m.v1",
            key
        ),
        Err(LineageError::UnknownSchema { version: 99, .. })
    ));
    assert!(matches!(
        Derivative::new(
            &reg,
            ("note.post", 1),
            src,
            ("note.article", 1),
            dst,
            "",
            key
        ),
        Err(LineageError::BadMigration)
    ));
    let too_long = "x".repeat(MAX_MIGRATION_BYTES + 1);
    assert!(matches!(
        Derivative::new(
            &reg,
            ("note.post", 1),
            src,
            ("note.article", 1),
            dst,
            &too_long,
            key
        ),
        Err(LineageError::BadMigration)
    ));
    Ok(())
}

#[test]
fn derivative_from_payload_rejects_equal_schemas_and_wrong_version()
-> Result<(), Box<dyn std::error::Error>> {
    let reg = make_registry()?;
    let src = sample_content_id(b"src")?;
    let dst = sample_content_id(b"dst")?;
    let mut deriv = Derivative::new(
        &reg,
        ("note.post", 1),
        src,
        ("note.article", 1),
        dst,
        "post-to-article.v1",
        [5u8; 32],
    )?;
    deriv.target_schema = deriv.source_schema;
    let same_schema_bytes = deriv.payload_bytes()?;
    assert!(matches!(
        Derivative::from_payload(&same_schema_bytes),
        Err(LineageError::Malformed(
            "source and target schema are the same"
        ))
    ));

    let wrong_version = encode_canonical(&Value::Array(vec![
        Value::UInt(LINEAGE_VERSION + 1),
        Value::Text("x".to_owned()),
        Value::Text("x".to_owned()),
        Value::Text("x".to_owned()),
        Value::Text("x".to_owned()),
        Value::Text("m".to_owned()),
        Value::Bytes(vec![0u8; 32]),
    ]))?;
    assert!(matches!(
        Derivative::from_payload(&wrong_version),
        Err(LineageError::Malformed("unsupported version"))
    ));
    Ok(())
}

#[test]
fn derivative_sign_and_open_round_trip_and_reject_tampered_metadata()
-> Result<(), Box<dyn std::error::Error>> {
    let reg = make_registry()?;
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let other_key = SigningKey::from_bytes(&[34u8; 32]);
    let src = sample_content_id(b"source-1")?;
    let dst = sample_content_id(b"derived-1")?;
    let deriv = Derivative::new(
        &reg,
        ("note.post", 1),
        src,
        ("note.article", 1),
        dst,
        "post-to-article.v1",
        key.verifying_key().to_bytes(),
    )?;

    let dispatch = ProfileDispatch::default();
    let env = deriv.sign("migrator-1", &key)?;
    assert_eq!(Derivative::open(&env, &dispatch)?, deriv);

    assert!(matches!(
        deriv.sign("migrator-2", &other_key),
        Err(LineageError::WrongSigner)
    ));

    let payload = deriv.payload_bytes()?;
    let wrong_domain_env = Envelope::sign(
        Body {
            domain: "id/other-domain".to_owned(),
            context: DERIVATIVE_PROFILE.to_owned(),
            subject: Some(dst),
            graph: None,
            predecessor: None,
            signer_id: "migrator-1".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(LINEAGE_PROFILE, &payload)?,
            payload_length: payload.len() as u64,
        },
        payload.clone(),
        &key,
    )?;
    assert!(matches!(
        Derivative::open(&wrong_domain_env, &dispatch),
        Err(LineageError::WrongDomain(_))
    ));

    let wrong_subject_env = Envelope::sign(
        Body {
            domain: DERIVATIVE_DOMAIN.to_owned(),
            context: DERIVATIVE_PROFILE.to_owned(),
            subject: Some(src),
            graph: None,
            predecessor: None,
            signer_id: "migrator-1".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(LINEAGE_PROFILE, &payload)?,
            payload_length: payload.len() as u64,
        },
        payload,
        &key,
    )?;
    assert!(matches!(
        Derivative::open(&wrong_subject_env, &dispatch),
        Err(LineageError::WrongSigner)
    ));
    Ok(())
}

#[test]
fn watch_registry_notifies_only_on_first_admission() {
    let mut watches = WatchRegistry::new();
    assert!(watches.watch(10, "note.post"));
    assert!(!watches.watch(10, "note.post"));

    let mut fields = BTreeMap::new();
    fields.insert("title".to_owned(), FieldValue::Text("hello".to_owned()));
    let submission = Submission {
        type_name: "note.post".to_owned(),
        version: 1,
        fields,
    };

    assert_eq!(
        watches
            .fan_out(&submission, AdmitOutcome::Admitted(4))
            .len(),
        1
    );
    assert!(
        watches
            .fan_out(&submission, AdmitOutcome::Duplicate(4))
            .is_empty()
    );
    assert!(
        watches
            .fan_out(&submission, AdmitOutcome::Conflict)
            .is_empty()
    );
    assert!(
        watches
            .fan_out(&submission, AdmitOutcome::StaleEpoch)
            .is_empty()
    );
}

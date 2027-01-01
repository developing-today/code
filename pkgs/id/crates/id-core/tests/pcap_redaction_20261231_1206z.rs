//! Integration tests for `id_core::pcap_redaction` (Refs #22910).

use std::error::Error;

use id_core::pcap_redaction::{
    BoundaryInput, CaptureWriter, CapturedField, FieldSalt, PHASE_RECEIPT_PAYLOAD_TYPE,
    REDACT_DOMAIN, RedactionSentinel, ReplayGap, ReplayProfile, SALT_LEN, SecretInput, pae,
    phase_receipt_signing_bytes,
};

#[test]
fn secret_input_and_field_salt_redact_debug_and_track_lengths() {
    let empty = SecretInput::new(Vec::new());
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(empty.expose().is_empty());
    assert_eq!(format!("{empty:?}"), "SecretInput(<0 bytes redacted>)");

    let secret = SecretInput::new(b"top-secret-token-value".to_vec());
    assert!(!secret.is_empty());
    assert_eq!(secret.len(), 22);
    assert_eq!(secret.expose(), b"top-secret-token-value");
    let secret_dbg = format!("{secret:?}");
    assert_eq!(secret_dbg, "SecretInput(<22 bytes redacted>)");
    assert!(!secret_dbg.contains("top-secret"));

    let fixed_bytes = [0x5Au8; SALT_LEN];
    let salt = FieldSalt::from_bytes(fixed_bytes);
    assert_eq!(salt.as_bytes(), &fixed_bytes);
    assert_eq!(format!("{salt:?}"), "FieldSalt(<redacted>)");

    let rand_salt_a = FieldSalt::random();
    let rand_salt_b = FieldSalt::random();
    assert_eq!(rand_salt_a.as_bytes().len(), SALT_LEN);
    assert_ne!(rand_salt_a.as_bytes(), rand_salt_b.as_bytes());
    assert_eq!(format!("{rand_salt_a:?}"), "FieldSalt(<redacted>)");
}

#[test]
fn redaction_sentinel_commit_and_open_enforce_salt_and_plaintext_binding() {
    let secret = SecretInput::new(b"bearer-xyz-999".to_vec());
    let salt_a = FieldSalt::from_bytes([0x11u8; SALT_LEN]);
    let salt_b = FieldSalt::from_bytes([0x22u8; SALT_LEN]);

    let sentinel_a = RedactionSentinel::commit(&secret, &salt_a);
    let sentinel_a_repeat = RedactionSentinel::commit(&secret, &salt_a);
    let sentinel_b = RedactionSentinel::commit(&secret, &salt_b);

    assert_eq!(sentinel_a.commitment(), sentinel_a_repeat.commitment());
    assert_ne!(sentinel_a.commitment(), sentinel_b.commitment());
    assert_eq!(sentinel_a.byte_len(), 14);
    assert_eq!(sentinel_b.byte_len(), 14);

    assert!(sentinel_a.opens_to(&salt_a, b"bearer-xyz-999"));
    assert!(!sentinel_a.opens_to(&salt_b, b"bearer-xyz-999"));
    assert!(!sentinel_a.opens_to(&salt_a, b"bearer-xyz-998"));
    assert!(!sentinel_a.opens_to(&salt_a, b"bearer-xyz-99"));
    assert!(!sentinel_a.opens_to(&salt_a, b""));
}

#[test]
fn redaction_sentinel_json_wire_roundtrip_and_strict_deserialization() -> Result<(), Box<dyn Error>>
{
    let secret = SecretInput::new(b"session-cookie=abc123".to_vec());
    let salt = FieldSalt::from_bytes([0xA5u8; SALT_LEN]);
    let sentinel = RedactionSentinel::commit(&secret, &salt);

    let encoded = serde_json::to_string(&sentinel)?;
    let value: serde_json::Value = serde_json::from_str(&encoded)?;
    assert_eq!(value.get("redacted"), Some(&serde_json::Value::Bool(true)));
    assert_eq!(value.get("byte_len"), Some(&serde_json::json!(21)));
    let hex = value
        .get("commitment")
        .and_then(serde_json::Value::as_str)
        .ok_or("missing commitment string")?;
    assert_eq!(hex.len(), 64);
    assert!(
        hex.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );

    let decoded: RedactionSentinel = serde_json::from_str(&encoded)?;
    assert_eq!(decoded.commitment(), sentinel.commitment());
    assert_eq!(decoded.byte_len(), sentinel.byte_len());
    assert!(decoded.opens_to(&salt, b"session-cookie=abc123"));

    let not_redacted = format!(r#"{{"redacted":false,"commitment":"{hex}","byte_len":21}}"#);
    assert!(serde_json::from_str::<RedactionSentinel>(&not_redacted).is_err());

    let extra_field =
        format!(r#"{{"redacted":true,"commitment":"{hex}","byte_len":21,"extra":1}}"#);
    assert!(serde_json::from_str::<RedactionSentinel>(&extra_field).is_err());

    let short_hex = r#"{"redacted":true,"commitment":"abcd","byte_len":21}"#;
    assert!(serde_json::from_str::<RedactionSentinel>(short_hex).is_err());

    let bad_hex = format!(
        r#"{{"redacted":true,"commitment":"{}","byte_len":21}}"#,
        "z".repeat(64)
    );
    assert!(serde_json::from_str::<RedactionSentinel>(&bad_hex).is_err());

    Ok(())
}

#[test]
fn capture_writer_preserves_order_and_aligns_owner_openings_to_redacted_indices()
-> Result<(), Box<dyn Error>> {
    let mut writer = CaptureWriter::new();
    writer.capture(BoundaryInput::Public(b"GET /health".to_vec()));
    writer.capture(BoundaryInput::Secret(SecretInput::new(
        b"api-key-alpha".to_vec(),
    )));
    writer.capture(BoundaryInput::Public(b"HTTP/1.1 200 OK".to_vec()));
    writer.capture(BoundaryInput::Secret(SecretInput::new(
        b"api-key-beta-2".to_vec(),
    )));

    let (fields, openings) = writer.finish();
    assert_eq!(fields.len(), 4);
    assert_eq!(openings.len(), 2);

    match fields.first() {
        Some(CapturedField::Public(bytes)) => assert_eq!(bytes, b"GET /health"),
        _ => return Err(String::from("expected public field at index 0").into()),
    }
    match fields.get(2) {
        Some(CapturedField::Public(bytes)) => assert_eq!(bytes, b"HTTP/1.1 200 OK"),
        _ => return Err(String::from("expected public field at index 2").into()),
    }

    let first_opening = openings.first().ok_or("missing first opening")?;
    assert_eq!(first_opening.field, 1);
    match fields.get(first_opening.field) {
        Some(CapturedField::Redacted(sentinel)) => {
            assert_eq!(sentinel.byte_len(), 13);
            assert!(sentinel.opens_to(&first_opening.salt, b"api-key-alpha"));
            assert!(!sentinel.opens_to(&first_opening.salt, b"api-key-beta-2"));
        }
        _ => return Err(String::from("expected redacted field at index 1").into()),
    }

    let second_opening = openings.get(1).ok_or("missing second opening")?;
    assert_eq!(second_opening.field, 3);
    match fields.get(second_opening.field) {
        Some(CapturedField::Redacted(sentinel)) => {
            assert_eq!(sentinel.byte_len(), 14);
            assert!(sentinel.opens_to(&second_opening.salt, b"api-key-beta-2"));
            assert!(!sentinel.opens_to(&second_opening.salt, b"api-key-alpha"));
        }
        _ => return Err(String::from("expected redacted field at index 3").into()),
    }

    Ok(())
}

#[test]
fn pae_and_phase_receipt_signing_bytes_enforce_unambiguous_framing() {
    assert_eq!(REDACT_DOMAIN, b"id-pcap-redact-v1");
    assert_eq!(
        PHASE_RECEIPT_PAYLOAD_TYPE,
        "application/vnd.id.pcap-receipt.v1+cbor"
    );

    let framed = pae("text/plain", b"hello");
    assert_eq!(framed, b"DSSEv1 10 text/plain 5 hello");

    assert_ne!(pae("a b", b"c"), pae("a", b"b c"));

    let receipt = b"\xa1\x62ok\xf5";
    assert_eq!(
        phase_receipt_signing_bytes(receipt),
        pae(PHASE_RECEIPT_PAYLOAD_TYPE, receipt)
    );
}

#[test]
fn replay_profile_gaps_and_replay_comparison_detect_drift() -> Result<(), Box<dyn Error>> {
    let strict = ReplayProfile {
        nan_canonicalization: true,
        fuel_ceiling: Some(1_000_000),
        source_date_epoch: Some(1_735_603_200),
    };
    assert!(strict.gaps().is_empty());
    assert!(strict.replay_gaps(&strict).is_empty());

    let unpinned = ReplayProfile {
        nan_canonicalization: false,
        fuel_ceiling: None,
        source_date_epoch: None,
    };
    let unpinned_gaps = unpinned.gaps();
    assert!(unpinned_gaps.contains(&ReplayGap::NanNotCanonicalized));
    assert!(unpinned_gaps.contains(&ReplayGap::NoFuelCeiling));
    assert!(unpinned_gaps.contains(&ReplayGap::SourceDateEpochUnpinned));

    let drifted_replay = ReplayProfile {
        nan_canonicalization: true,
        fuel_ceiling: Some(2_000_000),
        source_date_epoch: Some(1_735_689_600),
    };
    let drift_gaps = strict.replay_gaps(&drifted_replay);
    assert!(drift_gaps.contains(&ReplayGap::FuelCeilingMismatch {
        original: 1_000_000,
        replay: 2_000_000,
    }));
    assert!(drift_gaps.contains(&ReplayGap::SourceDateEpochMismatch {
        original: 1_735_603_200,
        replay: 1_735_689_600,
    }));

    let roundtrip: ReplayProfile = serde_json::from_str(&serde_json::to_string(&strict)?)?;
    assert_eq!(roundtrip, strict);

    let unknown_field =
        r#"{"nan_canonicalization":true,"fuel_ceiling":10,"source_date_epoch":1,"bogus":true}"#;
    assert!(serde_json::from_str::<ReplayProfile>(unknown_field).is_err());

    Ok(())
}

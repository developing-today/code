//! Integration tests for id-pcap archive constants, CID validation, and error codes (Refs #21453).

use std::error::Error;

use id_pcap::{
    Cid, HASH_PROFILE, MAX_BLOB_BYTES, MAX_MANIFEST_BYTES, MAX_PHASES_CEILING, MAX_RECEIPTS_BYTES,
    MAX_RECORD_BYTES, PCAP_MAGIC, PHASE_OBJECT_KIND, PcapError, RedactionMode, SCHEMA,
};

#[test]
fn pcap_spec_constants_and_redaction_modes_are_stable() {
    assert_eq!(PCAP_MAGIC, b"developing-today/id-phase-capture/v1\n");
    assert_eq!(SCHEMA, "id-pcap-v1");
    assert_eq!(HASH_PROFILE, "blake3-v1");
    assert_eq!(PHASE_OBJECT_KIND, "id.pcap.phase.v1");
    assert_eq!(MAX_PHASES_CEILING, 1024);
    assert_eq!(MAX_BLOB_BYTES, 1 << 31);
    assert_eq!(MAX_MANIFEST_BYTES, 1 << 20);
    assert_eq!(MAX_RECORD_BYTES, 16 << 20);
    assert_eq!(MAX_RECEIPTS_BYTES, 16 << 20);

    assert_eq!(
        RedactionMode::PublicReplayable.as_str(),
        "public_replayable"
    );
    assert_eq!(
        RedactionMode::ScopedReplayable.as_str(),
        "scoped_replayable"
    );
}

#[test]
fn cid_digest_round_trip_and_strict_hex_validation() -> Result<(), Box<dyn Error>> {
    let mut digest = [0u8; 32];
    for (idx, slot) in digest.iter_mut().enumerate() {
        *slot = (idx as u8).wrapping_mul(7).wrapping_add(3);
    }

    let cid = Cid::from_digest(&digest);
    assert_eq!(cid.as_str().len(), 71);
    assert!(cid.as_str().starts_with("blake3:"));
    assert_eq!(cid.to_string(), cid.as_str());

    let parsed = Cid::parse(cid.as_str())?;
    assert_eq!(parsed, cid);
    assert_eq!(parsed.digest()?, digest);

    let uppercase = format!("blake3:{}", "AA".repeat(32));
    let invalid_inputs = [
        "",
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "blake3:abcd",
        uppercase.as_str(),
        "blake3:zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
    ];
    for bad in invalid_inputs {
        let err = match Cid::parse(bad) {
            Ok(_) => return Err(format!("expected invalid CID to fail: {bad}").into()),
            Err(err) => err,
        };
        assert_eq!(err.code(), "invalid_cid");
    }
    Ok(())
}

#[test]
fn pcap_error_codes_cover_structural_and_limit_failures() {
    assert_eq!(PcapError::BadMagic.code(), "bad_magic");
    assert_eq!(PcapError::TrailingBytes.code(), "trailing_bytes");
    assert_eq!(PcapError::BlobsNotSorted.code(), "blobs_not_sorted");
    assert_eq!(PcapError::Truncated("manifest").code(), "truncated");
    assert_eq!(
        PcapError::LimitExceeded("phases".to_owned()).code(),
        "limit_exceeded"
    );
    assert_eq!(
        PcapError::UnsupportedSchema("v2".to_owned()).code(),
        "unsupported_schema"
    );
    assert_eq!(PcapError::Duplicate("slot".to_owned()).code(), "duplicate");
}

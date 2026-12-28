//! ID-PCAP-v1 schema/limit constants, CID round-trip validation, deterministic
//! BLAKE3 commitment derivation, and fail-closed archive reader-guard tests for
//! `id-pcap` (Refs #21453, #25105).

use std::error::Error;

use id_pcap::{
    Cid, HASH_PROFILE, MAX_BLOB_BYTES, MAX_MANIFEST_BYTES, MAX_PHASES_CEILING, MAX_RECEIPTS_BYTES,
    MAX_RECORD_BYTES, Outcome, PCAP_MAGIC, PHASE_OBJECT_KIND, RedactionMode, SCHEMA, Visibility,
    blob_cid, derive_run_id, genesis_anchor_cid, provenance_digest, read_archive,
};

#[test]
fn pcap_constants_enum_tokens_and_cid_round_trip() -> Result<(), Box<dyn Error>> {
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
    assert!(!RedactionMode::PublicReplayable.is_scoped());
    assert_eq!(
        RedactionMode::ScopedReplayable.as_str(),
        "scoped_replayable"
    );
    assert!(RedactionMode::ScopedReplayable.is_scoped());

    assert_eq!(Visibility::Public.as_str(), "public");
    assert!(Visibility::Public.is_public());
    assert_eq!(Visibility::Scoped.as_str(), "scoped");
    assert!(!Visibility::Scoped.is_public());

    assert_eq!(Outcome::Ok.as_str(), "ok");
    assert!(Outcome::Ok.is_ok());

    let raw_digest = [0xAB_u8; 32];
    let cid = Cid::from_digest(&raw_digest);
    let parsed = Cid::parse(cid.as_str())?;
    assert_eq!(parsed, cid);
    assert_eq!(parsed.digest()?, raw_digest);

    let bad = Cid::parse("not-a-valid-cid");
    assert!(bad.is_err());
    Ok(())
}

#[test]
fn deterministic_commitments_and_fail_closed_archive_reader_guards() {
    let manifest_cid_a = blob_cid(b"pipeline-manifest-v1");
    let manifest_cid_b = blob_cid(b"pipeline-manifest-v2");
    assert_eq!(manifest_cid_a, blob_cid(b"pipeline-manifest-v1"));
    assert_ne!(manifest_cid_a, manifest_cid_b);

    let pubkey = [7u8; 32];
    let run_1 = derive_run_id(&manifest_cid_a, 100, &pubkey);
    let run_1_repeat = derive_run_id(&manifest_cid_a, 100, &pubkey);
    let run_2 = derive_run_id(&manifest_cid_a, 101, &pubkey);
    assert_eq!(run_1, run_1_repeat);
    assert_ne!(run_1, run_2);

    let genesis_1 = genesis_anchor_cid(&run_1);
    let genesis_2 = genesis_anchor_cid(&run_2);
    assert_eq!(genesis_1, genesis_anchor_cid(&run_1));
    assert_ne!(genesis_1, genesis_2);
    assert_ne!(genesis_1, run_1);

    let prov_a = provenance_digest(br#"{"env":"prod","region":"us-central"}"#);
    let prov_b = provenance_digest(br#"{"env":"staging","region":"us-central"}"#);
    assert_ne!(prov_a, prov_b);

    // Reader must fail closed on empty, invalid magic, or truncated payloads.
    let empty_err = read_archive(&[]);
    assert!(empty_err.is_err());
    if let Err(err) = empty_err {
        assert!(!err.code().is_empty());
    }

    let bad_magic_err = read_archive(b"wrong-magic\n");
    assert!(bad_magic_err.is_err());

    let truncated_err = read_archive(PCAP_MAGIC);
    assert!(truncated_err.is_err());
}

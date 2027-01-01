//! Integration tests for `id-pcap` BLAKE3 CID validation, error codes,
//! domain-separated commitments, and canonical JSON ordering (`Refs #21453`).

use std::collections::BTreeMap;
use std::error::Error;

use id_pcap::{
    Cid, DepEntry, InputSlot, OutputEntry, PcapError, RedactionMode, Visibility, blob_cid,
    canonical_json_bytes, compute_dep_closure_cid, compute_input_bundle_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest,
};

#[test]
fn cid_roundtrip_and_strict_hex_validation() -> Result<(), Box<dyn Error>> {
    let raw = [0xab_u8; 32];
    let cid = Cid::from_digest(&raw);
    assert_eq!(cid.as_str().len(), 71);
    assert!(cid.as_str().starts_with("blake3:"));
    assert_eq!(cid.digest()?, raw);

    let parsed = Cid::parse(cid.as_str())?;
    assert_eq!(parsed, cid);

    // Reject wrong prefix, uppercase hex, short hex, and trailing whitespace.
    let uppercase = format!("blake3:{}", "AB".repeat(32));
    assert!(matches!(
        Cid::parse(&uppercase),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse(&format!("sha256:{}", "ab".repeat(32))),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse(&format!("blake3:{}", "ab".repeat(31))),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse(&format!("{} ", cid.as_str())),
        Err(PcapError::InvalidCid(_))
    ));
    Ok(())
}

#[test]
fn error_codes_and_redaction_wire_names_are_stable() {
    let sample_cid = blob_cid(b"sample");
    assert_eq!(PcapError::BadMagic.code(), "bad_magic");
    assert_eq!(PcapError::TrailingBytes.code(), "trailing_bytes");
    assert_eq!(PcapError::BlobsNotSorted.code(), "blobs_not_sorted");
    assert_eq!(PcapError::Truncated("header").code(), "truncated");
    assert_eq!(
        PcapError::InvalidCid(String::from("bad")).code(),
        "invalid_cid"
    );
    assert_eq!(
        PcapError::MalformedJson(String::from("eof")).code(),
        "malformed_json"
    );
    assert_eq!(
        PcapError::LimitExceeded(String::from("phases")).code(),
        "limit_exceeded"
    );
    assert_eq!(
        PcapError::UnsupportedSchema(String::from("v0")).code(),
        "unsupported_schema"
    );
    assert_eq!(
        PcapError::BlobDigestMismatch(sample_cid.clone()).code(),
        "blob_digest_mismatch"
    );
    assert_eq!(
        PcapError::MissingBlob(sample_cid.clone()).code(),
        "missing_blob"
    );
    assert_eq!(
        PcapError::UnreferencedBlob(sample_cid.clone()).code(),
        "unreferenced_blob"
    );
    assert_eq!(
        PcapError::ChainBroken {
            phase: 0,
            detail: String::from("anchor"),
        }
        .code(),
        "chain_broken"
    );
    assert_eq!(
        PcapError::CommitmentMismatch {
            what: "input_bundle_cid",
            recorded: sample_cid.clone(),
            recomputed: sample_cid,
        }
        .code(),
        "commitment_mismatch"
    );
    assert_eq!(
        PcapError::Duplicate(String::from("slot")).code(),
        "duplicate"
    );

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
fn domain_separated_run_id_genesis_and_provenance_digests() {
    let manifest_cid = blob_cid(b"pipeline-manifest-v1");
    let pubkey_a = [0x11_u8; 32];
    let pubkey_b = [0x22_u8; 32];

    let run_a1 = derive_run_id(&manifest_cid, 100, &pubkey_a);
    let run_a2 = derive_run_id(&manifest_cid, 101, &pubkey_a);
    let run_b1 = derive_run_id(&manifest_cid, 100, &pubkey_b);

    assert_ne!(run_a1, run_a2);
    assert_ne!(run_a1, run_b1);
    assert_ne!(run_a1, manifest_cid);

    let genesis = genesis_anchor_cid(&run_a1);
    assert_ne!(genesis, run_a1);
    assert_eq!(genesis, genesis_anchor_cid(&run_a1));

    let payload = br#"{"source":"cloud-gatherer"}"#;
    let prov = provenance_digest(payload);
    let raw_blob = blob_cid(payload);
    assert_ne!(prov, raw_blob);
}

#[test]
fn bundle_commitments_are_order_invariant_and_reject_duplicates() -> Result<(), Box<dyn Error>> {
    let slot_a = InputSlot {
        slot_name: String::from("alpha"),
        content_type: String::from("application/json"),
        visibility: Visibility::Public,
        blob_cid: blob_cid(b"alpha-bytes"),
        byte_len: 11,
        provenance_digest: provenance_digest(br#"{"slot":"alpha"}"#),
        plaintext_commitment: None,
    };
    let slot_b = InputSlot {
        slot_name: String::from("beta"),
        content_type: String::from("application/octet-stream"),
        visibility: Visibility::Scoped,
        blob_cid: blob_cid(b"beta-ciphertext"),
        byte_len: 15,
        provenance_digest: provenance_digest(br#"{"slot":"beta"}"#),
        plaintext_commitment: Some(blob_cid(b"beta-plaintext")),
    };

    let cid_ab = compute_input_bundle_cid(&[slot_a.clone(), slot_b.clone()])?;
    let cid_ba = compute_input_bundle_cid(&[slot_b, slot_a.clone()])?;
    assert_eq!(cid_ab, cid_ba);

    let dup_input = compute_input_bundle_cid(&[slot_a.clone(), slot_a]);
    assert!(matches!(dup_input, Err(PcapError::Duplicate(_))));

    let dep_x = DepEntry {
        dep_slot: String::from("dep_x"),
        dep_cid: blob_cid(b"x"),
    };
    let dep_y = DepEntry {
        dep_slot: String::from("dep_y"),
        dep_cid: blob_cid(b"y"),
    };
    assert_eq!(
        compute_dep_closure_cid(&[dep_x.clone(), dep_y.clone()])?,
        compute_dep_closure_cid(&[dep_y, dep_x.clone()])?
    );
    assert!(matches!(
        compute_dep_closure_cid(&[dep_x.clone(), dep_x]),
        Err(PcapError::Duplicate(_))
    ));

    let out_1 = OutputEntry {
        out_slot: String::from("out_1"),
        content_type: String::from("text/plain"),
        blob_cid: blob_cid(b"one"),
        byte_len: 3,
    };
    let out_2 = OutputEntry {
        out_slot: String::from("out_2"),
        content_type: String::from("text/plain"),
        blob_cid: blob_cid(b"two"),
        byte_len: 3,
    };
    let records_cid = blob_cid(b"records");
    let plan_cid = blob_cid(b"plan");
    assert_eq!(
        compute_output_bundle_cid(&[out_1.clone(), out_2.clone()], &records_cid, &plan_cid)?,
        compute_output_bundle_cid(&[out_2, out_1.clone()], &records_cid, &plan_cid)?
    );
    assert!(matches!(
        compute_output_bundle_cid(&[out_1.clone(), out_1], &records_cid, &plan_cid),
        Err(PcapError::Duplicate(_))
    ));
    Ok(())
}

#[test]
fn canonical_json_bytes_sorts_object_keys_compactly() -> Result<(), Box<dyn Error>> {
    let mut map = BTreeMap::new();
    map.insert(String::from("z_key"), 2_u64);
    map.insert(String::from("a_key"), 1_u64);
    let encoded = canonical_json_bytes(&map)?;
    assert_eq!(encoded, br#"{"a_key":1,"z_key":2}"#);
    Ok(())
}

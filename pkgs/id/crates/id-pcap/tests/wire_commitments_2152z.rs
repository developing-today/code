//! Additive observability, commitment, and wire-framing regression tests for `id-pcap` (Refs #21453).

use std::collections::BTreeMap;

use id_pcap::{
    Cid, DepEntry, HASH_PROFILE, MAX_PHASES_CEILING, Outcome, OutputEntry, PCAP_MAGIC, PcapError,
    RedactionMode, SCHEMA, Visibility, blob_cid, canonical_json_bytes, compute_dep_closure_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest, read_archive,
};

#[test]
fn cid_parse_and_digest_enforce_lowercase_blake3_hex() {
    let raw = [0xab_u8; 32];
    let cid = Cid::from_digest(&raw);
    assert!(cid.as_str().starts_with("blake3:"));
    assert_eq!(cid.as_str().len(), 71);
    assert_eq!(cid.to_string(), cid.as_str());

    let parsed = Cid::parse(cid.as_str());
    assert!(parsed.is_ok());
    if let Ok(ok_cid) = parsed {
        assert_eq!(ok_cid.digest().ok(), Some(raw));
    }

    let uppercase = format!("blake3:{}", "AB".repeat(32));
    assert!(matches!(
        Cid::parse(&uppercase),
        Err(PcapError::InvalidCid(_))
    ));

    let wrong_prefix = format!("sha256:{}", "ab".repeat(32));
    assert!(matches!(
        Cid::parse(&wrong_prefix),
        Err(PcapError::InvalidCid(_))
    ));

    let short_hex = format!("blake3:{}", "ab".repeat(31));
    assert!(matches!(
        Cid::parse(&short_hex),
        Err(PcapError::InvalidCid(_))
    ));
}

#[test]
fn wire_enums_expose_expected_names_and_predicates() {
    assert_eq!(SCHEMA, "id-pcap-v1");
    assert_eq!(HASH_PROFILE, "blake3-v1");
    assert_eq!(MAX_PHASES_CEILING, 1024);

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
    assert_eq!(Visibility::RedactedFields.as_str(), "redacted_fields");
    assert!(!Visibility::RedactedFields.is_public());
    assert_eq!(Visibility::Scoped.as_str(), "scoped");
    assert!(!Visibility::Scoped.is_public());

    assert_eq!(Outcome::Ok.as_str(), "ok");
    assert!(Outcome::Ok.is_ok());
    assert_eq!(Outcome::Trapped.as_str(), "trapped");
    assert!(!Outcome::Trapped.is_ok());
    assert_eq!(Outcome::Rejected.as_str(), "rejected");
    assert!(!Outcome::Rejected.is_ok());
}

#[test]
fn deterministic_commitments_are_order_independent_and_reject_duplicates() {
    let manifest_cid = blob_cid(b"pipeline-manifest-v1");
    let pubkey = [0x42_u8; 32];
    let run_a = derive_run_id(&manifest_cid, 1_700_000_000, &pubkey);
    let run_b = derive_run_id(&manifest_cid, 1_700_000_000, &pubkey);
    let run_c = derive_run_id(&manifest_cid, 1_700_000_001, &pubkey);
    assert_eq!(run_a, run_b);
    assert_ne!(run_a, run_c);
    assert_eq!(genesis_anchor_cid(&run_a), genesis_anchor_cid(&run_b));
    assert_ne!(genesis_anchor_cid(&run_a), genesis_anchor_cid(&run_c));

    let prov_a = provenance_digest(br#"{"source":"cloud"}"#);
    let prov_b = provenance_digest(br#"{"source":"edge"}"#);
    assert_ne!(prov_a, prov_b);

    let dep_1 = DepEntry {
        dep_slot: "alpha".to_owned(),
        dep_cid: blob_cid(b"dep-alpha"),
    };
    let dep_2 = DepEntry {
        dep_slot: "beta".to_owned(),
        dep_cid: blob_cid(b"dep-beta"),
    };
    let c_ab = compute_dep_closure_cid(&[dep_1.clone(), dep_2.clone()]);
    let c_ba = compute_dep_closure_cid(&[dep_2, dep_1.clone()]);
    assert!(c_ab.is_ok());
    assert_eq!(c_ab.ok(), c_ba.ok());

    let dup_dep = compute_dep_closure_cid(&[dep_1.clone(), dep_1]);
    assert!(matches!(dup_dep, Err(PcapError::Duplicate(_))));

    let rec_cid = blob_cid(b"records");
    let plan_cid = blob_cid(b"next-plan");
    let out_1 = OutputEntry {
        out_slot: "a".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        blob_cid: blob_cid(b"out-a"),
        byte_len: 5,
    };
    let out_2 = OutputEntry {
        out_slot: "b".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: blob_cid(b"out-b"),
        byte_len: 5,
    };
    let o_ab = compute_output_bundle_cid(&[out_1.clone(), out_2.clone()], &rec_cid, &plan_cid);
    let o_ba = compute_output_bundle_cid(&[out_2, out_1.clone()], &rec_cid, &plan_cid);
    assert!(o_ab.is_ok());
    assert_eq!(o_ab.ok(), o_ba.ok());

    let dup_out = compute_output_bundle_cid(&[out_1.clone(), out_1], &rec_cid, &plan_cid);
    assert!(matches!(dup_out, Err(PcapError::Duplicate(_))));
}

#[test]
fn canonical_json_and_archive_reader_fail_closed_on_malformed_input() {
    let mut map = BTreeMap::new();
    map.insert("z", 1_u32);
    map.insert("a", 2_u32);
    let encoded = canonical_json_bytes(&map);
    assert!(encoded.is_ok());
    if let Ok(bytes) = encoded {
        assert_eq!(bytes, br#"{"a":2,"z":1}"#);
    }

    // On current main the reader takes the full magic length first, so a
    // short input is Truncated; BadMagic needs a full-length wrong magic.
    let short = read_archive(b"not-an-idpcap-archive");
    assert!(matches!(short, Err(PcapError::Truncated(_))));

    let bad_magic = read_archive(b"not-an-idpcap-archive-not-an-idpcap-archive!");
    assert!(matches!(bad_magic, Err(PcapError::BadMagic)));
    if let Err(err) = bad_magic {
        assert_eq!(err.code(), "bad_magic");
    }

    let truncated = read_archive(PCAP_MAGIC);
    assert!(matches!(truncated, Err(PcapError::Truncated(_))));
    if let Err(err) = truncated {
        assert_eq!(err.code(), "truncated");
    }
}

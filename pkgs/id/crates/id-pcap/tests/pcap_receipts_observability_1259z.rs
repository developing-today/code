//! Domain-separated BLAKE3 commitments, order-independent sorting, duplicate
//! slot refusal, DSSE PAE framing, and observability error-code tests for
//! `id-pcap` (Refs #21453).

use std::error::Error;

use id_pcap::receipts::{
    COMPUTE_VERIFIER_PAYLOAD_TYPE, DSSE_ENVELOPE_MAGIC, GATHERER_WITNESS_SCOPE,
    STATEMENT_PAYLOAD_TYPE, pae, runtime_profile_digest,
};
use id_pcap::{
    Cid, DepEntry, HASH_PROFILE, MAX_BLOB_BYTES, MAX_MANIFEST_BYTES, MAX_PHASES_CEILING,
    MAX_RECEIPTS_BYTES, MAX_RECORD_BYTES, Outcome, OutputEntry, PCAP_MAGIC, PHASE_OBJECT_KIND,
    PcapError, RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid, canonical_json_bytes,
    compute_dep_closure_cid, compute_output_bundle_cid, derive_run_id, genesis_anchor_cid,
    provenance_digest,
};

#[test]
fn protocol_constants_and_cid_strict_lowercase_parsing_contract() -> Result<(), Box<dyn Error>> {
    assert_eq!(PCAP_MAGIC, b"developing-today/id-phase-capture/v1\n");
    assert_eq!(SCHEMA, "id-pcap-v1");
    assert_eq!(HASH_PROFILE, "blake3-v1");
    assert_eq!(PHASE_OBJECT_KIND, "id.pcap.phase.v1");
    assert_eq!(MAX_PHASES_CEILING, 1024);
    assert_eq!(MAX_BLOB_BYTES, 1_u64 << 31);
    assert_eq!(MAX_MANIFEST_BYTES, 1 << 20);
    assert_eq!(MAX_RECORD_BYTES, 16 << 20);
    assert_eq!(MAX_RECEIPTS_BYTES, 16 << 20);
    assert_eq!(GATHERER_WITNESS_SCOPE, "id-pcap/gatherer-witness/v1");
    assert_eq!(COMPUTE_VERIFIER_PAYLOAD_TYPE, "id-pcap/compute-verifier/v1");
    assert_eq!(
        STATEMENT_PAYLOAD_TYPE,
        "id-pcap/compute-verifier-statement/v1"
    );
    assert_eq!(DSSE_ENVELOPE_MAGIC, b"id-pcap/dsse-envelope/v1\n");

    let cid = blob_cid(b"lane-c-observability");
    let parsed = Cid::parse(cid.as_str())?;
    assert_eq!(parsed, cid);
    assert_eq!(parsed.digest()?.len(), 32);

    // Uppercase hex or missing prefix must be refused with InvalidCid.
    let uppercase = cid.as_str().to_uppercase();
    let bad_upper = Cid::parse(&uppercase);
    assert!(matches!(bad_upper, Err(PcapError::InvalidCid(_))));
    let bad_prefix = Cid::parse("sha256:0000");
    assert!(matches!(bad_prefix, Err(PcapError::InvalidCid(_))));

    assert!(Visibility::Public.is_public());
    assert!(!Visibility::Scoped.is_public());
    assert!(RedactionMode::ScopedReplayable.is_scoped());
    assert!(Outcome::Ok.is_ok());
    Ok(())
}

#[test]
fn domain_separated_commitments_are_order_independent_and_reject_duplicate_slots()
-> Result<(), Box<dyn Error>> {
    let manifest_cid = blob_cid(b"pipeline-manifest-v1");
    let gatherer = [0x42_u8; 32];
    let run_a = derive_run_id(&manifest_cid, 100, &gatherer);
    let run_b = derive_run_id(&manifest_cid, 101, &gatherer);
    assert_ne!(run_a, run_b);

    let genesis_a = genesis_anchor_cid(&run_a);
    let genesis_b = genesis_anchor_cid(&run_b);
    assert_ne!(genesis_a, genesis_b);
    assert_ne!(genesis_a, run_a);

    let dep_a = DepEntry {
        dep_slot: "alpha".to_owned(),
        dep_cid: blob_cid(b"dep-alpha"),
    };
    let dep_b = DepEntry {
        dep_slot: "beta".to_owned(),
        dep_cid: blob_cid(b"dep-beta"),
    };
    let closure_ab = compute_dep_closure_cid(&[dep_a.clone(), dep_b.clone()])?;
    let closure_ba = compute_dep_closure_cid(&[dep_b, dep_a.clone()])?;
    assert_eq!(closure_ab, closure_ba);

    // Duplicate dep slots are rejected deterministically.
    let dup = compute_dep_closure_cid(&[dep_a.clone(), dep_a]);
    assert!(matches!(dup, Err(PcapError::Duplicate(_))));

    let out_a = OutputEntry {
        out_slot: "out-a".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        blob_cid: blob_cid(b"out-a-bytes"),
        byte_len: 11,
    };
    let out_b = OutputEntry {
        out_slot: "out-b".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: blob_cid(b"out-b-bytes"),
        byte_len: 11,
    };
    let records_cid = blob_cid(b"records");
    let plan_cid = blob_cid(b"next-plan");
    let bundle_1 =
        compute_output_bundle_cid(&[out_a.clone(), out_b.clone()], &records_cid, &plan_cid)?;
    let bundle_2 = compute_output_bundle_cid(&[out_b, out_a], &records_cid, &plan_cid)?;
    assert_eq!(bundle_1, bundle_2);

    let prov_1 = provenance_digest(b"{\"host\":\"cloud-a\"}");
    let prov_2 = provenance_digest(b"{\"host\":\"cloud-b\"}");
    assert_ne!(prov_1, prov_2);
    Ok(())
}

#[test]
fn runtime_profile_digest_and_dsse_pae_framing_are_canonical() -> Result<(), Box<dyn Error>> {
    let profile = RuntimeProfile {
        profile_id: "strict-v1".to_owned(),
        wasmtime_version: "28.0.0".to_owned(),
        nan_canonicalization: true,
        relaxed_simd: false,
        memory_init_cow: false,
        wasm_threads: false,
        memory_max_bytes: 64 * 1024 * 1024,
        fuel_schedule_version: "fuel-v1".to_owned(),
        fuel_limit: 1_000_000,
        fuel_spent: 250_000,
    };

    let json_bytes = canonical_json_bytes(&profile)?;
    assert!(!json_bytes.is_empty());

    let digest_1 = runtime_profile_digest(&profile)?;
    let mut mutated = profile;
    mutated.fuel_spent = 250_001;
    let digest_2 = runtime_profile_digest(&mutated)?;
    assert_ne!(digest_1, digest_2);

    let encoded = pae(COMPUTE_VERIFIER_PAYLOAD_TYPE, b"abc");
    assert!(encoded.starts_with(b"DSSEv1"));
    let expected_len = 6 + 4 + COMPUTE_VERIFIER_PAYLOAD_TYPE.len() + 4 + 3;
    assert_eq!(encoded.len(), expected_len);
    Ok(())
}

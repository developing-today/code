//! Cloud observability CID determinism, commitment order-independence,
//! and malformed CID rejection tests for `id-pcap`
//! (Refs #21453, Refs #5855, Refs #5781).

use std::error::Error;

use id_pcap::{
    Cid, DepEntry, HASH_PROFILE, InputSlot, OutputEntry, PCAP_MAGIC, PHASE_OBJECT_KIND, SCHEMA,
    Visibility, blob_cid, compute_dep_closure_cid, compute_input_bundle_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest,
};

#[test]
fn pcap_cid_digest_roundtrip_and_malformed_prefix_rejection() -> Result<(), Box<dyn Error>> {
    assert!(!SCHEMA.is_empty());
    assert!(!HASH_PROFILE.is_empty());
    assert!(!PCAP_MAGIC.is_empty());
    assert!(!PHASE_OBJECT_KIND.is_empty());

    let raw = [0x42u8; 32];
    let cid = Cid::from_digest(&raw);
    let parsed = Cid::parse(cid.as_str())?;
    assert_eq!(parsed.digest()?, raw);

    for bad in [
        "",
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "blake3:FFFF000000000000000000000000000000000000000000000000000000000000",
        "blake3:short",
    ] {
        assert!(Cid::parse(bad).is_err());
    }

    // Runtime adjudication (lane C r2): on current main (spec \u00a72.3) a run
    // id derives from the pipeline manifest CID, the logical creation time
    // and the gatherer pubkey, and the genesis anchor derives from the run
    // id; the determinism and discrimination assertions are preserved
    // against the current signatures.
    let manifest = blob_cid(b"pipeline-v1");
    let gatherer = [0x07u8; 32];
    let r1 = derive_run_id(&manifest, 1, &gatherer);
    let r2 = derive_run_id(&manifest, 1, &gatherer);
    let r3 = derive_run_id(&manifest, 2, &gatherer);
    assert_eq!(r1, r2);
    assert_ne!(r1, r3);

    let g1 = genesis_anchor_cid(&r1);
    let g2 = genesis_anchor_cid(&r1);
    assert_eq!(g1, g2);
    assert_ne!(g1, genesis_anchor_cid(&r3));
    Ok(())
}

#[test]
fn pcap_commitments_are_order_independent_across_slots_deps_and_outputs()
-> Result<(), Box<dyn Error>> {
    let c1 = blob_cid(b"chunk-alpha");
    let c2 = blob_cid(b"chunk-beta");
    let rec_cid = blob_cid(b"records");
    let plan_cid = blob_cid(b"plan");

    let dep_ab = compute_dep_closure_cid(&[
        DepEntry {
            dep_slot: "dep-a".to_owned(),
            dep_cid: c1.clone(),
        },
        DepEntry {
            dep_slot: "dep-b".to_owned(),
            dep_cid: c2.clone(),
        },
    ])?;
    let dep_ba = compute_dep_closure_cid(&[
        DepEntry {
            dep_slot: "dep-b".to_owned(),
            dep_cid: c2.clone(),
        },
        DepEntry {
            dep_slot: "dep-a".to_owned(),
            dep_cid: c1.clone(),
        },
    ])?;
    assert_eq!(dep_ab, dep_ba);

    let slot_a = InputSlot {
        slot_name: "in-a".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: c1.clone(),
        byte_len: 11,
        provenance_digest: provenance_digest(br#"{"origin":"cloud-a"}"#),
        plaintext_commitment: None,
    };
    let slot_b = InputSlot {
        slot_name: "in-b".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: c2.clone(),
        byte_len: 10,
        provenance_digest: provenance_digest(br#"{"origin":"cloud-b"}"#),
        plaintext_commitment: None,
    };
    let in_ab = compute_input_bundle_cid(&[slot_a.clone(), slot_b.clone()])?;
    let in_ba = compute_input_bundle_cid(&[slot_b, slot_a])?;
    assert_eq!(in_ab, in_ba);

    let out_a = OutputEntry {
        out_slot: "out-a".to_owned(),
        content_type: "text/plain".to_owned(),
        blob_cid: c1,
        byte_len: 11,
    };
    let out_b = OutputEntry {
        out_slot: "out-b".to_owned(),
        content_type: "text/plain".to_owned(),
        blob_cid: c2,
        byte_len: 10,
    };
    let ob_ab = compute_output_bundle_cid(&[out_a.clone(), out_b.clone()], &rec_cid, &plan_cid)?;
    let ob_ba = compute_output_bundle_cid(&[out_b, out_a], &rec_cid, &plan_cid)?;
    assert_eq!(ob_ab, ob_ba);
    Ok(())
}

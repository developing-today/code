//! CID parsing, order-independent BLAKE3 commitments, archive round-trip, and
//! tamper/chain-integrity verification for [`id_pcap`].

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC, PcapError, PhaseEntry, PhaseRecord,
    RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid, compute_dep_closure_cid,
    compute_input_bundle_cid, compute_output_bundle_cid, derive_run_id, genesis_anchor_cid,
    provenance_digest, read_archive, validate_chain, write_archive,
};

fn build_valid_archive() -> Result<Archive, PcapError> {
    let pipeline_bytes = b"{\"pipeline\":\"demo-v1\"}".to_vec();
    let module_bytes = b"\0asm\x01\0\0\0".to_vec();
    let input_bytes = b"input-payload".to_vec();
    let records_bytes = b"output-records".to_vec();
    let plan_bytes = b"next-plan".to_vec();

    let pipeline_cid = blob_cid(&pipeline_bytes);
    let module_cid = blob_cid(&module_bytes);
    let input_cid = blob_cid(&input_bytes);
    let records_cid = blob_cid(&records_bytes);
    let plan_cid = blob_cid(&plan_bytes);

    let run_id = derive_run_id(&pipeline_cid, 1_700_000_000, &[0x42u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);

    let slot = InputSlot {
        slot_name: "primary".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: input_cid.clone(),
        byte_len: u64::try_from(input_bytes.len()).unwrap_or(0),
        provenance_digest: provenance_digest(b"{\"source\":\"unit\"}"),
        plaintext_commitment: None,
    };
    let input_bundle_cid = compute_input_bundle_cid(&[slot.clone()])?;
    let dep_closure_cid = compute_dep_closure_cid(&[])?;
    let output_bundle_cid = compute_output_bundle_cid(&[], &records_cid, &plan_cid)?;

    let record = PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        phase_index: 0,
        phase_name: "extract".to_owned(),
        prev_phase_receipt_cid: genesis.clone(),
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid: module_cid.clone(),
            abi: Abi {
                family: "roc-wasm".to_owned(),
                version: 1,
            },
            compiler_blake3: "blake3:compiler-test".to_owned(),
            platform_tree_hash: "blake3:platform-test".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: RuntimeProfile {
            profile_id: "strict-v1".to_owned(),
            wasmtime_version: "29.0.0".to_owned(),
            nan_canonicalization: true,
            relaxed_simd: false,
            memory_init_cow: false,
            wasm_threads: false,
            memory_max_bytes: 64 * 1024 * 1024,
            fuel_schedule_version: "v1".to_owned(),
            fuel_limit: 1_000_000,
            fuel_spent: 12_345,
        },
        inputs: Inputs {
            input_bundle_cid,
            redaction_mode: RedactionMode::PublicReplayable,
            slots: vec![slot],
        },
        dep_closure_cid,
        outputs: Outputs {
            output_bundle_cid,
            records_cid: records_cid.clone(),
            next_phase_plan_cid: plan_cid.clone(),
            outcome: Outcome::Ok,
        },
    };

    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        run_id,
        pipeline_manifest_cid: pipeline_cid.clone(),
        genesis_anchor_cid: genesis,
        created_at_logical: 1_700_000_000,
        redaction_mode: RedactionMode::PublicReplayable,
        max_phases: 8,
        hash_profile: HASH_PROFILE.to_owned(),
    };

    let mut blobs = BTreeMap::new();
    blobs.insert(pipeline_cid, pipeline_bytes);
    blobs.insert(module_cid, module_bytes);
    blobs.insert(input_cid, input_bytes);
    blobs.insert(records_cid, records_bytes);
    blobs.insert(plan_cid, plan_bytes);

    Ok(Archive {
        manifest,
        phases: vec![PhaseEntry {
            record,
            receipts: Vec::new(),
        }],
        blobs,
    })
}

#[test]
fn cid_parse_and_digest_round_trip_and_reject_malformed() {
    let raw = [0xABu8; 32];
    let cid = Cid::from_digest(&raw);
    assert_eq!(Cid::parse(cid.as_str()).ok(), Some(cid.clone()));
    assert_eq!(cid.digest().ok(), Some(raw));

    for bad in [
        "",
        "sha256:0000",
        "blake3:short",
        "blake3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    ] {
        let err = Cid::parse(bad);
        assert!(err.is_err());
        if let Err(e) = err {
            assert_eq!(e.code(), "invalid_cid");
        }
    }
}

#[test]
fn bundle_commitments_are_order_independent_and_reject_duplicates() {
    let c1 = blob_cid(b"one");
    let c2 = blob_cid(b"two");
    let prov = provenance_digest(b"{}");

    let s_a = InputSlot {
        slot_name: "a".to_owned(),
        content_type: "text/plain".to_owned(),
        visibility: Visibility::Public,
        blob_cid: c1.clone(),
        byte_len: 3,
        provenance_digest: prov.clone(),
        plaintext_commitment: None,
    };
    let s_b = InputSlot {
        slot_name: "b".to_owned(),
        content_type: "text/plain".to_owned(),
        visibility: Visibility::Public,
        blob_cid: c2.clone(),
        byte_len: 3,
        provenance_digest: prov,
        plaintext_commitment: None,
    };

    let ab = compute_input_bundle_cid(&[s_a.clone(), s_b.clone()]);
    let ba = compute_input_bundle_cid(&[s_b, s_a.clone()]);
    assert!(ab.is_ok());
    assert_eq!(ab.ok(), ba.ok());

    let dup_input = compute_input_bundle_cid(&[s_a.clone(), s_a]);
    assert!(matches!(dup_input, Err(PcapError::Duplicate(_))));

    let d1 = DepEntry {
        dep_slot: "k1".to_owned(),
        dep_cid: c1.clone(),
    };
    let d2 = DepEntry {
        dep_slot: "k2".to_owned(),
        dep_cid: c2.clone(),
    };
    assert_eq!(
        compute_dep_closure_cid(&[d1.clone(), d2.clone()]).ok(),
        compute_dep_closure_cid(&[d2, d1.clone()]).ok()
    );
    assert!(matches!(
        compute_dep_closure_cid(&[d1.clone(), d1]),
        Err(PcapError::Duplicate(_))
    ));

    let o1 = OutputEntry {
        out_slot: "o1".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: c1.clone(),
        byte_len: 3,
    };
    let o2 = OutputEntry {
        out_slot: "o2".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: c2.clone(),
        byte_len: 3,
    };
    assert_eq!(
        compute_output_bundle_cid(&[o1.clone(), o2.clone()], &c1, &c2).ok(),
        compute_output_bundle_cid(&[o2, o1.clone()], &c1, &c2).ok()
    );
    assert!(matches!(
        compute_output_bundle_cid(&[o1.clone(), o1], &c1, &c2),
        Err(PcapError::Duplicate(_))
    ));
}

#[test]
fn archive_round_trip_and_tamper_detection_fail_closed() {
    let built = build_valid_archive();
    assert!(built.is_ok());
    let Ok(archive) = built else {
        return;
    };

    assert!(validate_chain(&archive).is_ok());
    let graph_obj = GraphPhaseObject::from_record(&archive.phases[0].record);
    assert!(graph_obj.body_bytes().is_ok());

    let encoded = write_archive(&archive);
    assert!(encoded.is_ok());
    let Ok(bytes) = encoded else {
        return;
    };
    assert!(bytes.starts_with(PCAP_MAGIC));

    let decoded = read_archive(&bytes);
    assert_eq!(decoded.ok(), Some(archive.clone()));

    // Bad magic fails closed.
    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(read_archive(&bad_magic), Err(PcapError::BadMagic)));

    // Trailing byte fails closed.
    let mut trailing = bytes.clone();
    trailing.push(0x00);
    assert!(matches!(
        read_archive(&trailing),
        Err(PcapError::TrailingBytes)
    ));

    // Truncated buffer fails closed.
    let truncated = &bytes[..bytes.len() - 4];
    assert!(matches!(
        read_archive(truncated),
        Err(PcapError::Truncated(_))
    ));

    // Unreferenced blob fails validation/write.
    let mut extra_blob = archive.clone();
    let orphan = b"orphan-blob".to_vec();
    extra_blob.blobs.insert(blob_cid(&orphan), orphan);
    assert!(matches!(
        write_archive(&extra_blob),
        Err(PcapError::UnreferencedBlob(_))
    ));

    // Broken genesis anchor fails chain validation.
    let mut broken_chain = archive;
    broken_chain.phases[0].record.prev_phase_receipt_cid = blob_cid(b"wrong-genesis");
    assert!(matches!(
        validate_chain(&broken_chain),
        Err(PcapError::ChainBroken { phase: 0, .. })
    ));
}

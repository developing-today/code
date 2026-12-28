//! Multi-phase cloud observability archive round-trip, commitment
//! determinism, and tamper detection tests for `id-pcap` (Refs #21453).

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC, PHASE_OBJECT_KIND, PhaseEntry,
    PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid,
    compute_dep_closure_cid, compute_input_bundle_cid, compute_output_bundle_cid, derive_run_id,
    genesis_anchor_cid, provenance_digest, read_archive, validate_chain, write_archive,
};

fn make_phase(
    run_id: &Cid,
    pipeline_cid: &Cid,
    phase_index: u64,
    phase_name: &str,
    prev_cid: &Cid,
    blobs: &mut BTreeMap<Cid, Vec<u8>>,
) -> Result<PhaseEntry, String> {
    let kernel_bytes = format!("cloud-kernel-{phase_index}").into_bytes();
    let kernel_cid = blob_cid(&kernel_bytes);
    blobs.insert(kernel_cid.clone(), kernel_bytes);

    let input_bytes = format!("cloud-input-{phase_index}").into_bytes();
    let input_cid = blob_cid(&input_bytes);
    let input_len = input_bytes.len() as u64;
    blobs.insert(input_cid.clone(), input_bytes);

    let records_bytes = format!("cloud-records-{phase_index}").into_bytes();
    let records_cid = blob_cid(&records_bytes);
    blobs.insert(records_cid.clone(), records_bytes);

    let plan_bytes = format!("cloud-plan-{phase_index}").into_bytes();
    let plan_cid = blob_cid(&plan_bytes);
    blobs.insert(plan_cid.clone(), plan_bytes);

    let slot = InputSlot {
        slot_name: "batch".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: input_cid,
        byte_len: input_len,
        provenance_digest: provenance_digest(br#"{"lane":"lane-c-0257z"}"#),
        plaintext_commitment: None,
    };
    let input_bundle_cid =
        compute_input_bundle_cid(std::slice::from_ref(&slot)).map_err(|e| e.to_string())?;
    let dep_closure_cid = compute_dep_closure_cid(&[DepEntry {
        dep_slot: "runtime".to_owned(),
        dep_cid: kernel_cid.clone(),
    }])
    .map_err(|e| e.to_string())?;
    let output_bundle_cid =
        compute_output_bundle_cid(&[], &records_cid, &plan_cid).map_err(|e| e.to_string())?;

    let record = PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        phase_index,
        phase_name: phase_name.to_owned(),
        prev_phase_receipt_cid: prev_cid.clone(),
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid: kernel_cid,
            abi: Abi {
                family: "id-wasm".to_owned(),
                version: 1,
            },
            compiler_blake3: "compiler-cloud-v1".to_owned(),
            platform_tree_hash: "tree-cloud-v1".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: RuntimeProfile {
            profile_id: "cloud-strict-v1".to_owned(),
            wasmtime_version: "29.0.0".to_owned(),
            nan_canonicalization: true,
            relaxed_simd: false,
            memory_init_cow: false,
            wasm_threads: false,
            memory_max_bytes: 128 * 1024 * 1024,
            fuel_schedule_version: "fuel-v1".to_owned(),
            fuel_limit: 2_000_000,
            fuel_spent: 15_000,
        },
        inputs: Inputs {
            input_bundle_cid,
            redaction_mode: RedactionMode::PublicReplayable,
            slots: vec![slot],
        },
        dep_closure_cid,
        outputs: Outputs {
            output_bundle_cid,
            records_cid,
            next_phase_plan_cid: plan_cid,
            outcome: Outcome::Ok,
        },
    };

    Ok(PhaseEntry {
        record,
        receipts: Vec::new(),
    })
}

#[test]
fn run_id_genesis_and_merkle_commitments_are_deterministic_and_canonical() -> Result<(), String> {
    let manifest_cid = blob_cid(br#"{"pipeline":"fleet-scale"}"#);
    let pk_a = [0x21u8; 32];
    let pk_b = [0x22u8; 32];

    let r1 = derive_run_id(&manifest_cid, 1_700_000_100, &pk_a);
    let r2 = derive_run_id(&manifest_cid, 1_700_000_100, &pk_a);
    let r3 = derive_run_id(&manifest_cid, 1_700_000_101, &pk_a);
    let r4 = derive_run_id(&manifest_cid, 1_700_000_100, &pk_b);
    assert_eq!(r1, r2);
    assert_ne!(r1, r3);
    assert_ne!(r1, r4);
    assert_eq!(genesis_anchor_cid(&r1), genesis_anchor_cid(&r2));
    assert_ne!(genesis_anchor_cid(&r1), genesis_anchor_cid(&r3));

    let c1 = blob_cid(b"slot-1");
    let c2 = blob_cid(b"slot-2");
    let o1 = OutputEntry {
        out_slot: "metrics".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: c1.clone(),
        byte_len: 6,
    };
    let o2 = OutputEntry {
        out_slot: "traces".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: c2.clone(),
        byte_len: 6,
    };
    let ob_ab = compute_output_bundle_cid(&[o1.clone(), o2.clone()], &c1, &c2)
        .map_err(|e| e.to_string())?;
    let ob_ba =
        compute_output_bundle_cid(&[o2, o1], &c1, &c2).map_err(|e| e.to_string())?;
    assert_eq!(ob_ab, ob_ba);
    Ok(())
}

#[test]
fn three_phase_archive_roundtrip_and_tamper_detection_fail_closed() -> Result<(), String> {
    let mut blobs = BTreeMap::new();
    let pipeline_bytes = br#"{"pipeline":"three-stage-cloud"}"#.to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);

    let run_id = derive_run_id(&pipeline_cid, 1_700_000_500, &[0x33u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);

    let p0 = make_phase(&run_id, &pipeline_cid, 0, "ingest", &genesis, &mut blobs)?;
    let p0_cid = p0.record.phase_record_cid().map_err(|e| e.to_string())?;
    let p1 = make_phase(&run_id, &pipeline_cid, 1, "transform", &p0_cid, &mut blobs)?;
    let p1_cid = p1.record.phase_record_cid().map_err(|e| e.to_string())?;
    let p2 = make_phase(&run_id, &pipeline_cid, 2, "emit", &p1_cid, &mut blobs)?;

    let graph_p2 = GraphPhaseObject::from_record(&p2.record);
    assert_eq!(graph_p2.kind, PHASE_OBJECT_KIND);
    assert_eq!(graph_p2.prev_phase_receipt_cid, p1_cid);
    assert!(!graph_p2.blob_links.is_empty());
    assert!(graph_p2.body_bytes().is_ok());

    let archive = Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id,
            pipeline_manifest_cid: pipeline_cid,
            genesis_anchor_cid: genesis,
            created_at_logical: 1_700_000_500,
            redaction_mode: RedactionMode::PublicReplayable,
            max_phases: 16,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases: vec![p0, p1, p2],
        blobs,
    };

    validate_chain(&archive).map_err(|e| format!("validate_chain failed: {e}"))?;
    let encoded = write_archive(&archive).map_err(|e| format!("write_archive failed: {e}"))?;
    assert!(encoded.starts_with(PCAP_MAGIC));

    let decoded = read_archive(&encoded).map_err(|e| format!("read_archive failed: {e}"))?;
    assert_eq!(decoded, archive);

    // Truncated archive must be rejected.
    let truncated = &encoded[..encoded.len() / 2];
    assert!(read_archive(truncated).is_err());

    // Mutating phase 2's chain link breaks validate_chain.
    let mut tampered = archive;
    tampered.phases[2].record.prev_phase_receipt_cid = blob_cid(b"forged-link");
    assert!(validate_chain(&tampered).is_err());
    Ok(())
}

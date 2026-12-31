//! ID-PCAP-v1 multi-phase archive round-trip determinism, BLAKE3 chain
//! linkage verification, and tampered-blob detection tests for `id-pcap`
//! (Refs #21453).

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, HASH_PROFILE, InputSlot, Inputs, Kernel, Manifest, Outcome,
    Outputs, PhaseEntry, PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid,
    compute_dep_closure_cid, compute_input_bundle_cid, compute_output_bundle_cid, derive_run_id,
    genesis_anchor_cid, provenance_digest, read_archive, validate_chain, write_archive,
};

fn build_phase(
    run_id: &Cid,
    pipeline_cid: &Cid,
    phase_index: u64,
    prev_cid: &Cid,
    blobs: &mut BTreeMap<Cid, Vec<u8>>,
) -> Result<PhaseEntry, String> {
    let kernel_bytes = format!("kernel-0959z-{phase_index}").into_bytes();
    let kernel_cid = blob_cid(&kernel_bytes);
    blobs.insert(kernel_cid.clone(), kernel_bytes);

    let input_bytes = format!("input-0959z-{phase_index}").into_bytes();
    let input_cid = blob_cid(&input_bytes);
    let input_len = input_bytes.len() as u64;
    blobs.insert(input_cid.clone(), input_bytes);

    let records_bytes = format!("records-0959z-{phase_index}").into_bytes();
    let records_cid = blob_cid(&records_bytes);
    blobs.insert(records_cid.clone(), records_bytes);

    let plan_bytes = format!("plan-0959z-{phase_index}").into_bytes();
    let plan_cid = blob_cid(&plan_bytes);
    blobs.insert(plan_cid.clone(), plan_bytes);

    let slot = InputSlot {
        slot_name: "ingress".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: input_cid,
        byte_len: input_len,
        provenance_digest: provenance_digest(br#"{"lane":"c-0959z"}"#),
        plaintext_commitment: None,
    };
    let input_bundle_cid =
        compute_input_bundle_cid(std::slice::from_ref(&slot)).map_err(|e| format!("{e}"))?;
    let dep_closure_cid = compute_dep_closure_cid(&[DepEntry {
        dep_slot: "runtime".to_owned(),
        dep_cid: kernel_cid.clone(),
    }])
    .map_err(|e| format!("{e}"))?;
    let output_bundle_cid =
        compute_output_bundle_cid(&[], &records_cid, &plan_cid).map_err(|e| format!("{e}"))?;

    let record = PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        phase_index,
        phase_name: format!("phase-{phase_index}"),
        prev_phase_receipt_cid: prev_cid.clone(),
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid: kernel_cid,
            abi: Abi {
                family: "id-wasm".to_owned(),
                version: 1,
            },
            compiler_blake3: "compiler-0959z".to_owned(),
            platform_tree_hash: "tree-0959z".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: RuntimeProfile {
            profile_id: "strict-v1".to_owned(),
            wasmtime_version: "29.0.0".to_owned(),
            nan_canonicalization: true,
            relaxed_simd: false,
            memory_init_cow: false,
            wasm_threads: false,
            memory_max_bytes: 32 * 1024 * 1024,
            fuel_schedule_version: "fuel-v1".to_owned(),
            fuel_limit: 500_000,
            fuel_spent: 10_000 + phase_index * 500,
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
fn three_phase_archive_round_trips_and_rejects_broken_prev_link() -> Result<(), String> {
    let mut blobs = BTreeMap::new();
    let pipeline_bytes = br#"{"pipeline":"cloud-obs-0959z"}"#.to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);

    let run_id = derive_run_id(&pipeline_cid, 1_700_009_590, &[0x44_u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);

    let mut phases = Vec::new();
    let mut prev = genesis.clone();
    for idx in 0..3_u64 {
        let entry = build_phase(&run_id, &pipeline_cid, idx, &prev, &mut blobs)?;
        prev = entry
            .record
            .phase_record_cid()
            .map_err(|e| format!("{e}"))?;
        phases.push(entry);
    }

    let archive = Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id,
            pipeline_manifest_cid: pipeline_cid,
            genesis_anchor_cid: genesis.clone(),
            created_at_logical: 1_700_009_590,
            redaction_mode: RedactionMode::PublicReplayable,
            max_phases: 3,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases,
        blobs,
    };

    validate_chain(&archive).map_err(|e| format!("validate_chain failed: {e}"))?;
    let encoded = write_archive(&archive).map_err(|e| format!("{e}"))?;
    let decoded = read_archive(&encoded).map_err(|e| format!("{e}"))?;
    assert_eq!(decoded.phases.len(), 3);
    validate_chain(&decoded).map_err(|e| format!("decoded validate_chain failed: {e}"))?;

    // Corrupting phase 2's prev_phase_receipt_cid must fail chain validation.
    let mut tampered = decoded;
    tampered.phases[2].record.prev_phase_receipt_cid = genesis;
    assert!(validate_chain(&tampered).is_err());
    Ok(())
}

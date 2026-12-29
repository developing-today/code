//! Archive round-trip, commitment determinism, graph phase object links, and
//! structural failure-mode contract tests for `id-pcap` (Refs #21453).

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC, PHASE_OBJECT_KIND, PhaseEntry,
    PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid,
    compute_dep_closure_cid, compute_input_bundle_cid, compute_output_bundle_cid, derive_run_id,
    genesis_anchor_cid, provenance_digest, read_archive, validate_chain, write_archive,
};

fn build_phase(
    run_id: &Cid,
    pipeline_cid: &Cid,
    phase_index: u64,
    phase_name: &str,
    prev_cid: &Cid,
    blobs: &mut BTreeMap<Cid, Vec<u8>>,
) -> Result<PhaseEntry, String> {
    let kernel_bytes = format!("wasm-kernel-{phase_index}").into_bytes();
    let kernel_cid = blob_cid(&kernel_bytes);
    blobs.insert(kernel_cid.clone(), kernel_bytes);

    let input_bytes = format!("input-payload-{phase_index}").into_bytes();
    let input_cid = blob_cid(&input_bytes);
    let input_len = input_bytes.len() as u64;
    blobs.insert(input_cid.clone(), input_bytes);

    let records_bytes = format!("output-records-{phase_index}").into_bytes();
    let records_cid = blob_cid(&records_bytes);
    blobs.insert(records_cid.clone(), records_bytes);

    let plan_bytes = format!("next-plan-{phase_index}").into_bytes();
    let plan_cid = blob_cid(&plan_bytes);
    blobs.insert(plan_cid.clone(), plan_bytes);

    let slot = InputSlot {
        slot_name: "primary".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: input_cid,
        byte_len: input_len,
        provenance_digest: provenance_digest(br#"{"origin":"lane-c"}"#),
        plaintext_commitment: None,
    };
    let input_bundle_cid =
        compute_input_bundle_cid(std::slice::from_ref(&slot)).map_err(|e| e.to_string())?;
    let dep_closure_cid = compute_dep_closure_cid(&[DepEntry {
        dep_slot: "std".to_owned(),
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
            compiler_blake3: "compiler-v1".to_owned(),
            platform_tree_hash: "tree-v1".to_owned(),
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
            fuel_schedule_version: "fuel-v1".to_owned(),
            fuel_limit: 1_000_000,
            fuel_spent: 42_000,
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
fn cid_parsing_and_commitment_order_independence() -> Result<(), String> {
    let raw = [0x5Au8; 32];
    let cid = Cid::from_digest(&raw);
    let parsed = Cid::parse(cid.as_str()).map_err(|e| e.to_string())?;
    let roundtrip = parsed.digest().map_err(|e| e.to_string())?;
    if roundtrip != raw {
        return Err("Cid digest round-trip mismatch".to_owned());
    }

    for bad in [
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "blake3:AAAA000000000000000000000000000000000000000000000000000000000000",
        "blake3:short",
    ] {
        if Cid::parse(bad).is_ok() {
            return Err(format!("expected malformed CID rejection for {bad}"));
        }
    }

    let c1 = blob_cid(b"alpha");
    let c2 = blob_cid(b"beta");
    let d_ab = compute_dep_closure_cid(&[
        DepEntry {
            dep_slot: "a".to_owned(),
            dep_cid: c1.clone(),
        },
        DepEntry {
            dep_slot: "b".to_owned(),
            dep_cid: c2.clone(),
        },
    ])
    .map_err(|e| e.to_string())?;
    let d_ba = compute_dep_closure_cid(&[
        DepEntry {
            dep_slot: "b".to_owned(),
            dep_cid: c2.clone(),
        },
        DepEntry {
            dep_slot: "a".to_owned(),
            dep_cid: c1.clone(),
        },
    ])
    .map_err(|e| e.to_string())?;
    if d_ab != d_ba {
        return Err("dep closure CID must be order-independent by dep_slot".to_owned());
    }

    let out_a = OutputEntry {
        out_slot: "out-a".to_owned(),
        content_type: "text/plain".to_owned(),
        blob_cid: c1.clone(),
        byte_len: 5,
    };
    let out_b = OutputEntry {
        out_slot: "out-b".to_owned(),
        content_type: "text/plain".to_owned(),
        blob_cid: c2.clone(),
        byte_len: 4,
    };
    let ob1 = compute_output_bundle_cid(&[out_a.clone(), out_b.clone()], &c1, &c2)
        .map_err(|e| e.to_string())?;
    let ob2 = compute_output_bundle_cid(&[out_b, out_a], &c1, &c2).map_err(|e| e.to_string())?;
    if ob1 != ob2 {
        return Err("output bundle CID must be order-independent by out_slot".to_owned());
    }
    Ok(())
}

#[test]
fn two_phase_archive_roundtrip_graph_object_and_tamper_detection() -> Result<(), String> {
    let mut blobs = BTreeMap::new();
    let pipeline_bytes = br#"{"pipeline":"cloud-telemetry"}"#.to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);

    let pubkey = [0x11u8; 32];
    let run_id = derive_run_id(&pipeline_cid, 1_700_000_000, &pubkey);
    let genesis = genesis_anchor_cid(&run_id);

    let phase0 = build_phase(&run_id, &pipeline_cid, 0, "ingest", &genesis, &mut blobs)?;
    let phase0_cid = phase0
        .record
        .phase_record_cid()
        .map_err(|e| e.to_string())?;
    let phase1 = build_phase(&run_id, &pipeline_cid, 1, "reduce", &phase0_cid, &mut blobs)?;

    let graph_obj = GraphPhaseObject::from_record(&phase0.record);
    if graph_obj.kind != PHASE_OBJECT_KIND || graph_obj.prev_phase_receipt_cid != genesis {
        return Err("GraphPhaseObject metadata mismatch".to_owned());
    }
    if graph_obj.blob_links.is_empty() || graph_obj.body_bytes().is_err() {
        return Err("GraphPhaseObject body or blob links missing".to_owned());
    }

    let archive = Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id: run_id.clone(),
            pipeline_manifest_cid: pipeline_cid,
            genesis_anchor_cid: genesis,
            created_at_logical: 1_700_000_000,
            redaction_mode: RedactionMode::PublicReplayable,
            max_phases: 8,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases: vec![phase0, phase1],
        blobs,
    };

    validate_chain(&archive).map_err(|e| format!("validate_chain failed: {e}"))?;
    let bytes = write_archive(&archive).map_err(|e| format!("write_archive failed: {e}"))?;
    if !bytes.starts_with(PCAP_MAGIC) {
        return Err("encoded archive missing PCAP_MAGIC header".to_owned());
    }

    let decoded = read_archive(&bytes).map_err(|e| format!("read_archive failed: {e}"))?;
    if decoded != archive {
        return Err("decoded archive did not match written archive".to_owned());
    }

    // Corrupt magic header and verify reader rejects it.
    let mut bad_magic = bytes;
    bad_magic[0] ^= 0xFF;
    if read_archive(&bad_magic).is_ok() {
        return Err("corrupted PCAP_MAGIC header was accepted".to_owned());
    }

    // Break phase 1 chain link and verify validate_chain rejects it.
    let mut broken = archive;
    broken.phases[1].record.prev_phase_receipt_cid = blob_cid(b"wrong-prev");
    if validate_chain(&broken).is_ok() {
        return Err("broken phase chain was accepted by validate_chain".to_owned());
    }
    Ok(())
}

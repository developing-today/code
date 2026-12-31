//! Wire-capture round-trip, Merkle commitment invariance, and structural
//! rejection tests for `id_pcap` (Refs #21453).
//!
//! ABI.md Boundary Note (2026-12-31, Run 216):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust `id-pcap` wire-capture test suite; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC, PHASE_OBJECT_KIND, PcapError, PhaseEntry,
    PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility, blob_cid,
    compute_dep_closure_cid, compute_input_bundle_cid, compute_output_bundle_cid, derive_run_id,
    genesis_anchor_cid, provenance_digest, read_archive, validate_chain, write_archive,
};

fn strict_profile(fuel_spent: u64) -> RuntimeProfile {
    RuntimeProfile {
        profile_id: "strict-v1".to_owned(),
        wasmtime_version: "27.0.0".to_owned(),
        nan_canonicalization: true,
        relaxed_simd: false,
        memory_init_cow: false,
        wasm_threads: false,
        memory_max_bytes: 64 * 1024 * 1024,
        fuel_schedule_version: "fuel-v1".to_owned(),
        fuel_limit: 1_000_000,
        fuel_spent,
    }
}

fn build_two_phase_archive() -> Result<Archive, String> {
    let mut blobs: BTreeMap<Cid, Vec<u8>> = BTreeMap::new();

    let pipeline_bytes = b"{\"pipeline\":\"cloud-scale-1202z\"}".to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);

    let kernel0_bytes = b"\0asm\x01\0\0\0kernel-phase-0".to_vec();
    let kernel0_cid = blob_cid(&kernel0_bytes);
    blobs.insert(kernel0_cid.clone(), kernel0_bytes);

    let kernel1_bytes = b"\0asm\x01\0\0\0kernel-phase-1".to_vec();
    let kernel1_cid = blob_cid(&kernel1_bytes);
    blobs.insert(kernel1_cid.clone(), kernel1_bytes);

    let in0_bytes = b"input-payload-alpha".to_vec();
    let in0_cid = blob_cid(&in0_bytes);
    blobs.insert(in0_cid.clone(), in0_bytes.clone());

    let in1_bytes = b"input-payload-beta".to_vec();
    let in1_cid = blob_cid(&in1_bytes);
    blobs.insert(in1_cid.clone(), in1_bytes.clone());

    let rec0_bytes = b"{\"records\":[1,2,3]}".to_vec();
    let rec0_cid = blob_cid(&rec0_bytes);
    blobs.insert(rec0_cid.clone(), rec0_bytes);

    let plan0_bytes = b"{\"next\":\"phase-1\"}".to_vec();
    let plan0_cid = blob_cid(&plan0_bytes);
    blobs.insert(plan0_cid.clone(), plan0_bytes);

    let rec1_bytes = b"{\"records\":[4,5,6]}".to_vec();
    let rec1_cid = blob_cid(&rec1_bytes);
    blobs.insert(rec1_cid.clone(), rec1_bytes);

    let plan1_bytes = b"{\"next\":null}".to_vec();
    let plan1_cid = blob_cid(&plan1_bytes);
    blobs.insert(plan1_cid.clone(), plan1_bytes);

    let gatherer_pk = [0x42u8; 32];
    let created_at_logical = 1_766_836_974u64;
    let run_id = derive_run_id(&pipeline_cid, created_at_logical, &gatherer_pk);
    let genesis = genesis_anchor_cid(&run_id);

    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        genesis_anchor_cid: genesis.clone(),
        created_at_logical,
        redaction_mode: RedactionMode::PublicReplayable,
        max_phases: 16,
        hash_profile: HASH_PROFILE.to_owned(),
    };

    let slot0 = InputSlot {
        slot_name: "alpha".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: in0_cid,
        byte_len: in0_bytes.len() as u64,
        provenance_digest: provenance_digest(b"{\"origin\":\"ingress\"}"),
        plaintext_commitment: None,
    };
    let input_bundle0 = compute_input_bundle_cid(std::slice::from_ref(&slot0))
        .map_err(|err| format!("input bundle 0: {err}"))?;
    let dep_closure0 =
        compute_dep_closure_cid(&[]).map_err(|err| format!("dep closure 0: {err}"))?;
    let output_bundle0 = compute_output_bundle_cid(&[], &rec0_cid, &plan0_cid)
        .map_err(|err| format!("output bundle 0: {err}"))?;

    let phase0 = PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        phase_index: 0,
        phase_name: "ingest".to_owned(),
        prev_phase_receipt_cid: genesis,
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid: kernel0_cid,
            abi: Abi {
                family: "id-wasm".to_owned(),
                version: 1,
            },
            compiler_blake3:
                "blake3:0000000000000000000000000000000000000000000000000000000000000001".to_owned(),
            platform_tree_hash:
                "blake3:0000000000000000000000000000000000000000000000000000000000000002".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: strict_profile(12_000),
        inputs: Inputs {
            input_bundle_cid: input_bundle0,
            redaction_mode: RedactionMode::PublicReplayable,
            slots: vec![slot0],
        },
        dep_closure_cid: dep_closure0,
        outputs: Outputs {
            output_bundle_cid: output_bundle0,
            records_cid: rec0_cid,
            next_phase_plan_cid: plan0_cid,
            outcome: Outcome::Ok,
        },
    };

    let phase0_cid = phase0
        .phase_record_cid()
        .map_err(|err| format!("phase0 cid: {err}"))?;

    let slot1 = InputSlot {
        slot_name: "beta".to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: in1_cid,
        byte_len: in1_bytes.len() as u64,
        provenance_digest: provenance_digest(b"{\"origin\":\"phase-0\"}"),
        plaintext_commitment: None,
    };
    let input_bundle1 = compute_input_bundle_cid(std::slice::from_ref(&slot1))
        .map_err(|err| format!("input bundle 1: {err}"))?;
    let dep_closure1 = compute_dep_closure_cid(&[DepEntry {
        dep_slot: "prev".to_owned(),
        dep_cid: phase0_cid.clone(),
    }])
    .map_err(|err| format!("dep closure 1: {err}"))?;
    let output_bundle1 = compute_output_bundle_cid(&[], &rec1_cid, &plan1_cid)
        .map_err(|err| format!("output bundle 1: {err}"))?;

    let phase1 = PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id,
        pipeline_manifest_cid: pipeline_cid,
        phase_index: 1,
        phase_name: "reduce".to_owned(),
        prev_phase_receipt_cid: phase0_cid,
        kernel: Kernel {
            purity_level: "reproducible_with_deps".to_owned(),
            module_cid: kernel1_cid,
            abi: Abi {
                family: "id-wasm".to_owned(),
                version: 1,
            },
            compiler_blake3:
                "blake3:0000000000000000000000000000000000000000000000000000000000000001".to_owned(),
            platform_tree_hash:
                "blake3:0000000000000000000000000000000000000000000000000000000000000002".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: strict_profile(24_500),
        inputs: Inputs {
            input_bundle_cid: input_bundle1,
            redaction_mode: RedactionMode::PublicReplayable,
            slots: vec![slot1],
        },
        dep_closure_cid: dep_closure1,
        outputs: Outputs {
            output_bundle_cid: output_bundle1,
            records_cid: rec1_cid,
            next_phase_plan_cid: plan1_cid,
            outcome: Outcome::Ok,
        },
    };

    Ok(Archive {
        manifest,
        phases: vec![
            PhaseEntry {
                record: phase0,
                receipts: Vec::new(),
            },
            PhaseEntry {
                record: phase1,
                receipts: Vec::new(),
            },
        ],
        blobs,
    })
}

#[test]
fn multi_phase_archive_roundtrip_and_graph_object_encoding() -> Result<(), String> {
    let archive = build_two_phase_archive()?;
    validate_chain(&archive).map_err(|err| format!("validate_chain failed: {err}"))?;

    let encoded = write_archive(&archive).map_err(|err| format!("write_archive failed: {err}"))?;
    if !encoded.starts_with(PCAP_MAGIC) {
        return Err("encoded archive must start with PCAP_MAGIC".to_owned());
    }

    let decoded = read_archive(&encoded).map_err(|err| format!("read_archive failed: {err}"))?;
    if decoded != archive {
        return Err("decoded archive must equal original archive".to_owned());
    }

    let graph_obj = GraphPhaseObject::from_record(&archive.phases[0].record);
    if graph_obj.kind != PHASE_OBJECT_KIND {
        return Err(format!(
            "expected kind {PHASE_OBJECT_KIND}, got {}",
            graph_obj.kind
        ));
    }
    let body = graph_obj
        .body_bytes()
        .map_err(|err| format!("graph_obj.body_bytes failed: {err}"))?;
    if body.is_empty() || body[0] != b'{' {
        return Err("graph phase object body must be canonical JSON object".to_owned());
    }
    Ok(())
}

#[test]
fn cid_validation_commitment_order_invariance_and_duplicate_rejection() -> Result<(), String> {
    let valid_cid = blob_cid(b"hello-world");
    let parsed =
        Cid::parse(valid_cid.as_str()).map_err(|err| format!("valid cid failed: {err}"))?;
    if parsed != valid_cid {
        return Err("parsed CID must match original".to_owned());
    }
    for bad in [
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "blake3:ABCDEF0123456789012345678901234567890123456789012345678901234567",
        "blake3:1234",
        "",
    ] {
        if !matches!(Cid::parse(bad), Err(PcapError::InvalidCid(_))) {
            return Err(format!("expected InvalidCid for {bad:?}"));
        }
    }

    let cid_a = blob_cid(b"slot-a");
    let cid_b = blob_cid(b"slot-b");
    let slot_a = InputSlot {
        slot_name: "a".to_owned(),
        content_type: "text/plain".to_owned(),
        visibility: Visibility::Public,
        blob_cid: cid_a.clone(),
        byte_len: 6,
        provenance_digest: provenance_digest(b"{}"),
        plaintext_commitment: None,
    };
    let slot_b = InputSlot {
        slot_name: "b".to_owned(),
        content_type: "text/plain".to_owned(),
        visibility: Visibility::Public,
        blob_cid: cid_b.clone(),
        byte_len: 6,
        provenance_digest: provenance_digest(b"{}"),
        plaintext_commitment: None,
    };

    let c1 = compute_input_bundle_cid(&[slot_a.clone(), slot_b.clone()])
        .map_err(|err| format!("c1: {err}"))?;
    let c2 =
        compute_input_bundle_cid(&[slot_b, slot_a.clone()]).map_err(|err| format!("c2: {err}"))?;
    if c1 != c2 {
        return Err("input bundle CID must be invariant to slot order".to_owned());
    }
    if compute_input_bundle_cid(&[slot_a.clone(), slot_a]).is_ok() {
        return Err("duplicate input slot names must be rejected".to_owned());
    }

    let dep_a = DepEntry {
        dep_slot: "dep-a".to_owned(),
        dep_cid: cid_a.clone(),
    };
    let dep_b = DepEntry {
        dep_slot: "dep-b".to_owned(),
        dep_cid: cid_b.clone(),
    };
    let d1 = compute_dep_closure_cid(&[dep_a.clone(), dep_b.clone()])
        .map_err(|err| format!("d1: {err}"))?;
    let d2 =
        compute_dep_closure_cid(&[dep_b, dep_a.clone()]).map_err(|err| format!("d2: {err}"))?;
    if d1 != d2 {
        return Err("dep closure CID must be invariant to entry order".to_owned());
    }
    if compute_dep_closure_cid(&[dep_a.clone(), dep_a]).is_ok() {
        return Err("duplicate dep slot names must be rejected".to_owned());
    }

    let out_dup = OutputEntry {
        out_slot: "out".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: cid_a.clone(),
        byte_len: 2,
    };
    if compute_output_bundle_cid(&[out_dup.clone(), out_dup], &cid_a, &cid_b).is_ok() {
        return Err("duplicate output slot names must be rejected".to_owned());
    }
    Ok(())
}

#[test]
fn archive_rejects_bad_magic_trailing_bytes_broken_chain_and_blob_tamper() -> Result<(), String> {
    let archive = build_two_phase_archive()?;
    let encoded = write_archive(&archive).map_err(|err| format!("encode failed: {err}"))?;

    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 0xff;
    if !matches!(read_archive(&bad_magic), Err(PcapError::BadMagic)) {
        return Err("corrupted magic must fail with BadMagic".to_owned());
    }

    let mut trailing = encoded.clone();
    trailing.push(0x00);
    if !matches!(read_archive(&trailing), Err(PcapError::TrailingBytes)) {
        return Err("trailing byte must fail with TrailingBytes".to_owned());
    }

    let mut unref = archive.clone();
    let extra_bytes = b"orphan-blob".to_vec();
    unref.blobs.insert(blob_cid(&extra_bytes), extra_bytes);
    if !matches!(write_archive(&unref), Err(PcapError::UnreferencedBlob(_))) {
        return Err("unreferenced blob must fail with UnreferencedBlob".to_owned());
    }

    let mut missing = archive.clone();
    let first_key = missing
        .blobs
        .keys()
        .next()
        .cloned()
        .ok_or_else(|| "expected at least one blob".to_owned())?;
    missing.blobs.remove(&first_key);
    if !matches!(write_archive(&missing), Err(PcapError::MissingBlob(_))) {
        return Err("missing blob must fail with MissingBlob".to_owned());
    }

    let mut corrupt = archive.clone();
    if let Some(val) = corrupt.blobs.get_mut(&first_key) {
        val.push(b'!');
    }
    if !matches!(
        write_archive(&corrupt),
        Err(PcapError::BlobDigestMismatch(_))
    ) {
        return Err("tampered blob must fail with BlobDigestMismatch".to_owned());
    }

    let mut broken_chain = archive;
    broken_chain.phases[1].record.prev_phase_receipt_cid = blob_cid(b"wrong-prev");
    if !matches!(
        validate_chain(&broken_chain),
        Err(PcapError::ChainBroken { .. })
    ) {
        return Err("broken prev_phase_receipt_cid must fail with ChainBroken".to_owned());
    }
    Ok(())
}

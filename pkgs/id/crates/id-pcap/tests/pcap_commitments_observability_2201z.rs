//! Integration tests for `id-pcap` BLAKE3 Merkle commitments, telemetry error
//! codes, wire enum helpers, and structural archive validation.
//!
//! Refs #21453, #25105.

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    MAX_PHASES_CEILING, Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC, PHASE_OBJECT_KIND,
    PcapError, PhaseEntry, PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility,
    blob_cid, canonical_json_bytes, compute_dep_closure_cid, compute_input_bundle_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest, read_archive,
    validate_chain, write_archive,
};

fn build_slot(name: &str, data: &[u8]) -> InputSlot {
    InputSlot {
        slot_name: name.to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility: Visibility::Public,
        blob_cid: blob_cid(data),
        byte_len: data.len() as u64,
        provenance_digest: provenance_digest(br#"{"origin":"lane-c-2201z"}"#),
        plaintext_commitment: None,
    }
}

fn build_two_phase_archive() -> Result<Archive, PcapError> {
    let pipeline_bytes = b"pipeline-manifest-2201z".to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    let run_id = derive_run_id(&pipeline_cid, 1_767_200_000, &[0x22_u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);

    let module_bytes = b"wasm-kernel-2201z".to_vec();
    let records_bytes = b"records-2201z".to_vec();
    let plan_bytes = b"plan-2201z".to_vec();

    let mut blobs = BTreeMap::new();
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);
    blobs.insert(blob_cid(&module_bytes), module_bytes.clone());
    blobs.insert(blob_cid(&records_bytes), records_bytes.clone());
    blobs.insert(blob_cid(&plan_bytes), plan_bytes.clone());

    let dep_cid = compute_dep_closure_cid(&[])?;
    let out_cid =
        compute_output_bundle_cid(&[], &blob_cid(&records_bytes), &blob_cid(&plan_bytes))?;

    let mut phases = Vec::new();
    let mut prev = genesis.clone();
    for index in 0..2_u64 {
        let payload = format!("phase-input-{index}").into_bytes();
        let slot = build_slot("primary", &payload);
        blobs.insert(slot.blob_cid.clone(), payload);
        let slots = vec![slot];
        let input_bundle_cid = compute_input_bundle_cid(&slots)?;
        let record = PhaseRecord {
            schema: SCHEMA.to_owned(),
            run_id: run_id.clone(),
            pipeline_manifest_cid: pipeline_cid.clone(),
            phase_index: index,
            phase_name: format!("stage-{index}"),
            prev_phase_receipt_cid: prev,
            kernel: Kernel {
                purity_level: "pure".to_owned(),
                module_cid: blob_cid(&module_bytes),
                abi: Abi {
                    family: "plaza".to_owned(),
                    version: 1,
                },
                compiler_blake3: "compiler-2201z".to_owned(),
                platform_tree_hash: "platform-2201z".to_owned(),
                used_caps_certified: true,
            },
            runtime_profile: RuntimeProfile {
                profile_id: "strict-v1".to_owned(),
                wasmtime_version: "49.0.7".to_owned(),
                nan_canonicalization: true,
                relaxed_simd: false,
                memory_init_cow: false,
                wasm_threads: false,
                memory_max_bytes: 1 << 26,
                fuel_schedule_version: "v1".to_owned(),
                fuel_limit: 500_000,
                fuel_spent: 128,
            },
            inputs: Inputs {
                input_bundle_cid,
                redaction_mode: RedactionMode::PublicReplayable,
                slots,
            },
            dep_closure_cid: dep_cid.clone(),
            outputs: Outputs {
                output_bundle_cid: out_cid.clone(),
                records_cid: blob_cid(&records_bytes),
                next_phase_plan_cid: blob_cid(&plan_bytes),
                outcome: Outcome::Ok,
            },
        };
        prev = record.phase_record_cid()?;
        phases.push(PhaseEntry {
            record,
            receipts: vec![0x01, 0x02, 0x03],
        });
    }

    Ok(Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id,
            pipeline_manifest_cid: pipeline_cid,
            genesis_anchor_cid: genesis,
            created_at_logical: 1_767_200_000,
            redaction_mode: RedactionMode::PublicReplayable,
            max_phases: 8,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases,
        blobs,
    })
}

#[test]
fn cid_roundtrip_commitments_and_duplicate_slot_rejection() {
    let raw = [0xab_u8; 32];
    let cid = Cid::from_digest(&raw);
    assert_eq!(cid.as_str().len(), 71);
    assert!(cid.as_str().starts_with("blake3:"));
    assert_eq!(cid.digest().ok(), Some(raw));
    assert_eq!(Cid::parse(cid.as_str()).ok(), Some(cid.clone()));

    assert!(matches!(
        Cid::parse("blake3:UPPERCASE"),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse("sha256:0000"),
        Err(PcapError::InvalidCid(_))
    ));

    let s1 = build_slot("alpha", b"one");
    let s2 = build_slot("beta", b"two");
    let fwd = compute_input_bundle_cid(&[s1.clone(), s2.clone()]);
    let rev = compute_input_bundle_cid(&[s2, s1.clone()]);
    assert!(fwd.is_ok());
    assert_eq!(fwd.ok(), rev.ok());
    assert!(matches!(
        compute_input_bundle_cid(&[s1.clone(), s1]),
        Err(PcapError::Duplicate(_))
    ));

    let d1 = DepEntry {
        dep_slot: "d1".to_owned(),
        dep_cid: blob_cid(b"dep-1"),
    };
    let d2 = DepEntry {
        dep_slot: "d2".to_owned(),
        dep_cid: blob_cid(b"dep-2"),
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
        content_type: "text/plain".to_owned(),
        blob_cid: blob_cid(b"out-1"),
        byte_len: 5,
    };
    let rec_cid = blob_cid(b"rec");
    let plan_cid = blob_cid(b"plan");
    assert!(compute_output_bundle_cid(&[o1.clone()], &rec_cid, &plan_cid).is_ok());
    assert!(matches!(
        compute_output_bundle_cid(&[o1.clone(), o1], &rec_cid, &plan_cid),
        Err(PcapError::Duplicate(_))
    ));
}

#[test]
fn telemetry_error_codes_and_enum_wire_helpers_are_stable() {
    assert_eq!(PcapError::BadMagic.code(), "bad_magic");
    assert_eq!(PcapError::TrailingBytes.code(), "trailing_bytes");
    assert_eq!(PcapError::BlobsNotSorted.code(), "blobs_not_sorted");
    assert_eq!(PcapError::Truncated("header").code(), "truncated");
    assert_eq!(
        PcapError::UnsupportedSchema("v0".to_owned()).code(),
        "unsupported_schema"
    );
    assert_eq!(
        PcapError::LimitExceeded("cap".to_owned()).code(),
        "limit_exceeded"
    );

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
fn archive_roundtrip_graph_object_and_structural_guards() {
    let built = build_two_phase_archive();
    assert!(built.is_ok());
    if let Ok(archive) = built {
        assert!(validate_chain(&archive).is_ok());

        let first_record = &archive.phases[0].record;
        let graph_obj = GraphPhaseObject::from_record(first_record);
        assert_eq!(graph_obj.kind, PHASE_OBJECT_KIND);
        assert_eq!(
            graph_obj.prev_phase_receipt_cid,
            first_record.prev_phase_receipt_cid
        );
        assert_eq!(
            graph_obj.body_bytes().ok(),
            canonical_json_bytes(first_record).ok()
        );

        let encoded = write_archive(&archive);
        assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            assert!(bytes.starts_with(PCAP_MAGIC));
            let decoded = read_archive(&bytes);
            assert_eq!(decoded.ok(), Some(archive.clone()));

            let mut with_trailing = bytes.clone();
            with_trailing.push(0x00);
            assert!(matches!(
                read_archive(&with_trailing),
                Err(PcapError::TrailingBytes)
            ));
        }

        assert!(matches!(
            read_archive(b"wrong-magic-prefix-000000000000000000000000000"),
            Err(PcapError::BadMagic)
        ));

        let mut over_ceiling = archive.clone();
        over_ceiling.manifest.max_phases = MAX_PHASES_CEILING + 1;
        assert!(matches!(
            write_archive(&over_ceiling),
            Err(PcapError::LimitExceeded(_))
        ));

        let mut extra_blob = archive.clone();
        let unused = b"unreferenced-extra-blob".to_vec();
        extra_blob.blobs.insert(blob_cid(&unused), unused);
        assert!(matches!(
            write_archive(&extra_blob),
            Err(PcapError::UnreferencedBlob(_))
        ));

        let mut missing_blob = archive;
        let pipeline = missing_blob.manifest.pipeline_manifest_cid.clone();
        missing_blob.blobs.remove(&pipeline);
        assert!(matches!(
            write_archive(&missing_blob),
            Err(PcapError::MissingBlob(_))
        ));
    }
}

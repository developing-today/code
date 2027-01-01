//! Cloud observability, archive guard, and commitment boundary tests for `id-pcap`
//! (Refs #21453).

use std::collections::BTreeMap;

use id_pcap::{
    Abi, Archive, Cid, DepEntry, GraphPhaseObject, HASH_PROFILE, InputSlot, Inputs, Kernel,
    MAX_MANIFEST_BYTES, MAX_PHASES_CEILING, Manifest, Outcome, OutputEntry, Outputs, PCAP_MAGIC,
    PHASE_OBJECT_KIND, PcapError, PhaseEntry, PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA,
    Visibility, blob_cid, canonical_json_bytes, compute_dep_closure_cid, compute_input_bundle_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest, read_archive,
    validate_chain, write_archive,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_slot(
    name: &str,
    blob: &[u8],
    visibility: Visibility,
) -> Result<InputSlot, Box<dyn std::error::Error>> {
    let byte_len = u64::try_from(blob.len())?;
    let plaintext_commitment = if visibility == Visibility::Scoped {
        Some(blob_cid(b"scoped-plaintext-commitment"))
    } else {
        None
    };
    Ok(InputSlot {
        slot_name: name.to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility,
        blob_cid: blob_cid(blob),
        byte_len,
        provenance_digest: provenance_digest(b"{\"origin\":\"cloud-lane-c\"}"),
        plaintext_commitment,
    })
}

fn build_phase(
    run_id: &Cid,
    pipeline_cid: &Cid,
    index: u64,
    prev_cid: &Cid,
    slots: Vec<InputSlot>,
    blobs: &mut BTreeMap<Cid, Vec<u8>>,
) -> Result<PhaseRecord, Box<dyn std::error::Error>> {
    let module_bytes = format!("wasm-module-phase-{index}").into_bytes();
    let records_bytes = format!("records-phase-{index}").into_bytes();
    let plan_bytes = format!("next-plan-phase-{index}").into_bytes();

    let module_cid = blob_cid(&module_bytes);
    let records_cid = blob_cid(&records_bytes);
    let plan_cid = blob_cid(&plan_bytes);

    blobs.insert(module_cid.clone(), module_bytes);
    blobs.insert(records_cid.clone(), records_bytes);
    blobs.insert(plan_cid.clone(), plan_bytes);

    let input_bundle_cid = compute_input_bundle_cid(&slots)?;
    let dep_closure_cid = compute_dep_closure_cid(&[])?;
    let output_bundle_cid = compute_output_bundle_cid(&[], &records_cid, &plan_cid)?;

    Ok(PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline_cid.clone(),
        phase_index: index,
        phase_name: format!("phase-{index}"),
        prev_phase_receipt_cid: prev_cid.clone(),
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid,
            abi: Abi {
                family: "id-kernel".to_owned(),
                version: 1,
            },
            compiler_blake3: "blake3:compiler-v1".to_owned(),
            platform_tree_hash: "blake3:platform-v1".to_owned(),
            used_caps_certified: true,
        },
        runtime_profile: RuntimeProfile {
            profile_id: "strict-v1".to_owned(),
            wasmtime_version: "28.0.0".to_owned(),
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
            slots,
        },
        dep_closure_cid,
        outputs: Outputs {
            output_bundle_cid,
            records_cid,
            next_phase_plan_cid: plan_cid,
            outcome: Outcome::Ok,
        },
    })
}

fn build_two_phase_archive() -> Result<Archive, Box<dyn std::error::Error>> {
    let pipeline_bytes = b"{\"pipeline\":\"cloud-perf-2342z\"}".to_vec();
    let pipeline_cid = blob_cid(&pipeline_bytes);
    let gatherer_key = [0x42u8; 32];
    let run_id = derive_run_id(&pipeline_cid, 1_767_224_520, &gatherer_key);
    let genesis = genesis_anchor_cid(&run_id);

    let mut blobs = BTreeMap::new();
    blobs.insert(pipeline_cid.clone(), pipeline_bytes);

    let slot_a_bytes = b"alpha-input".to_vec();
    let slot_b_bytes = b"beta-input".to_vec();
    blobs.insert(blob_cid(&slot_a_bytes), slot_a_bytes.clone());
    blobs.insert(blob_cid(&slot_b_bytes), slot_b_bytes.clone());

    let p0 = build_phase(
        &run_id,
        &pipeline_cid,
        0,
        &genesis,
        vec![
            make_slot("z_slot", &slot_b_bytes, Visibility::Public)?,
            make_slot("a_slot", &slot_a_bytes, Visibility::Public)?,
        ],
        &mut blobs,
    )?;
    let p0_cid = p0.phase_record_cid()?;

    let p1 = build_phase(
        &run_id,
        &pipeline_cid,
        1,
        &p0_cid,
        vec![make_slot("a_slot", &slot_a_bytes, Visibility::Public)?],
        &mut blobs,
    )?;

    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        run_id,
        pipeline_manifest_cid: pipeline_cid,
        genesis_anchor_cid: genesis,
        created_at_logical: 1_767_224_520,
        redaction_mode: RedactionMode::PublicReplayable,
        max_phases: 8,
        hash_profile: HASH_PROFILE.to_owned(),
    };

    Ok(Archive {
        manifest,
        phases: vec![
            PhaseEntry {
                record: p0,
                receipts: b"receipt-frame-0".to_vec(),
            },
            PhaseEntry {
                record: p1,
                receipts: b"receipt-frame-1".to_vec(),
            },
        ],
        blobs,
    })
}

#[test]
fn pcap_error_codes_are_stable_snake_case_labels() {
    let cid = blob_cid(b"sample");
    let cases = [
        (PcapError::InvalidCid("bad".to_owned()), "invalid_cid"),
        (PcapError::MalformedJson("eof".to_owned()), "malformed_json"),
        (PcapError::BadMagic, "bad_magic"),
        (PcapError::Truncated("magic"), "truncated"),
        (PcapError::TrailingBytes, "trailing_bytes"),
        (PcapError::LimitExceeded("max".to_owned()), "limit_exceeded"),
        (
            PcapError::UnsupportedSchema("v2".to_owned()),
            "unsupported_schema",
        ),
        (
            PcapError::BlobDigestMismatch(cid.clone()),
            "blob_digest_mismatch",
        ),
        (PcapError::MissingBlob(cid.clone()), "missing_blob"),
        (
            PcapError::UnreferencedBlob(cid.clone()),
            "unreferenced_blob",
        ),
        (PcapError::BlobsNotSorted, "blobs_not_sorted"),
        (
            PcapError::ChainBroken {
                phase: 1,
                detail: "mismatch".to_owned(),
            },
            "chain_broken",
        ),
        (
            PcapError::CommitmentMismatch {
                what: "genesis_anchor_cid",
                recorded: cid.clone(),
                recomputed: cid,
            },
            "commitment_mismatch",
        ),
        (PcapError::Duplicate("slot".to_owned()), "duplicate"),
    ];

    for (err, expected) in cases {
        assert_eq!(err.code(), expected);
    }
}

#[test]
fn cid_parse_and_digest_roundtrip_and_reject_malformed_inputs() -> TestResult {
    let digest = [0xabu8; 32];
    let cid = Cid::from_digest(&digest);
    assert_eq!(cid.as_str().len(), 71);
    assert_eq!(cid.digest()?, digest);
    assert_eq!(Cid::parse(cid.as_str())?, cid);

    let uppercase = cid.as_str().to_ascii_uppercase();
    assert!(matches!(
        Cid::parse(&uppercase),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse("sha256:0000000000000000000000000000000000000000000000000000000000000000"),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse("blake3:1234"),
        Err(PcapError::InvalidCid(_))
    ));
    assert!(matches!(
        Cid::parse("blake3:zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
        Err(PcapError::InvalidCid(_))
    ));
    Ok(())
}

#[test]
fn enum_wire_names_predicates_and_display_stay_aligned() {
    assert_eq!(
        RedactionMode::PublicReplayable.as_str(),
        "public_replayable"
    );
    assert!(!RedactionMode::PublicReplayable.is_scoped());
    assert_eq!(
        format!("{}", RedactionMode::ScopedReplayable),
        "scoped_replayable"
    );
    assert!(RedactionMode::ScopedReplayable.is_scoped());

    assert_eq!(Visibility::Public.as_str(), "public");
    assert!(Visibility::Public.is_public());
    assert_eq!(Visibility::RedactedFields.as_str(), "redacted_fields");
    assert!(!Visibility::RedactedFields.is_public());
    assert_eq!(format!("{}", Visibility::Scoped), "scoped");
    assert!(!Visibility::Scoped.is_public());

    assert_eq!(Outcome::Ok.as_str(), "ok");
    assert!(Outcome::Ok.is_ok());
    assert_eq!(Outcome::Trapped.as_str(), "trapped");
    assert!(!Outcome::Trapped.is_ok());
    assert_eq!(format!("{}", Outcome::Rejected), "rejected");
    assert!(!Outcome::Rejected.is_ok());
}

#[test]
fn commitments_are_order_independent_and_reject_duplicate_slots() -> TestResult {
    let s1 = make_slot("alpha", b"one", Visibility::Public)?;
    let s2 = make_slot("beta", b"two", Visibility::Scoped)?;
    let cid_ab = compute_input_bundle_cid(&[s1.clone(), s2.clone()])?;
    let cid_ba = compute_input_bundle_cid(&[s2, s1.clone()])?;
    assert_eq!(cid_ab, cid_ba);
    assert!(matches!(
        compute_input_bundle_cid(&[s1.clone(), s1]),
        Err(PcapError::Duplicate(_))
    ));

    let d1 = DepEntry {
        dep_slot: "dep_a".to_owned(),
        dep_cid: blob_cid(b"da"),
    };
    let d2 = DepEntry {
        dep_slot: "dep_b".to_owned(),
        dep_cid: blob_cid(b"db"),
    };
    assert_eq!(
        compute_dep_closure_cid(&[d1.clone(), d2.clone()])?,
        compute_dep_closure_cid(&[d2, d1.clone()])?
    );
    assert!(matches!(
        compute_dep_closure_cid(&[d1.clone(), d1]),
        Err(PcapError::Duplicate(_))
    ));

    let o1 = OutputEntry {
        out_slot: "out_a".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: blob_cid(b"oa"),
        byte_len: 2,
    };
    let o2 = OutputEntry {
        out_slot: "out_b".to_owned(),
        content_type: "application/json".to_owned(),
        blob_cid: blob_cid(b"ob"),
        byte_len: 2,
    };
    let rec = blob_cid(b"rec");
    let plan = blob_cid(b"plan");
    assert_eq!(
        compute_output_bundle_cid(&[o1.clone(), o2.clone()], &rec, &plan)?,
        compute_output_bundle_cid(&[o2, o1.clone()], &rec, &plan)?
    );
    assert!(matches!(
        compute_output_bundle_cid(&[o1.clone(), o1], &rec, &plan),
        Err(PcapError::Duplicate(_))
    ));
    Ok(())
}

#[test]
fn multi_phase_archive_roundtrips_and_enforces_reader_and_chain_guards() -> TestResult {
    let archive = build_two_phase_archive()?;
    let encoded = write_archive(&archive)?;
    let decoded = read_archive(&encoded)?;
    assert_eq!(decoded, archive);

    let graph_obj = GraphPhaseObject::from_record(&archive.phases[0].record);
    assert_eq!(graph_obj.kind, PHASE_OBJECT_KIND);
    assert_eq!(
        graph_obj.body_bytes()?,
        canonical_json_bytes(&archive.phases[0].record)?
    );

    // Trailing bytes are rejected.
    let mut with_trailing = encoded.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        read_archive(&with_trailing),
        Err(PcapError::TrailingBytes)
    ));

    // Truncated archive is rejected.
    assert!(matches!(
        read_archive(&encoded[..PCAP_MAGIC.len() + 2]),
        Err(PcapError::Truncated(_))
    ));

    // Bad magic is rejected.
    let mut bad_magic = encoded;
    bad_magic[0] ^= 0xff;
    assert!(matches!(read_archive(&bad_magic), Err(PcapError::BadMagic)));

    // Manifest length guard triggers before allocating oversized buffers.
    let mut oversized_manifest = Vec::from(PCAP_MAGIC);
    let over_limit = u32::try_from(MAX_MANIFEST_BYTES + 1)?;
    oversized_manifest.extend_from_slice(&over_limit.to_le_bytes());
    assert!(matches!(
        read_archive(&oversized_manifest),
        Err(PcapError::LimitExceeded(_))
    ));

    // Hard phase ceiling is enforced in validate_chain.
    let mut over_phases = archive.clone();
    over_phases.manifest.max_phases = MAX_PHASES_CEILING + 1;
    assert!(matches!(
        validate_chain(&over_phases),
        Err(PcapError::LimitExceeded(_))
    ));

    // Tampered genesis anchor fails with CommitmentMismatch.
    let mut bad_genesis = archive.clone();
    bad_genesis.manifest.genesis_anchor_cid = blob_cid(b"wrong-genesis");
    assert!(matches!(
        validate_chain(&bad_genesis),
        Err(PcapError::CommitmentMismatch {
            what: "genesis_anchor_cid",
            ..
        })
    ));

    // Missing and unreferenced blobs are rejected by write_archive.
    let mut missing_blob = archive.clone();
    missing_blob
        .blobs
        .remove(&archive.manifest.pipeline_manifest_cid);
    assert!(matches!(
        write_archive(&missing_blob),
        Err(PcapError::MissingBlob(_))
    ));

    let mut extra_blob = archive;
    let unref = b"unreferenced-blob".to_vec();
    extra_blob.blobs.insert(blob_cid(&unref), unref);
    assert!(matches!(
        write_archive(&extra_blob),
        Err(PcapError::UnreferencedBlob(_))
    ));
    Ok(())
}

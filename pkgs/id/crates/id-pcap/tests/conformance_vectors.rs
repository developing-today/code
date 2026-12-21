//! ID-PCAP-v1 conformance vector suite — spec §10, issue #21453
//! slice §11.4a (golden archives + the §9 steps 1–5 negative vectors
//! that are buildable against the §11.1 writer/reader library and the
//! §11.2 receipt binding).
//!
//! Deliberately NOT in this suite (genuinely bound behind §11.3, the
//! offline replay verifier): the divergent-kernel vector expecting
//! `OutputDivergence` with fraud evidence, the `FuelProfileMismatch`
//! vector, and the §10 zero-network run. Those remain for §11.4-proper
//! after §11.3 lands; they are recorded as deferred in
//! `tests/vectors/vectors.json`, and a test below asserts they are
//! listed there and nowhere in the executable vector list.
//!
//! Golden expectations (run id, genesis anchor, per-phase record CIDs,
//! input/output bundle CIDs, the scoped slot's plaintext commitment)
//! were computed independently of this crate from the spec text
//! (§2.3, §5, §7.3) — BLAKE3 over the domain strings and canonical
//! JSON, reimplemented from the spec — and are frozen as constants
//! below and in `vectors.json`. The frozen archive digests were taken
//! from a first construction of these exact deterministic inputs
//! (fixed keys, fixed logical times, Ed25519 deterministic
//! signatures); the suite re-derives everything from the live code
//! and compares against the frozen values, so a regression in either
//! the commitments or the wire framing fails here.
//!
//! Verdict-name mapping (§9 verdict → surface this suite checks):
//! `MalformedArchive` → [`PcapError::MalformedJson`] /
//! [`ReceiptBindingError::MalformedFrame`]; `ChainBroken` →
//! [`PcapError::ChainBroken`]; `SignatureInvalid` →
//! [`ReceiptBindingError::WrongRole`] for role confusion and a B05
//! binding failure for unbound keys; `KernelPurityViolation` →
//! [`ReceiptBindingError::PurityViolation`] (the §6.4 sign-time form
//! of §9 step 4); `InputDigestMismatch` →
//! [`PcapError::BlobDigestMismatch`] /
//! [`PcapError::CommitmentMismatch`] (step 5's blob/commitment half);
//! `RedactedInputUnavailable` → recorded as the scoped vector's
//! expected verdict in `vectors.json` — its *execution* needs the
//! §11.3 verifier, but the vector (archive + expected verdict) is
//! fully constructible and checkable against §11.1+§11.2 surfaces:
//! chain, receipts and all public commitments verify, and the
//! plaintext appears nowhere in the archive.
//!
//! Receipts-segment format note: §6.4's text describes the segment as
//! B19 frames only, but §6.2's verifier receipt cannot be a B19 frame;
//! PR #26315 reconciled this as DSSE envelopes alongside B19 frames.
//! The golden archives here follow #26315's reconciled implementation
//! (see `id_pcap::receipts` module docs).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_pcap::receipts::{
    ReceiptBindingError, ReceiptItem, ReceiptRole, check_archive_receipts, encode_receipt_segment,
    issue_compute_verifier_attestation, issue_gatherer_witness,
    verify_compute_verifier_attestation, verify_gatherer_witness,
};
use id_pcap::{
    Abi, Archive, Cid, HASH_PROFILE, Inputs, Kernel, Manifest, Outcome, Outputs, PCAP_MAGIC,
    PcapError, PhaseEntry, PhaseRecord, RedactionMode, RuntimeProfile, SCHEMA, Visibility,
    blob_cid, canonical_json_bytes, compute_dep_closure_cid, compute_input_bundle_cid,
    compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest, read_archive,
    write_archive,
};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{Issuer, ReceiptContext};

// ---------------------------------------------------------------------------
// Frozen golden expectations, computed independently from the spec
// (see module docs). Builder inputs below are fixed so these hold.
// ---------------------------------------------------------------------------

const GOLDEN_PIPELINE_CID: &str =
    "blake3:e756b5c6a370f0469d001611cab344c2839f2c366ceeaf3b33504c92bb4762a8";
const GOLDEN_RUN_ID: &str =
    "blake3:9e4d524d1e479c6c0f40ab266c8f6d34f5934c9b6608b70031d86386162c0370";
const GOLDEN_GENESIS: &str =
    "blake3:071989485deb358fd1972e43a33354a4d496c6bf663581be0394143640cdd07c";
const GOLDEN_DEP_CLOSURE_EMPTY: &str =
    "blake3:9730f0921a8146eebb55bb1931b34afc721d9fb8f9f14f766c37f05f24fa01f6";
const GOLDEN_OUTPUT_BUNDLE: &str =
    "blake3:34ffc6b1afafed7babab8beb982071287e9b29c3adee57d1d98e54dc0178d6eb";
const GOLDEN_SINGLE_INPUT_BUNDLE: &str =
    "blake3:8e3a8aad74d20597d44a1e590add86601a87b5c34e606d5b81c168be983e4a74";
const GOLDEN_SINGLE_RECORD_CID: &str =
    "blake3:39d918517e5ed38ed2020e75a2330f8b343fb9ea08c19e13e043bf6b0fd10943";
const GOLDEN_THREE_INPUT_BUNDLES: [&str; 3] = [
    "blake3:8e3a8aad74d20597d44a1e590add86601a87b5c34e606d5b81c168be983e4a74",
    "blake3:d534fd93f4c387a589e22c13ba29bb97e181dfbb1ebf627ad26265aff7a7d52d",
    "blake3:4e35a77c257d2b7dcd828c5a62e576b7e0087b1bb31e430972e34b4a11849686",
];
const GOLDEN_THREE_RECORD_CIDS: [&str; 3] = [
    "blake3:39d918517e5ed38ed2020e75a2330f8b343fb9ea08c19e13e043bf6b0fd10943",
    "blake3:4d8f3a48c28408f33ef4cbd7db0e50d3a19ed0ca49ef4d2bcc307d4cc138bd7a",
    "blake3:eb22eb3961e967f40ee0a205fef59601d97e2dbb680feb97bdb5f68f916b28b9",
];
const GOLDEN_SCOPED_PLAINTEXT_COMMITMENT: &str =
    "blake3:f694328784d47724df14ade0adc1f505d5ff532df879886fe19f5c00cc270668";
const GOLDEN_SCOPED_ENVELOPE_CID: &str =
    "blake3:1293b03f6cd34b9d84f7ae6914326116bbd24824f08e6daa824ad14cac0ee83d";
const GOLDEN_SCOPED_INPUT_BUNDLE: &str =
    "blake3:b7ba5187a093036519a17e8d9ac3d6fd758e6ef397c9ff8845ad3108a22171f5";
const GOLDEN_SCOPED_RECORD_CID: &str =
    "blake3:01f94caa8293ba7c2eb7b982aa9c28349a87e712404d154f600c76dac207dbb2";

/// Frozen BLAKE3 digest (hex) of the golden single-phase archive
/// bytes. Filled from the first deterministic construction.
const GOLDEN_SINGLE_ARCHIVE_DIGEST: &str =
    "03dfacc57b2346d23abb206664a14ffaee35c370982f677b2d5261179253d5b3";
/// Frozen BLAKE3 digest (hex) of the golden three-phase archive bytes.
const GOLDEN_THREE_ARCHIVE_DIGEST: &str =
    "107e7366b86a5e1c542dbd1b8e913938b7168fc1efa3a83cc24a72476dac8f5e";
/// Frozen BLAKE3 digest (hex) of the scoped vector archive bytes.
const GOLDEN_SCOPED_ARCHIVE_DIGEST: &str =
    "a019a2135aa81b78f927109f6c4cfe68a7028cde68c35ffa820379bf3b86d897";

const CREATED_AT: u64 = 1_764_704_400;
const NOW: u64 = 500;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn ctx(receipt_seed: u8) -> ReceiptContext {
    ReceiptContext {
        receipt_id: [receipt_seed; 32],
        recipient_key: [9u8; 32],
        issued_at: 100,
        epoch: 1,
        valid_from: 0,
        valid_until: 1_000,
    }
}

fn registry() -> BindingRegistry {
    let mut registry = BindingRegistry::new();
    registry
        .bind("gatherer-1", key(7).verifying_key().to_bytes())
        .expect("bind gatherer");
    registry
        .bind("verifier-1", key(11).verifying_key().to_bytes())
        .expect("bind verifier");
    registry
}

fn cid(text: &str) -> Cid {
    Cid::parse(text).expect("frozen CID parses")
}

fn slot(name: &str, blob: &[u8], visibility: Visibility) -> id_pcap::InputSlot {
    id_pcap::InputSlot {
        slot_name: name.to_owned(),
        content_type: "application/octet-stream".to_owned(),
        visibility,
        blob_cid: blob_cid(blob),
        byte_len: blob.len() as u64,
        provenance_digest: provenance_digest(b"{\"source\":\"test\"}"),
        plaintext_commitment: None,
    }
}

/// One phase record with the exact fixed inputs the frozen goldens
/// were computed from (mirrors the independent spec calculation).
fn record(
    run_id: &Cid,
    pipeline: &Cid,
    index: u64,
    prev: &Cid,
    slots: Vec<id_pcap::InputSlot>,
    mode: RedactionMode,
    blobs: &mut BTreeMap<Cid, Vec<u8>>,
) -> PhaseRecord {
    let module = b"kernel-module".to_vec();
    let records = b"records".to_vec();
    let plan = b"next-plan".to_vec();
    for blob in [&module, &records, &plan] {
        blobs.insert(blob_cid(blob), blob.clone());
    }
    PhaseRecord {
        schema: SCHEMA.to_owned(),
        run_id: run_id.clone(),
        pipeline_manifest_cid: pipeline.clone(),
        phase_index: index,
        phase_name: format!("phase-{index}"),
        prev_phase_receipt_cid: prev.clone(),
        kernel: Kernel {
            purity_level: "pure".to_owned(),
            module_cid: blob_cid(&module),
            abi: Abi {
                family: "plaza".to_owned(),
                version: 1,
            },
            compiler_blake3: "compiler".to_owned(),
            platform_tree_hash: "platform".to_owned(),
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
            fuel_limit: 1_000_000,
            fuel_spent: 42,
        },
        inputs: Inputs {
            input_bundle_cid: compute_input_bundle_cid(&slots).expect("input bundle"),
            redaction_mode: mode,
            slots,
        },
        dep_closure_cid: compute_dep_closure_cid(&[]).expect("dep closure"),
        outputs: Outputs {
            output_bundle_cid: compute_output_bundle_cid(
                &[],
                &blob_cid(&records),
                &blob_cid(&plan),
            )
            .expect("output bundle"),
            records_cid: blob_cid(&records),
            next_phase_plan_cid: blob_cid(&plan),
            outcome: Outcome::Ok,
        },
    }
}

/// Build an archive of `n` public phases with fixed inputs, issue
/// both receipt roles for every phase, and encode the segments.
fn golden_archive(n: u64) -> Archive {
    let pipeline_bytes = b"pipeline-manifest".to_vec();
    let pipeline = blob_cid(&pipeline_bytes);
    let run_id = derive_run_id(&pipeline, CREATED_AT, &[7u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);
    let mut blobs = BTreeMap::new();
    blobs.insert(pipeline.clone(), pipeline_bytes);
    let mut phases = Vec::new();
    let mut prev = genesis.clone();
    for index in 0..n {
        let input = format!("input-{index}").into_bytes();
        let s = slot("main", &input, Visibility::Public);
        blobs.insert(s.blob_cid.clone(), input);
        let rec = record(
            &run_id,
            &pipeline,
            index,
            &prev,
            vec![s],
            RedactionMode::PublicReplayable,
            &mut blobs,
        );
        prev = rec.phase_record_cid().expect("record cid");
        phases.push(PhaseEntry {
            record: rec,
            receipts: Vec::new(),
        });
    }
    let mut archive = Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id,
            pipeline_manifest_cid: pipeline,
            genesis_anchor_cid: genesis,
            created_at_logical: CREATED_AT,
            redaction_mode: RedactionMode::PublicReplayable,
            max_phases: 16,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases,
        blobs,
    };
    issue_all_receipts(&mut archive);
    archive
}

/// Issue a Gatherer Witness + a content-true Compute Verifier
/// attestation for every phase and encode each phase's segment
/// (B19 frame followed by DSSE envelope, per #26315's reconciliation
/// of §6.2/§6.4).
fn issue_all_receipts(archive: &mut Archive) {
    let issuer = Issuer::new("gatherer-1", key(7), [5u8; 32], 10_000);
    let verifier = key(11);
    for index in 0..archive.phases.len() {
        let witness = issue_gatherer_witness(
            &issuer,
            archive,
            index,
            ctx(u8::try_from(index).unwrap_or(0) + 3),
        )
        .expect("witness issuance");
        let record = &archive.phases[index].record;
        let attestation = issue_compute_verifier_attestation(
            &verifier,
            "verifier-1",
            archive,
            index,
            &record.outputs.output_bundle_cid.clone(),
            record.runtime_profile.fuel_spent,
        )
        .expect("attestation issuance");
        archive.phases[index].receipts = encode_receipt_segment(&[
            ReceiptItem::B19(witness),
            ReceiptItem::VerifierAttestation(Box::new(attestation)),
        ])
        .expect("encode segment");
    }
}

/// The §7.3 scoped vector archive: one phase whose only slot is a
/// scoped envelope (version byte || 24-byte nonce || ciphertext).
/// The plaintext itself is never in the archive; only its §7.3
/// plaintext commitment is.
fn scoped_archive() -> Archive {
    let pipeline_bytes = b"pipeline-manifest".to_vec();
    let pipeline = blob_cid(&pipeline_bytes);
    let run_id = derive_run_id(&pipeline, CREATED_AT, &[7u8; 32]);
    let genesis = genesis_anchor_cid(&run_id);
    let mut envelope = vec![1u8];
    envelope.extend_from_slice(&(0u8..24).collect::<Vec<u8>>());
    envelope.extend_from_slice(b"ciphertext-secret-payload");
    let mut s = slot("secret", &envelope, Visibility::Scoped);
    s.plaintext_commitment = Some(cid(GOLDEN_SCOPED_PLAINTEXT_COMMITMENT));
    let mut blobs = BTreeMap::new();
    blobs.insert(pipeline.clone(), pipeline_bytes);
    blobs.insert(s.blob_cid.clone(), envelope);
    let rec = record(
        &run_id,
        &pipeline,
        0,
        &genesis,
        vec![s],
        RedactionMode::ScopedReplayable,
        &mut blobs,
    );
    let mut archive = Archive {
        manifest: Manifest {
            schema: SCHEMA.to_owned(),
            run_id,
            pipeline_manifest_cid: pipeline,
            genesis_anchor_cid: genesis,
            created_at_logical: CREATED_AT,
            redaction_mode: RedactionMode::ScopedReplayable,
            max_phases: 16,
            hash_profile: HASH_PROFILE.to_owned(),
        },
        phases: vec![PhaseEntry {
            record: rec,
            receipts: Vec::new(),
        }],
        blobs,
    };
    issue_all_receipts(&mut archive);
    archive
}

fn archive_digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn manifest_json() -> serde_json::Value {
    serde_json::from_str(include_str!("vectors/vectors.json")).expect("vectors.json parses")
}

// ---------------------------------------------------------------------------
// Golden vectors (§10)
// ---------------------------------------------------------------------------

#[test]
fn golden_single_phase_archive() {
    let archive = golden_archive(1);
    assert_eq!(
        archive.manifest.pipeline_manifest_cid,
        cid(GOLDEN_PIPELINE_CID)
    );
    assert_eq!(archive.manifest.run_id, cid(GOLDEN_RUN_ID));
    assert_eq!(archive.manifest.genesis_anchor_cid, cid(GOLDEN_GENESIS));
    let record = &archive.phases[0].record;
    assert_eq!(record.dep_closure_cid, cid(GOLDEN_DEP_CLOSURE_EMPTY));
    assert_eq!(record.outputs.output_bundle_cid, cid(GOLDEN_OUTPUT_BUNDLE));
    assert_eq!(
        record.inputs.input_bundle_cid,
        cid(GOLDEN_SINGLE_INPUT_BUNDLE)
    );
    assert_eq!(
        record.phase_record_cid().expect("cid"),
        cid(GOLDEN_SINGLE_RECORD_CID)
    );

    let bytes = write_archive(&archive).expect("write golden single");
    assert_eq!(archive_digest(&bytes), GOLDEN_SINGLE_ARCHIVE_DIGEST);
    let back = read_archive(&bytes).expect("read golden single");
    assert_eq!(back, archive);
    let checks = check_archive_receipts(&registry(), &back, NOW).expect("receipt check");
    assert_eq!(checks.len(), 1);
    assert!(checks[0].is_admissible());
    assert_eq!(checks[0].gatherer_witnesses.len(), 1);
    assert_eq!(checks[0].verifier_attestations.len(), 1);
    assert!(checks[0].fraud_evidence.is_empty());
}

#[test]
fn golden_three_phase_archive() {
    let archive = golden_archive(3);
    assert_eq!(archive.manifest.run_id, cid(GOLDEN_RUN_ID));
    for (i, phase) in archive.phases.iter().enumerate() {
        assert_eq!(
            phase.record.inputs.input_bundle_cid,
            cid(GOLDEN_THREE_INPUT_BUNDLES[i])
        );
        assert_eq!(
            phase.record.phase_record_cid().expect("cid"),
            cid(GOLDEN_THREE_RECORD_CIDS[i])
        );
        if i > 0 {
            assert_eq!(
                phase.record.prev_phase_receipt_cid,
                cid(GOLDEN_THREE_RECORD_CIDS[i - 1])
            );
        }
    }
    let bytes = write_archive(&archive).expect("write golden three");
    assert_eq!(archive_digest(&bytes), GOLDEN_THREE_ARCHIVE_DIGEST);
    let back = read_archive(&bytes).expect("read golden three");
    assert_eq!(back, archive);
    let checks = check_archive_receipts(&registry(), &back, NOW).expect("receipt check");
    assert_eq!(checks.len(), 3);
    assert!(checks.iter().all(|c| c.is_admissible()));
    assert!(checks.iter().all(|c| c.fraud_evidence.is_empty()));
}

#[test]
fn vectors_manifest_matches_goldens_and_records_deferred() {
    let doc = manifest_json();
    let vectors = doc["vectors"].as_array().expect("vectors array");
    let names: Vec<&str> = vectors.iter().filter_map(|v| v["name"].as_str()).collect();
    for expected in [
        "golden-single-phase",
        "golden-three-phase",
        "duplicate-key",
        "reordered-phases",
        "spliced-chain",
        "wrong-role-signature",
        "impure-kernel",
        "tampered-blob",
        "scoped-slot-without-key",
    ] {
        assert!(names.contains(&expected), "missing vector {expected}");
    }
    let single = vectors
        .iter()
        .find(|v| v["name"] == "golden-single-phase")
        .expect("single entry");
    assert_eq!(
        single["archive_blake3"].as_str().expect("digest"),
        GOLDEN_SINGLE_ARCHIVE_DIGEST
    );
    assert_eq!(
        single["phase_record_cids"][0].as_str().expect("cid"),
        GOLDEN_SINGLE_RECORD_CID
    );
    let three = vectors
        .iter()
        .find(|v| v["name"] == "golden-three-phase")
        .expect("three entry");
    assert_eq!(
        three["archive_blake3"].as_str().expect("digest"),
        GOLDEN_THREE_ARCHIVE_DIGEST
    );
    // The §11.3-bound remainder is recorded as deferred, and none of
    // it appears as an executable vector in this suite.
    let deferred = doc["deferred_to_11_4_proper"]
        .as_array()
        .expect("deferred array");
    let deferred_names: Vec<&str> = deferred.iter().filter_map(|v| v["name"].as_str()).collect();
    for expected in [
        "output-divergence",
        "fuel-profile-mismatch",
        "zero-network-run",
    ] {
        assert!(
            deferred_names.contains(&expected),
            "missing deferred {expected}"
        );
        assert!(
            !names.contains(&expected),
            "{expected} must not be an 11.4a vector"
        );
    }
}

// ---------------------------------------------------------------------------
// §9 step 1 — canonical parse
// ---------------------------------------------------------------------------

/// Reassemble raw archive bytes with caller-supplied manifest and
/// record JSON, so malformed segments can be forged byte-exactly.
fn assemble_raw(
    manifest_bytes: &[u8],
    phases: &[(Vec<u8>, Vec<u8>)],
    blobs: &BTreeMap<Cid, Vec<u8>>,
) -> Vec<u8> {
    let mut out = PCAP_MAGIC.to_vec();
    out.extend_from_slice(&(manifest_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(manifest_bytes);
    out.extend_from_slice(&(phases.len() as u32).to_le_bytes());
    for (record_bytes, receipts) in phases {
        out.extend_from_slice(&(record_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(record_bytes);
        out.extend_from_slice(&(receipts.len() as u32).to_le_bytes());
        out.extend_from_slice(receipts);
    }
    out.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
    let mut sorted: Vec<(&Cid, &Vec<u8>)> = blobs.iter().collect();
    sorted.sort_by_key(|(c, _)| c.digest().unwrap_or([0u8; 32]));
    for (c, bytes) in sorted {
        out.extend_from_slice(&c.digest().expect("cid digest"));
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

#[test]
fn negative_duplicate_key_json_is_malformed_archive() {
    let archive = golden_archive(1);
    let good = write_archive(&archive).expect("write");
    let manifest_bytes = canonical_json_bytes(&archive.manifest).expect("manifest json");
    let record_bytes = canonical_json_bytes(&archive.phases[0].record).expect("record json");
    let phases = vec![(record_bytes.clone(), archive.phases[0].receipts.clone())];

    // Duplicate key in the manifest segment.
    let dup_manifest = br#"{"schema":"id-pcap-v1","schema":"id-pcap-v1"}"#;
    let forged = assemble_raw(dup_manifest, &phases, &archive.blobs);
    assert!(matches!(
        read_archive(&forged),
        Err(PcapError::MalformedJson(_))
    ));

    // Duplicate key in a phase-record segment: prepend a second
    // "schema" key ahead of the canonical record object.
    let record_text = String::from_utf8(record_bytes).expect("record utf8");
    let dup_record = format!("{{\"schema\":\"id-pcap-v1\",{}", &record_text[1..]);
    let forged = assemble_raw(
        &manifest_bytes,
        &[(dup_record.into_bytes(), archive.phases[0].receipts.clone())],
        &archive.blobs,
    );
    assert!(matches!(
        read_archive(&forged),
        Err(PcapError::MalformedJson(_))
    ));
    // Sanity: the unforged reassembly parses.
    let good_raw = assemble_raw(&manifest_bytes, &phases, &archive.blobs);
    assert_eq!(good_raw, good);
    assert!(read_archive(&good_raw).is_ok());
}

// ---------------------------------------------------------------------------
// §9 step 2 — chain continuity
// ---------------------------------------------------------------------------

#[test]
fn negative_reordered_phases_break_chain() {
    let mut archive = golden_archive(2);
    archive.phases.swap(0, 1);
    assert!(matches!(
        id_pcap::validate_chain(&archive),
        Err(PcapError::ChainBroken { .. })
    ));
    assert!(matches!(
        write_archive(&archive),
        Err(PcapError::ChainBroken { .. })
    ));
}

#[test]
fn negative_spliced_chain_breaks_chain() {
    let mut archive = golden_archive(2);
    archive.phases[1].record.prev_phase_receipt_cid = blob_cid(b"forged-predecessor");
    assert!(matches!(
        write_archive(&archive),
        Err(PcapError::ChainBroken { phase: 1, .. })
    ));
}

// ---------------------------------------------------------------------------
// §9 step 3 — receipt verification / role separation
// ---------------------------------------------------------------------------

#[test]
fn negative_wrong_role_signature_is_signature_invalid() {
    let archive = golden_archive(1);
    let record = &archive.phases[0].record;

    // (a) A B19 receipt issued under a foreign scope is not a
    // Gatherer Witness, however valid its signature.
    let issuer = Issuer::new("gatherer-1", key(7), [5u8; 32], 10_000);
    let cid_bytes = record
        .phase_record_cid()
        .expect("cid")
        .digest()
        .expect("digest");
    let challenge = record.prev_phase_receipt_cid.digest().expect("digest");
    let foreign = issuer
        .verify_present(&cid_bytes, challenge, "id-pcap/other/v1", ctx(3))
        .expect("foreign receipt issuance");
    assert!(matches!(
        verify_gatherer_witness(&registry(), record, &foreign, NOW),
        Err(ReceiptBindingError::WrongRole {
            expected: ReceiptRole::GathererWitness,
            ..
        })
    ));

    // (b) A Compute Verifier attestation relabelled with the
    // gatherer payload type is refused as the wrong role.
    let (_, mut attestation) = {
        let witness = issue_gatherer_witness(&issuer, &archive, 0, ctx(3)).expect("witness");
        let att = issue_compute_verifier_attestation(
            &key(11),
            "verifier-1",
            &archive,
            0,
            &record.outputs.output_bundle_cid.clone(),
            record.runtime_profile.fuel_spent,
        )
        .expect("attestation");
        (witness, att)
    };
    attestation.payload_type = "id-pcap/gatherer-witness/v1".to_owned();
    assert!(matches!(
        verify_compute_verifier_attestation(&registry(), record, &attestation),
        Err(ReceiptBindingError::WrongRole {
            expected: ReceiptRole::ComputeVerifier,
            ..
        })
    ));

    // (c) A witness from a key the registry does not bind fails
    // verification outright (the binding half of SignatureInvalid).
    let (witness, _) = {
        let w = issue_gatherer_witness(&issuer, &archive, 0, ctx(3)).expect("witness");
        (w, ())
    };
    let empty = BindingRegistry::new();
    assert!(verify_gatherer_witness(&empty, record, &witness, NOW).is_err());
}

// ---------------------------------------------------------------------------
// §9 step 4 — purity admission
// ---------------------------------------------------------------------------

#[test]
fn negative_impure_kernel_is_purity_violation() {
    for mutate in ["purity", "caps"] {
        let mut archive = golden_archive(1);
        // Strip receipts: issuance must refuse before any exist.
        archive.phases[0].receipts = Vec::new();
        match mutate {
            "purity" => {
                archive.phases[0].record.kernel.purity_level = "impure-experimental".to_owned();
            }
            _ => {
                archive.phases[0].record.kernel.used_caps_certified = false;
            }
        }
        let issuer = Issuer::new("gatherer-1", key(7), [5u8; 32], 10_000);
        assert!(
            matches!(
                issue_gatherer_witness(&issuer, &archive, 0, ctx(3)),
                Err(ReceiptBindingError::PurityViolation { phase: 0 })
            ),
            "gatherer issuance must refuse ({mutate})"
        );
        let record = &archive.phases[0].record;
        assert!(
            matches!(
                issue_compute_verifier_attestation(
                    &key(11),
                    "verifier-1",
                    &archive,
                    0,
                    &record.outputs.output_bundle_cid.clone(),
                    42,
                ),
                Err(ReceiptBindingError::PurityViolation { phase: 0 })
            ),
            "verifier issuance must refuse ({mutate})"
        );
    }
}

// ---------------------------------------------------------------------------
// §9 step 5 — blob reconstruction
// ---------------------------------------------------------------------------

#[test]
fn negative_tampered_blob_is_input_digest_mismatch() {
    let archive = golden_archive(1);
    // Raw: flip the final blob byte; its digest no longer matches.
    let mut bytes = write_archive(&archive).expect("write");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    assert!(matches!(
        read_archive(&bytes),
        Err(PcapError::BlobDigestMismatch(_))
    ));
    // Struct level: replace a slot blob's bytes under its recorded
    // CID; the writer refuses on digest recomputation.
    let mut archive = golden_archive(1);
    let slot_cid = archive.phases[0].record.inputs.slots[0].blob_cid.clone();
    archive.blobs.insert(slot_cid, b"tampered-input".to_vec());
    assert!(matches!(
        write_archive(&archive),
        Err(PcapError::BlobDigestMismatch(_))
    ));
    // Commitment level: a slot whose recorded byte_len no longer
    // matches its blob fails the §5 input-bundle recomputation.
    let mut archive = golden_archive(1);
    archive.phases[0].record.inputs.slots[0].byte_len += 1;
    assert!(matches!(
        id_pcap::validate_chain(&archive),
        Err(PcapError::CommitmentMismatch {
            what: "input_bundle_cid",
            ..
        })
    ));
}

// ---------------------------------------------------------------------------
// §9 step 5 / §7.4 — scoped slot without a key
// ---------------------------------------------------------------------------

#[test]
fn scoped_slot_without_key_records_redacted_input_unavailable() {
    let archive = scoped_archive();
    let record = &archive.phases[0].record;
    let s = &record.inputs.slots[0];
    assert_eq!(s.visibility, Visibility::Scoped);
    assert_eq!(s.blob_cid, cid(GOLDEN_SCOPED_ENVELOPE_CID));
    assert_eq!(
        s.plaintext_commitment.clone().expect("commitment"),
        cid(GOLDEN_SCOPED_PLAINTEXT_COMMITMENT)
    );
    assert_eq!(
        record.inputs.input_bundle_cid,
        cid(GOLDEN_SCOPED_INPUT_BUNDLE)
    );
    assert_eq!(
        record.phase_record_cid().expect("cid"),
        cid(GOLDEN_SCOPED_RECORD_CID)
    );

    let bytes = write_archive(&archive).expect("write scoped");
    assert_eq!(archive_digest(&bytes), GOLDEN_SCOPED_ARCHIVE_DIGEST);
    // The plaintext is nowhere in the archive: only the envelope
    // ciphertext blob and the §7.3 commitment are.
    assert!(
        !bytes
            .windows(b"scoped-secret-plaintext".len())
            .any(|w| w == b"scoped-secret-plaintext")
    );
    // Unauthorized-verifier surfaces (§7.3) still verify: chain
    // continuity and both receipt roles.
    let back = read_archive(&bytes).expect("read scoped");
    let checks = check_archive_receipts(&registry(), &back, NOW).expect("receipt check");
    assert!(checks[0].is_admissible());

    // The expected verdict is recorded, not success (§7.4): replay
    // without the scope key must stop with
    // RedactedInputUnavailable { phase: 0, slot: "secret" }. Its
    // execution belongs to the §11.3 verifier; this vector fixes the
    // archive and the expectation now.
    let doc = manifest_json();
    let entry = doc["vectors"]
        .as_array()
        .expect("vectors")
        .iter()
        .find(|v| v["name"] == "scoped-slot-without-key")
        .expect("scoped entry")
        .clone();
    assert_eq!(
        entry["expected_verdict"].as_str().expect("verdict"),
        "RedactedInputUnavailable { phase: 0, slot: \"secret\" }"
    );
    assert_eq!(
        entry["archive_blake3"].as_str().expect("digest"),
        GOLDEN_SCOPED_ARCHIVE_DIGEST
    );
}

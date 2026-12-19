//! Attestation, ledger mirror, audit disagreement, `deploy-records/v1`,
//! and pure FIPS 180-4 SHA-256 test vectors.
//!
//! Oracles: `attestation-required`, `attestation-complete`,
//! `ledger-mirrors-tags`, `records-roundtrip`.

use std::collections::BTreeSet;

use fleet_release::attest::{AttestStage, Attestation, DEFAULT_GATE_ID, GateRun, sha256_hex};
use fleet_release::bump::{ChangeClass, DeployKind, RefKind};
use fleet_release::ledger::{DEPLOY_RECORDS_SCHEMA, audit_ledger};
use fleet_release::model::{MemBackend, MemWorld};
use fleet_release::plan::{Stage, TagState};
use fleet_release::store::{Engine, EngineConfig, RawTag, TagStore};
use fleet_release::version::{Core, Version};
use proptest::prelude::*;

mod common;

#[test]
fn sha256_nist_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

proptest! {
    #[test]
    fn oracle_attestation_complete(
        minor in 0u64..20,
        patch in 0u64..20,
        run_id in 1u64..100_000,
        seq in 1u64..10_000,
    ) {
        let sha = common::det_sha(&format!("{minor}:{patch}:{run_id}"));
        let art = common::det_digest(&format!("art:{minor}:{patch}"));
        let ih = common::det_digest(&format!("ih:{minor}:{patch}"));
        let att = Attestation {
            unit: common::unit("fleet"),
            version: Version::Clean(Core::new(minor, patch)),
            commit: sha.clone(),
            gate: DEFAULT_GATE_ID.to_string(),
            runs: vec![GateRun {
                name: "cargo test -p fleet".to_string(),
                run_id,
                conclusion: "success".to_string(),
                head_sha: sha,
            }],
            actor: "fleet-release-bot".to_string(),
            tool: "fleet-release 0.1.0".to_string(),
            at: common::stamp(1_766_000_000 + seq),
            kind: Some(DeployKind::Standard),
            stage: Some(AttestStage::Release),
            seq: Some(seq),
            deploy_id: Some(format!("{seq:016x}")),
            artifact: Some(art),
            input_hash: Some(ih),
            class: Some(ChangeClass::Fix),
            evidence_digest: None,
            unit_tags: Vec::new(),
        };
        let composed = att.compose();
        prop_assert!(composed.contains("\nunit: fleet\n"), "emits unit: key");
        let parsed = Attestation::parse(&composed)
            .expect("oracle: attestation-complete round-trip parse");
        prop_assert_eq!(parsed, att, "oracle: attestation-complete equality");
    }
}

#[test]
fn attestation_accepts_legacy_app_key_and_rejects_both() {
    let sha = common::det_sha("legacy");
    let raw = format!(
        "release-attestation:v1\n\
         app: fleet\n\
         version: 0.1.0\n\
         commit: {sha}\n\
         gate: main-gate\n\
         run: Fleet Rust Tests 42 success {sha}\n\
         actor: drew\n\
         tool: deploy.py 0.1.0\n\
         at: 2026-12-19T12:00:00Z"
    );
    let parsed = Attestation::parse(&raw).expect("legacy app: accepted");
    assert_eq!(parsed.unit.as_str(), "fleet");
    assert_eq!(parsed.runs[0].name, "Fleet Rust Tests");

    let both = format!("{raw}\nunit: fleet");
    assert!(
        Attestation::parse(&both).is_none(),
        "both app: and unit: rejected"
    );

    let bad_run = raw.replace("success", "failure");
    assert!(
        Attestation::parse(&bad_run).is_none(),
        "non-success run rejected"
    );

    let wrong_sha = raw.replace(
        &format!("success {sha}"),
        &format!("success {}", common::det_sha("other")),
    );
    assert!(
        Attestation::parse(&wrong_sha).is_none(),
        "mismatched run head_sha rejected"
    );
}

#[test]
fn oracle_attestation_required() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    let c2 = world.commit_on_main("c2");
    common::insert_attested_clean(&mut world, "fleet", Core::new(1, 0), &c1, 1, None);

    // Lightweight higher tag -> ignored.
    world.tags.insert(
        "fleet/v0.2.0".to_string(),
        RawTag {
            tag_oid: c2.to_string(),
            commit: c2.clone(),
            annotated: false,
            annotation: None,
        },
    );
    // Annotated higher tag without attestation -> ignored.
    world.tags.insert(
        "fleet/v0.3.0".to_string(),
        RawTag {
            tag_oid: common::det_sha("t3").to_string(),
            commit: c2.clone(),
            annotated: true,
            annotation: Some("not an attestation".to_string()),
        },
    );
    // Annotated tag whose attestation names another commit -> ignored.
    let bad_att = Attestation {
        unit: common::unit("fleet"),
        version: Version::Clean(Core::new(4, 0)),
        commit: c1.clone(),
        gate: DEFAULT_GATE_ID.to_string(),
        runs: vec![GateRun {
            name: "gate".to_string(),
            run_id: 1,
            conclusion: "success".to_string(),
            head_sha: c1,
        }],
        actor: "drew".to_string(),
        tool: "fleet-release 0.1.0".to_string(),
        at: common::stamp(1_766_000_100),
        kind: None,
        stage: None,
        seq: None,
        deploy_id: None,
        artifact: None,
        input_hash: None,
        class: None,
        evidence_digest: None,
        unit_tags: Vec::new(),
    };
    world.tags.insert(
        "fleet/v0.4.0".to_string(),
        RawTag {
            tag_oid: common::det_sha("t4").to_string(),
            commit: c2,
            annotated: true,
            annotation: Some(bad_att.compose()),
        },
    );

    let snap = MemBackend::new(world)
        .snapshot("refs/fleet/ledger")
        .unwrap();
    let known: BTreeSet<_> = [common::unit("fleet")].into_iter().collect();
    let (ts, diags) = TagState::build(&snap, &known, &[]);
    assert_eq!(
        ts.last_clean(&common::unit("fleet")).map(|(c, _)| c),
        Some(Core::new(1, 0)),
        "oracle: attestation-required highest attested wins"
    );
    assert_eq!(diags.len(), 3);
}

#[test]
fn oracle_ledger_mirrors_tags_and_records_roundtrip() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    let ih = common::det_digest("ih-pm-1");
    engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![common::make_unit_req(
                "pm",
                &c1,
                &common::det_digest("art1"),
                Some(ih.clone()),
                Some(ChangeClass::Fix),
            )],
            enr.clone(),
            Stage::OneGo,
            1_766_000_100,
        ))
        .expect("release succeeds");

    let snap = backend.snapshot("refs/fleet/ledger").unwrap();
    let (ts, _) = TagState::build(&snap, &enr.enrolled, &[]);
    let report = audit_ledger(&ts, &snap.ledger);
    assert!(
        report.ok,
        "oracle: ledger-mirrors-tags disagreements={:?}",
        report.disagreements
    );
    assert_eq!(report.tag_count, report.ledger_tag_count);

    // Emit deploy-records/v1 and verify exact M1 contract shape.
    let recs = engine.records(Some(&enr.enrolled)).expect("records");
    assert_eq!(recs.schema, DEPLOY_RECORDS_SCHEMA);
    let pm = recs.units.get("pm").expect("pm entry");
    let lr = pm.last_released.as_ref().expect("last_released");
    assert_eq!(lr.sha, c1.as_str());
    assert_eq!(lr.tag, "pm/v0.1.0");
    assert_eq!(lr.input_hash.as_deref(), Some(ih.as_str()));
    let json = serde_json::to_string(&recs).unwrap();
    let round: fleet_release::ledger::DeployRecords = serde_json::from_str(&json).unwrap();
    assert_eq!(round, recs, "oracle: records-roundtrip");

    // Inject disagreement in ledger cache -> tag MUST still win and diagnostic emitted.
    backend.with_world_mut(|w| {
        if let Some(u) = w.ledger.units.get_mut("pm") {
            if let Some(lr) = u.last_released.as_mut() {
                lr.tag = "pm/v0.9.9".to_string();
            }
        }
    });
    let recs2 = engine.records(Some(&enr.enrolled)).expect("records2");
    assert_eq!(
        recs2
            .units
            .get("pm")
            .unwrap()
            .last_released
            .as_ref()
            .unwrap()
            .tag,
        "pm/v0.1.0",
        "tag wins over ledger disagreement"
    );
    assert!(
        recs2
            .diagnostics
            .iter()
            .any(|d| d.code == "ledger-tag-disagreement"),
        "disagreement reported"
    );
}

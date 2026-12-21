//! Shared test helpers, deterministic fixtures, proptest generators, and
//! independent spec oracle functions (never delegating to `bump.rs`/`prerelease.rs`).

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use fleet_release::attest::{
    AttestStage, Attestation, DEFAULT_GATE_ID, Evidence, EvidenceCheck, EvidenceDestination,
    GateRun, ReleaseTimings, RunMetadata, sha256_hex,
};
use fleet_release::bump::{ChangeClass, ClassEvidence, DeployKind, Enrollment, RefKind};
use fleet_release::grammar::{Digest, Sha, Slug, UnitName, UtcStamp};
use fleet_release::model::MemWorld;
use fleet_release::plan::{ReleaseRequest, Stage, UnitRequest};
use fleet_release::store::RawTag;
use fleet_release::version::{Core, Counter, Version};

pub fn det_sha(label: &str) -> Sha {
    let hex = sha256_hex(format!("sha:{label}").as_bytes());
    Sha::full(&hex[..40]).expect("40 hex sha")
}

pub fn det_digest(label: &str) -> Digest {
    let hex = sha256_hex(format!("digest:{label}").as_bytes());
    Digest::from_hex(&hex).expect("sha256 digest")
}

pub fn unit(name: &str) -> UnitName {
    UnitName::new(name).expect("valid unit name")
}

pub fn slug(name: &str) -> Slug {
    Slug::from_raw(name).expect("valid slug")
}

pub fn stamp(secs: u64) -> UtcStamp {
    UtcStamp::from_unix_seconds(secs)
}

pub fn enrollment(names: &[&str]) -> Enrollment {
    let set: BTreeSet<UnitName> = names.iter().map(|n| unit(n)).collect();
    Enrollment::new(set)
}

pub fn green_evidence(u: &str, sha: &Sha, art: &Digest, input_hash: Option<&Digest>) -> Evidence {
    Evidence {
        schema: "fleet-release-evidence/v1".to_string(),
        unit: u.to_string(),
        sha: sha.to_string(),
        batch: Some(sha.to_string()),
        input_hash: input_hash.map(Digest::to_string),
        artifact_digest: art.to_string(),
        artifact_kind: "binary".to_string(),
        version: None,
        reported_version: None,
        tag: None,
        checks: vec![EvidenceCheck {
            name: "cargo test -p fleet".to_string(),
            kind: Some("test".to_string()),
            run_id: Some(1001),
            run_url: Some("https://github.com/developing-today/code/actions/runs/1001".to_string()),
            conclusion: "success".to_string(),
            head_sha: sha.to_string(),
            required: true,
        }],
        outcome: "success".to_string(),
        destination: EvidenceDestination {
            class: "release-asset".to_string(),
            env: Some("prod".to_string()),
            channel: None,
        },
        live_verify: None,
        timings: ReleaseTimings {
            queue_s: 5.0,
            build_s: 60.0,
            test_s: 30.0,
            deploy_s: 4.0,
        },
        actor: "fleet-release-bot".to_string(),
        tool: "fleet 0.1.0".to_string(),
        at: "2026-12-19T12:00:00Z".to_string(),
        run: Some(RunMetadata {
            id: 1001,
            attempt: 1,
            url: Some("https://github.com/developing-today/code/actions/runs/1001".to_string()),
        }),
    }
}

pub fn make_unit_req(
    u: &str,
    sha: &Sha,
    art: &Digest,
    input_hash: Option<Digest>,
    explicit_class: Option<ChangeClass>,
) -> UnitRequest {
    let ev = green_evidence(u, sha, art, input_hash.as_ref());
    UnitRequest {
        unit: unit(u),
        artifact: art.clone(),
        input_hash,
        evidence: ev,
        class: ClassEvidence {
            explicit: explicit_class,
            merged: Vec::new(),
        },
        include_unchanged: false,
        requested_core: None,
    }
}

pub fn make_release_req(
    sha: &Sha,
    ref_kind: RefKind,
    units: Vec<UnitRequest>,
    enr: Enrollment,
    stage: Stage,
    secs: u64,
) -> ReleaseRequest {
    ReleaseRequest {
        sha: sha.clone(),
        ref_kind,
        declared_kind: None,
        units,
        stage,
        latest: true,
        actor: slug("drew"),
        run: Some((42, 1)),
        tool: "fleet-release 0.1.0".to_string(),
        now: stamp(secs),
        enrollment: enr,
        batch: Some(sha.to_string()),
    }
}

pub fn insert_attested_clean(
    world: &mut MemWorld,
    u: &str,
    core: Core,
    commit: &Sha,
    seq: u64,
    input_hash: Option<Digest>,
) {
    let ver = Version::Clean(core);
    let name = format!("{u}/v{core}");
    let att = Attestation {
        unit: unit(u),
        version: ver,
        commit: commit.clone(),
        gate: DEFAULT_GATE_ID.to_string(),
        runs: vec![GateRun {
            name: "main gate".to_string(),
            run_id: 900 + seq,
            conclusion: "success".to_string(),
            head_sha: commit.clone(),
        }],
        actor: "drew".to_string(),
        tool: "fleet-release 0.1.0".to_string(),
        at: stamp(1_766_000_000 + seq),
        kind: Some(DeployKind::Standard),
        stage: Some(AttestStage::Release),
        seq: Some(seq),
        deploy_id: Some(format!("{seq:016x}")),
        artifact: Some(det_digest(&format!("{u}:{commit}:{core}"))),
        input_hash,
        class: Some(ChangeClass::Fix),
        evidence_digest: None,
        unit_tags: Vec::new(),
    };
    let msg = att.compose();
    let oid = MemWorld::deterministic_tag_oid(&name, commit, &msg);
    world.tags.insert(
        name,
        RawTag {
            tag_oid: oid,
            commit: commit.clone(),
            annotated: true,
            annotation: Some(msg),
        },
    );
    if seq > world.ledger.deploy_seq {
        world.ledger.deploy_seq = seq;
    }
}

// ---------------------------------------------------------------------------
// Independent spec oracles (written directly from spec.md prose, NOT calling
// fleet_release::bump / fleet_release::prerelease).
// ---------------------------------------------------------------------------

pub fn spec_next(last_clean: Option<(u64, u64)>, is_feature: bool) -> (u64, u64) {
    match last_clean {
        None => (1, 0),
        Some((minor, _patch)) if is_feature => (minor + 1, 0),
        Some((minor, patch)) => (minor, patch + 1),
    }
}

pub fn spec_repo_bump(last_clean: Option<(u64, u64)>, is_full: bool) -> (u64, u64) {
    match last_clean {
        None => (1, 0),
        Some((minor, _)) if is_full => (minor + 1, 0),
        Some((minor, patch)) => (minor, patch + 1),
    }
}

pub fn spec_counter(prev: Option<(u64, u64)>, tip_seq: u64) -> u64 {
    match prev {
        None => 1,
        Some((c, s)) if tip_seq > s => c + 1,
        Some((c, _)) => c,
    }
}

pub fn tag_triples(world: &MemWorld) -> BTreeMap<(String, String, String), usize> {
    let mut map = BTreeMap::new();
    for (name, raw) in &world.tags {
        if let Ok(parsed) = fleet_release::parse_tag(name) {
            if raw.annotated {
                let key = (
                    parsed.unit.to_string(),
                    parsed.version.to_string(),
                    raw.commit.to_string(),
                );
                *map.entry(key).or_insert(0) += 1;
            }
        }
    }
    map
}

pub fn make_counter(n: u64) -> Counter {
    Counter::new(n).expect("counter >= 1")
}

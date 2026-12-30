//! Property tests for the version core. Every test names its
//! oracle from the version-algebra spec §14 (the naming contract
//! between the spec and #25900); the oracle name is in the test's
//! name and doc comment. Oracles are property tests over generated
//! tag sets, deploy sequences, and interleavings — not examples.

use super::*;
use proptest::prelude::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const UNITS: [&str; 4] = ["pm", "id", "fleet", "ledger-svc"];
const BRANCHES: [&str; 3] = ["feat/flags-ui", "feat/other-thing", "agent-next/20"];

fn sha(n: u64) -> String {
    format!("{n:040x}")
}

fn dt(n: u64) -> String {
    format!("20261215T12{:02}{:02}Z", (n / 60) % 60, n % 60)
}

fn ts(n: u64) -> String {
    format!("2026-12-15T12:{:02}:{:02}Z", (n / 60) % 60, n % 60)
}

fn registry() -> BTreeSet<String> {
    UNITS.iter().map(|s| s.to_string()).collect()
}

fn gate_runs(commit: &str) -> Vec<GateRun> {
    vec![GateRun {
        name: "fleet-rust-tests".to_string(),
        run_id: "49525802794".to_string(),
        success: true,
        head_sha: commit.to_string(),
    }]
}

fn base_request(commit: &str, n: u64) -> DeployRequest {
    DeployRequest {
        ref_name: "main".to_string(),
        commit: commit.to_string(),
        commit_on_main: true,
        gate_green: true,
        gate: "main-gate".to_string(),
        gate_runs: gate_runs(commit),
        actor: "drew".to_string(),
        datetime: dt(n),
        timestamp: ts(n),
        run: None,
        invoked_kind: None,
        target_is_full_set: false,
        units: Vec::new(),
        requested_repo_version: None,
        mark_latest_opt_out: false,
        tool_version: "0.4.3-dev.7+g1a2b3c4".to_string(),
        version_file_units: BTreeSet::new(),
    }
}

fn change(unit: &str, class: ChangeClass) -> UnitChange {
    UnitChange {
        unit: unit.to_string(),
        explicit_class: Some(class),
        metadata_classes: None,
        requested_version: None,
    }
}

/// A deploy-sequence simulator: plans and publishes random deploys
/// against a growing record, the way the deploy engine will.
struct Sim {
    record: Record,
    next: u64,
    version_files: bool,
}

impl Sim {
    fn new(version_files: bool) -> Sim {
        Sim {
            record: Record::default(),
            next: 0,
            version_files,
        }
    }

    fn apply(&mut self, op: &Op) -> (DeployPlan, String) {
        self.next += 1;
        let n = self.next;
        let commit = sha(n);
        let mut req = base_request(&commit, n);
        if self.version_files {
            req.version_file_units = registry();
            req.version_file_units.insert(REPO_UNIT.to_string());
        }
        let dedup: BTreeMap<usize, ChangeClass> = match op {
            Op::Main { units, .. } | Op::Feature { units, .. } => units.iter().cloned().collect(),
        };
        req.units = dedup
            .iter()
            .map(|(idx, class)| change(UNITS[*idx], *class))
            .collect();
        match op {
            Op::Main { full, .. } => {
                req.target_is_full_set = *full;
            }
            Op::Feature { branch, .. } => {
                req.ref_name = BRANCHES[*branch].to_string();
                req.commit_on_main = false;
            }
        }
        let plan = plan_deploy(&self.record, &registry(), &req).expect("sim deploy must plan");
        let record = publish(&self.record, &plan).expect("sim deploy must publish");
        self.record = record;
        (plan, commit)
    }
}

#[derive(Debug, Clone)]
enum Op {
    Main {
        full: bool,
        units: Vec<(usize, ChangeClass)>,
    },
    Feature {
        branch: usize,
        units: Vec<(usize, ChangeClass)>,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let units = prop::collection::vec((0usize..UNITS.len(), any::<bool>()), 0..=3).prop_map(|v| {
        v.into_iter()
            .map(|(idx, feature)| {
                (
                    idx,
                    if feature {
                        ChangeClass::Feature
                    } else {
                        ChangeClass::Fix
                    },
                )
            })
            .collect::<Vec<_>>()
    });
    prop_oneof![
        (any::<bool>(), units.clone()).prop_map(|(full, units)| Op::Main { full, units }),
        (0usize..BRANCHES.len(), units).prop_map(|(branch, units)| Op::Feature { branch, units }),
    ]
}

fn run_ops(ops: &[Op], version_files: bool) -> (Record, Vec<(Op, DeployPlan, String)>) {
    let mut sim = Sim::new(version_files);
    let mut out = Vec::new();
    for op in ops {
        let before = sim.record.tags.len();
        let (plan, commit) = sim.apply(op);
        assert_eq!(
            sim.record.tags.len() - before,
            plan.minted.len(),
            "publish must add exactly the minted tags"
        );
        out.push((op.clone(), plan, commit));
    }
    (sim.record, out)
}

fn sim_config() -> ProptestConfig {
    ProptestConfig::with_cases(48)
}

/// Oracle: `major-pinned-zero` (R-DOM-1) — for all generated
/// version values, major = 0; a non-zero major never parses.
#[test]
fn oracle_major_pinned_zero() {
    assert_eq!(CleanVersion::parse_bare("1.0.0"), None);
    assert_eq!(CleanVersion::parse_bare("2.3.4"), None);
    assert_eq!(parse_tag_name("pm/v1.0.0"), None);
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (record, _) = run_ops(&ops, false);
        for tag in &record.tags {
            prop_assert!(tag.version.to_string().starts_with("0."), "tag {}", tag.name);
            prop_assert_eq!(tag.version.core, tag.version.core);
        }
    });
}

/// Oracle: `version-file-bare` (R-DOM-2) — every version file
/// written by the tooling parses as bare semver and equals the
/// clean version of the tag cut in the same commit.
#[test]
fn oracle_version_file_bare() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (_, results) = run_ops(&ops, true);
        for (_, plan, _) in &results {
            for tag in plan.all_tags() {
                if tag.version.is_clean() {
                    let contents = tag.version_file_contents.as_ref()
                        .expect("version-file units carry contents for clean tags");
                    prop_assert!(!contents.contains('/'));
                    prop_assert!(!contents.starts_with('v'));
                    prop_assert_eq!(CleanVersion::parse_bare(contents), Some(tag.version.core));
                } else {
                    prop_assert!(tag.version_file_contents.is_none(),
                        "prerelease/feature builds never rewrite version files");
                }
            }
        }
    });
}

/// Oracle: `single-tag-form` (R-DOM-3) — version computation over a
/// tag set containing bare and unprefixed decoys returns the same
/// result as over the conforming subset.
#[test]
fn oracle_single_tag_form() {
    let decoys = [
        "0.9.9",
        "v0.9.9",
        "pm/0.9.9",
        "fleet-static-deadbeef",
        "build-1042",
        "pm/v0.9.9-rc1",
        "pm/v1.9.9",
    ];
    for decoy in decoys {
        assert_eq!(parse_tag_name(decoy), None, "decoy {decoy} must not parse");
        assert_eq!(
            TagRecord::from_tag(decoy, &sha(1), None, 1),
            None,
            "decoy {decoy} must not enter the record"
        );
    }
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..8))| {
        let (record, _) = run_ops(&ops, false);
        // Rebuilding the record from names (decoys dropped by
        // from_tag) must not change any line state.
        let mut rebuilt = Record::default();
        for tag in &record.tags {
            let text = tag.attestation.as_ref().map(|a| a.render());
            rebuilt.tags.push(TagRecord::from_tag(&tag.name, &tag.commit, text.as_deref(), tag.deploy_seq).unwrap());
        }
        rebuilt.ledger = record.ledger.clone();
        for unit in UNITS.iter().chain([&REPO_UNIT]) {
            prop_assert_eq!(rebuilt.last_clean(unit), record.last_clean(unit));
        }
    });
}

/// Oracle: `clean-tag-shape` (R-TAG-1) — a string is accepted as a
/// clean tag iff it matches the grammar with both optional parts
/// absent.
#[test]
fn oracle_clean_tag_shape() {
    proptest!(sim_config(), |(
        minor in 0u64..200, patch in 0u64..200, suffix in 0usize..4, unit_idx in 0usize..UNITS.len()
    )| {
        let unit = UNITS[unit_idx];
        let core = format!("0.{minor}.{patch}");
        let (text, expect_clean) = match suffix {
            0 => (core.clone(), true),
            1 => (format!("{core}-dev.3"), false),
            2 => (format!("{core}-dev.3+main.{}.drew.dt20261215T120000Z", "g".to_string() + &sha(7)[..7]), false),
            _ => (format!("{core}+main.{}.drew.dt20261215T120000Z", "g".to_string() + &sha(7)[..7]), false),
        };
        let parsed = parse_tag_name(&format!("{unit}/v{text}")).expect("grammar forms parse");
        prop_assert_eq!(parsed.version.is_clean(), expect_clean, "tag {}", text);
    });
    for bad in [
        "pm/v0.1",
        "pm/v0.1.0.1",
        "pm/v00.1.0",
        "pm/v0.01.0",
        "pm/v0.1.0-",
        "pm/v",
    ] {
        assert_eq!(parse_tag_name(bad), None, "{bad} must not parse");
    }
}

fn hand_tag(unit: &str, version: &str, commit: &str, attested: bool, seq: u64) -> TagRecord {
    let att = Attestation {
        unit: unit.to_string(),
        version: version.to_string(),
        commit: commit.to_string(),
        gate: "main-gate".to_string(),
        runs: gate_runs(commit),
        actor: "drew".to_string(),
        tool: "fleet".to_string(),
        tool_version: "0.4.3-dev.7+g1a2b3c4".to_string(),
        timestamp: "2026-12-15T12:00:00Z".to_string(),
        minted_with: Vec::new(),
    };
    let text = if attested { Some(att.render()) } else { None };
    TagRecord::from_tag(&format!("{unit}/v{version}"), commit, text.as_deref(), seq)
        .expect("hand tag must parse")
}

/// Oracle: `attestation-required` (R-TAG-2) — version computation
/// over a tag set whose highest tag is unattested returns the
/// highest attested version.
#[test]
fn oracle_attestation_required() {
    proptest!(sim_config(), |(
        attested in prop::collection::vec((0u64..50, 0u64..50), 1..6),
        extra_minor in 100u64..200
    )| {
        let mut record = Record::default();
        let mut seq = 0;
        let mut best: Option<CleanVersion> = None;
        for (minor, patch) in &attested {
            seq += 1;
            let v = CleanVersion { minor: *minor, patch: *patch };
            best = Some(best.map_or(v, |b: CleanVersion| b.max(v)));
            record.tags.push(hand_tag("pm", &v.to_string(), &sha(seq), true, seq));
        }
        seq += 1;
        let higher = CleanVersion { minor: extra_minor, patch: 0 };
        record.tags.push(hand_tag("pm", &higher.to_string(), &sha(seq), false, seq));
        prop_assert_eq!(record.last_clean("pm"), best);
    });
}

/// Oracle: `tag-immutability` (R-TAG-3) — for any tag name and two
/// distinct commits, the second creation attempt refuses and the
/// tag still points at the first commit; the same name at the same
/// commit is an idempotent no-op.
#[test]
fn oracle_tag_immutability() {
    proptest!(sim_config(), |(c1 in 1u64..500, delta in 1u64..500)| {
        let c2 = c1 + delta;
        let mut sim = Sim::new(false);
        let (plan, commit) = sim.apply(&Op::Main {
            full: false,
            units: vec![(0, ChangeClass::Fix)],
        });
        prop_assert_eq!(commit, sha(1));
        let pm_tag = plan.minted.iter().find(|t| t.unit == "pm" && t.version.is_clean()).unwrap();
        // Same name, different commit: refusal, original stands.
        let mut evil = plan.clone();
        for tag in evil.minted.iter_mut() {
            tag.commit = sha(c2);
        }
        let record_before = sim.record.clone();
        prop_assert!(publish(&sim.record, &evil).is_err());
        prop_assert_eq!(&sim.record, &record_before);
        prop_assert_eq!(&sim.record.tag_named(&pm_tag.name).unwrap().commit, &sha(1));
        let _ = c1;
        // Same name, same commit: no-op success, no duplicate.
        let again = publish(&sim.record, &plan).expect("idempotent re-publish");
        prop_assert_eq!(again.tags.len(), sim.record.tags.len());
    });
}

/// Oracle: `same-commit-tag-set` (R-TAG-4, R-BUMP-6) — after any
/// deploy, all tags minted by that deploy resolve to the deploy's
/// commit, and the repo tag's attestation lists the unit tags
/// minted with it.
#[test]
fn oracle_same_commit_tag_set() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (_, results) = run_ops(&ops, false);
        for (_, plan, commit) in &results {
            for tag in plan.all_tags() {
                prop_assert_eq!(&tag.commit, commit);
            }
            // Per stage: a repo prerelease lists the deploy's unit
            // prereleases; a repo clean tag lists its unit cleans.
            for tag in plan.all_tags() {
                if tag.unit == REPO_UNIT {
                    let want: BTreeSet<String> = plan.all_tags()
                        .filter(|t| t.unit != REPO_UNIT && t.version.is_clean() == tag.version.is_clean())
                        .map(|t| t.name.clone())
                        .collect();
                    let listed: BTreeSet<String> = tag.attestation.minted_with.iter().cloned().collect();
                    prop_assert_eq!(listed, want, "repo tag must list its stage's unit tags");
                }
            }
        }
    });
}

/// Oracle: `repo-bump-by-kind` (R-BUMP-1, R-ORD-2) — over random
/// deploy sequences, each repo version equals the bump function
/// applied to its predecessor, and the repo line strictly
/// increases.
#[test]
fn oracle_repo_bump_by_kind() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..12))| {
        let mut sim = Sim::new(false);
        let mut expected: Option<CleanVersion> = None;
        for op in &ops {
            let (plan, _) = sim.apply(op);
            match op {
                Op::Main { full, .. } => {
                    let want = match expected {
                        None => CleanVersion::INITIAL,
                        Some(v) => if *full { v.bump_minor() } else { v.bump_patch() },
                    };
                    let repo_tag = plan.minted.iter()
                        .find(|t| t.unit == REPO_UNIT && t.version.is_clean())
                        .expect("main deploy mints a repo clean tag");
                    prop_assert_eq!(repo_tag.version.core, want);
                    if let Some(prev) = expected {
                        prop_assert!(want > prev, "repo line strictly increases");
                    }
                    expected = Some(want);
                }
                Op::Feature { .. } => {
                    prop_assert_eq!(sim.record.last_clean(REPO_UNIT), expected,
                        "feature deploys never move the clean repo line");
                }
            }
        }
    });
}

/// Oracle: `feature-deploy-no-clean-tags` (R-BUMP-2) — after any
/// feature deploy, the clean tag set is unchanged and the
/// prerelease tag set gained exactly the deploy's tags.
#[test]
fn oracle_feature_deploy_no_clean_tags() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let mut sim = Sim::new(false);
        for op in &ops {
            let clean_before: BTreeSet<String> = sim.record.tags.iter()
                .filter(|t| t.version.is_clean()).map(|t| t.name.clone()).collect();
            let total_before = sim.record.tags.len();
            let (plan, _) = sim.apply(op);
            if matches!(op, Op::Feature { .. }) {
                let clean_after: BTreeSet<String> = sim.record.tags.iter()
                    .filter(|t| t.version.is_clean()).map(|t| t.name.clone()).collect();
                prop_assert_eq!(clean_before, clean_after);
                prop_assert!(plan.all_tags().all(|t| t.version.dev.is_some()),
                    "feature deploys mint prereleases only");
                prop_assert_eq!(sim.record.tags.len() - total_before, plan.minted.len());
            }
        }
    });
}

/// Oracle: `class-precedence` (R-BUMP-3) — for constructed
/// histories exercising each source, the computed class equals
/// the highest-precedence source present.
#[test]
fn oracle_class_precedence() {
    use ChangeClass::{Feature, Fix};
    // Deterministic precedence table.
    assert_eq!(classify_change(Some(Feature), Some(&[Fix])), Feature);
    assert_eq!(classify_change(Some(Fix), Some(&[Feature])), Fix);
    assert_eq!(classify_change(None, Some(&[Fix, Feature])), Feature);
    assert_eq!(classify_change(None, Some(&[Fix, Fix])), Fix);
    assert_eq!(classify_change(None, Some(&[])), Fix);
    assert_eq!(classify_change(None, None), Fix);
    proptest!(sim_config(), |(
        explicit in prop::option::of(any::<bool>()),
        metadata in prop::option::of(prop::collection::vec(any::<bool>(), 0..4))
    )| {
        let explicit_class = explicit.map(|f| if f { Feature } else { Fix });
        let metadata_classes: Option<Vec<ChangeClass>> = metadata.as_ref().map(|v| {
            v.iter().map(|f| if *f { Feature } else { Fix }).collect()
        });
        let want = if let Some(c) = explicit_class {
            c
        } else if let Some(m) = &metadata_classes {
            if m.contains(&Feature) { Feature } else { Fix }
        } else {
            Fix
        };
        prop_assert_eq!(classify_change(explicit_class, metadata_classes.as_deref()), want);
    });
}

/// Oracle: `changed-units-only` (R-BUMP-4) — the unit tag set
/// minted by a deploy is exactly the set of changed units, each at
/// `next(u, class)`.
#[test]
fn oracle_changed_units_only() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let mut sim = Sim::new(false);
        for op in &ops {
            let before: BTreeMap<String, Option<CleanVersion>> = UNITS.iter()
                .map(|u| (u.to_string(), sim.record.last_clean(u))).collect();
            let (plan, _) = sim.apply(op);
            if let Op::Main { units, .. } = op {
                let want: BTreeMap<String, ChangeClass> = units.iter().cloned()
                    .map(|(idx, class)| (UNITS[idx].to_string(), class)).collect();
                let got: Vec<&PlannedTag> = plan.minted.iter()
                    .filter(|t| t.unit != REPO_UNIT && t.version.is_clean()).collect();
                prop_assert_eq!(got.len(), want.len());
                for tag in got {
                    let class = want[&tag.unit];
                    prop_assert_eq!(tag.version.core, next_version(before[&tag.unit], class));
                }
            }
        }
    });
}

/// Oracle: `exactly-next` (R-BUMP-5) — no accepted mint produces a
/// version other than `next(u, class)` over the tag set visible at
/// mint time; a requested version that skips or repeats refuses.
#[test]
fn oracle_exactly_next() {
    proptest!(sim_config(), |(
        ops in prop::collection::vec(op_strategy(), 0..8),
        bump in 1u64..5
    )| {
        let (record, _) = run_ops(&ops, false);
        // Every clean tag in the record is exactly-next over its
        // predecessor state: replay is covered by the sim's other
        // oracles; here, requested-version deviations must refuse.
        let last = record.last_clean("pm");
        let correct = next_version(last, ChangeClass::Fix);
        let wrong = CleanVersion { minor: correct.minor, patch: correct.patch + bump };
        let commit = sha(10_000);
        let mut req = base_request(&commit, 10_000);
        let mut unit = change("pm", ChangeClass::Fix);
        unit.requested_version = Some(wrong);
        req.units = vec![unit];
        prop_assert!(matches!(
            plan_deploy(&record, &registry(), &req),
            Err(Refusal::NotExactlyNext { .. })
        ), "expected a NotExactlyNext refusal");
        let mut unit = change("pm", ChangeClass::Fix);
        unit.requested_version = Some(correct);
        req.units = vec![unit];
        prop_assert!(plan_deploy(&record, &registry(), &req).is_ok());
    });
}

/// Oracle: `version-file-mirrors-tag` (R-BUMP-7) — at any clean
/// tag's commit, the unit's version file, if present, equals the
/// tagged version.
#[test]
fn oracle_version_file_mirrors_tag() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (record, results) = run_ops(&ops, true);
        for (_, plan, _) in &results {
            for tag in plan.all_tags() {
                if tag.version.is_clean() {
                    let standing = record.tag_named(&tag.name).expect("published tag stands");
                    prop_assert_eq!(&standing.version, &tag.version);
                    let core_text = tag.version.core.to_string();
                    prop_assert_eq!(
                        tag.version_file_contents.as_deref(),
                        Some(core_text.as_str()),
                        "version file mirrors the tag at {}",
                        tag.name
                    );
                }
            }
        }
    });
}

/// Oracle: `kind-is-derived` (R-KIND-1) — for random (ref,
/// target-set) pairs, the applied bump rules are those of the
/// derived kind; a contradicting invoked kind refuses.
#[test]
fn oracle_kind_is_derived() {
    proptest!(sim_config(), |(
        on_main in any::<bool>(), full_set in any::<bool>(), invoked in 0usize..6
    )| {
        let commit = sha(42);
        let mut req = base_request(&commit, 42);
        if !on_main {
            req.ref_name = "feat/x".to_string();
            req.commit_on_main = false;
        }
        req.target_is_full_set = full_set;
        req.invoked_kind = match invoked {
            0 => None,
            1 => Some(InvokedKind::Full),
            2 => Some(InvokedKind::Standard),
            3 => Some(InvokedKind::Feature),
            4 => Some(InvokedKind::Hotfix),
            _ => Some(InvokedKind::UnitRelease),
        };
        let derived = if !on_main {
            DeployKind::Feature
        } else if full_set {
            DeployKind::Full
        } else {
            DeployKind::Standard
        };
        let record = Record::default();
        match req.invoked_kind {
            Some(inv) if inv.algebra_kind() != derived => {
                prop_assert!(matches!(
                    plan_deploy(&record, &registry(), &req),
                    Err(Refusal::KindMismatch { .. })
                ), "expected a KindMismatch refusal");
            }
            _ => {
                let plan = plan_deploy(&record, &registry(), &req).expect("agreeing kinds plan");
                prop_assert_eq!(plan.kind, derived);
            }
        }
    });
}

/// Oracle: `prerelease-core-is-next` (R-PRE-1) — every minted
/// prerelease's core equals the bump function over the clean tag
/// set at mint time.
#[test]
fn oracle_prerelease_core_is_next() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let mut sim = Sim::new(false);
        for op in &ops {
            let repo_before = sim.record.last_clean(REPO_UNIT);
            let units_before: BTreeMap<String, Option<CleanVersion>> = UNITS.iter()
                .map(|u| (u.to_string(), sim.record.last_clean(u))).collect();
            let classes: BTreeMap<String, ChangeClass> = match op {
                Op::Main { units, .. } | Op::Feature { units, .. } => units.iter()
                    .map(|(idx, class)| (UNITS[*idx].to_string(), *class)).collect(),
            };
            let (plan, _) = sim.apply(op);
            let repo_clean_core = plan.minted.iter()
                .find(|t| t.unit == REPO_UNIT && t.version.is_clean())
                .map(|t| t.version.core);
            for tag in plan.minted.iter().filter(|t| t.version.dev.is_some()) {
                let want = if tag.unit == REPO_UNIT {
                    match op {
                        Op::Main { .. } => repo_clean_core.expect("main deploy mints repo clean"),
                        Op::Feature { .. } => repo_before
                            .map(|v| v.bump_patch())
                            .unwrap_or(CleanVersion::INITIAL),
                    }
                } else {
                    next_version(units_before[&tag.unit], classes[&tag.unit])
                };
                prop_assert_eq!(tag.version.core, want, "prerelease core for {}", tag.unit);
            }
        }
    });
}

fn release_request(tag: &str, commit: &str) -> ReleaseRequest {
    ReleaseRequest {
        prerelease_tag: tag.to_string(),
        commit_on_main: true,
        gate_green: true,
        gate: "main-gate".to_string(),
        gate_runs: gate_runs(commit),
        actor: "drew".to_string(),
        datetime: dt(999),
        timestamp: ts(999),
        run: None,
        mark_latest_opt_out: false,
        artifact_self_report: None,
        tool_version: "0.4.3-dev.7+g1a2b3c4".to_string(),
        version_file_units: BTreeSet::new(),
    }
}

/// Oracle: `promotion-mints-cores` (R-PRE-7) — releasing a
/// prerelease mints exactly its cores as clean tags at its commit,
/// and refuses when any core is no longer exactly-next.
#[test]
fn oracle_promotion_mints_cores() {
    proptest!(sim_config(), |(
        prefix in prop::collection::vec(op_strategy(), 0..4),
        units in prop::collection::vec((0usize..UNITS.len(), any::<bool>()), 1..=2)
    )| {
        let mut sim = Sim::new(false);
        for op in &prefix {
            sim.apply(op);
        }
        let feature_units: Vec<(usize, ChangeClass)> = units.iter()
            .map(|(idx, f)| (*idx, if *f { ChangeClass::Feature } else { ChangeClass::Fix }))
            .collect();
        let (plan, commit) = sim.apply(&Op::Feature { branch: 0, units: feature_units.clone() });
        let repo_pre = plan.minted.iter().find(|t| t.unit == REPO_UNIT).unwrap().clone();
        let req = release_request(&repo_pre.name, &commit);
        let release = plan_release(&sim.record, &req).expect("fresh prerelease promotes");
        prop_assert!(release.mark_latest);
        let after = publish(&sim.record, &release).expect("promotion publishes");
        for pre in plan.minted.iter() {
            let clean_name = tag_name(&pre.unit, &Version::clean(pre.version.core));
            let standing = after.tag_named(&clean_name).expect("core minted as clean tag");
            prop_assert_eq!(&standing.commit, &commit);
            prop_assert_eq!(after.last_clean(&pre.unit), Some(pre.version.core));
        }
        sim.record = after;
        // A prerelease minted before an intervening full deploy has
        // cores the lines have moved past: its release refuses
        // fail-closed (not exactly-next).
        let (plan2, commit2) = sim.apply(&Op::Feature { branch: 1, units: feature_units });
        let repo_pre2 = plan2.minted.iter().find(|t| t.unit == REPO_UNIT).unwrap().clone();
        sim.apply(&Op::Main { full: true, units: vec![] });
        let stale = plan_release(&sim.record, &release_request(&repo_pre2.name, &commit2));
        prop_assert!(matches!(
            stale,
            Err(Refusal::NotExactlyNext { .. }) | Err(Refusal::TagTakenByDifferentCommit { .. })
        ), "stale promotion must refuse, got {:?}", stale);
    });
}

/// Oracle: `counter-rules` (R-PRE-2) — over random interleavings
/// of feature deploys and other deploys, counters follow the three
/// cases exactly: first mint on a line key is 1; a mint after at
/// least one intervening deploy is prev + 1; a mint with no
/// intervening deploy repeats prev. The model here is independent:
/// it tracks only op indices, never the record.
#[test]
fn oracle_counter_rules() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 1..12))| {
        let mut sim = Sim::new(false);
        // (unit, core, refslug) -> (counter, op index of latest mint)
        let mut model: HashMap<(String, CleanVersion, String), (u64, usize)> = HashMap::new();
        for (i, op) in ops.iter().enumerate() {
            let (plan, _) = sim.apply(op);
            let mut mints: Vec<(String, CleanVersion, String, u64)> = Vec::new();
            for tag in plan.minted.iter().filter(|t| t.version.dev.is_some()) {
                let meta = tag.version.meta.as_ref().unwrap();
                let key = (tag.unit.clone(), tag.version.core, meta.branch.clone());
                let want = match model.get(&key) {
                    None => 1,
                    Some(&(prev, mint_op)) => {
                        if i >= mint_op + 2 { prev + 1 } else { prev }
                    }
                };
                prop_assert_eq!(tag.version.dev.unwrap(), want,
                    "counter for {:?} at op {}", key, i);
                mints.push((key.0, key.1, key.2, want));
            }
            for (unit, core, refslug, counter) in mints {
                model.insert((unit, core, refslug), (counter, i));
            }
        }
    });
}

/// Oracle: `prerelease-string-unique` (R-PRE-3) — distinct commits
/// never share a full prerelease version string on a line.
#[test]
fn oracle_prerelease_string_unique() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..12))| {
        let (record, _) = run_ops(&ops, false);
        let mut seen: HashMap<(String, String), String> = HashMap::new();
        for tag in record.tags.iter().filter(|t| t.version.dev.is_some()) {
            let key = (tag.unit.clone(), tag.version.to_string());
            if let Some(other_commit) = seen.get(&key) {
                prop_assert_eq!(other_commit, &tag.commit,
                    "distinct commits share prerelease string {}", tag.version);
            }
            seen.insert(key, tag.commit.clone());
        }
    });
}

fn permutations(items: &[String]) -> Vec<Vec<String>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest: Vec<String> = items.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            let mut perm = vec![head.clone()];
            perm.append(&mut tail);
            out.push(perm);
        }
    }
    out
}

/// Oracle: `metadata-field-order` (R-META-1) — permutations of a
/// valid metadata section are rejected; the canonical order
/// round-trips through parse/serialize unchanged.
#[test]
fn oracle_metadata_field_order() {
    let meta = BuildMeta::new(
        "feat/flags-ui",
        &sha(9),
        "Drew",
        "20261215T121500Z",
        Some(("12345".to_string(), 2)),
    )
    .unwrap();
    let canonical = meta.to_string();
    let fields: Vec<String> = canonical.split('.').map(|s| s.to_string()).collect();
    assert_eq!(fields.len(), 6);
    for perm in permutations(&fields) {
        let joined = perm.join(".");
        if joined == canonical {
            assert_eq!(BuildMeta::parse(&joined), Some(meta.clone()));
        } else if perm[0] == fields[2]
            && perm[2] == fields[0]
            && perm[1] == fields[1]
            && perm[3..] == fields[3..]
        {
            // Both branch (pos 0) and actor (pos 2) are unprefixed slugs;
            // swapping only them parses with flipped fields, not the original.
            let parsed = BuildMeta::parse(&joined).expect("slug swap parses structurally");
            assert_eq!(parsed.branch, meta.actor);
            assert_eq!(parsed.actor, meta.branch);
            assert_ne!(parsed, meta);
        } else {
            assert_eq!(
                BuildMeta::parse(&joined),
                None,
                "permutation {joined} must reject"
            );
        }
    }
    // The four-field form (no Actions provenance).
    let plain = BuildMeta::new("main", &sha(3), "drew", "20261215T121500Z", None).unwrap();
    let canonical = plain.to_string();
    let fields: Vec<String> = canonical.split('.').map(|s| s.to_string()).collect();
    for perm in permutations(&fields) {
        let joined = perm.join(".");
        if joined == canonical {
            assert_eq!(BuildMeta::parse(&joined), Some(plain.clone()));
        } else if perm[0] == fields[2]
            && perm[2] == fields[0]
            && perm[1] == fields[1]
            && perm[3..] == fields[3..]
        {
            let parsed = BuildMeta::parse(&joined).expect("slug swap parses structurally");
            assert_eq!(parsed.branch, plain.actor);
            assert_eq!(parsed.actor, plain.branch);
            assert_ne!(parsed, plain);
        } else {
            assert_eq!(
                BuildMeta::parse(&joined),
                None,
                "permutation {joined} must reject"
            );
        }
    }
    // Round-trip: serialize(parse(x)) == x for valid sections.
    assert_eq!(BuildMeta::parse(&canonical).unwrap().to_string(), canonical);
}

/// Oracle: `derivation-shape` (R-PRE-4) — derived strings match
/// the #8566 grammar and never collide with the clean form (or
/// with the minted form: they carry no §7.3 metadata).
#[test]
fn oracle_derivation_shape() {
    proptest!(sim_config(), |(
        minor in 0u64..100, patch in 0u64..100, distance in 0u64..500, seed in 1u64..10_000
    )| {
        let last = CleanVersion { minor, patch };
        let short = &sha(seed)[..7];
        let derived = derived_version(Some(last), distance, short);
        prop_assert_eq!(derived.clone(), format!("{}-dev.{distance}+g{short}", last.bump_patch()));
        let parsed = Version::parse_lenient(&derived).unwrap();
        prop_assert_eq!(classify_version(&parsed), VersionKind::DerivedPrerelease);
        prop_assert_eq!(parsed.dev, Some(distance));
        prop_assert!(!parsed.is_clean());
        // A derived string is not a release-tag version.
        prop_assert_eq!(Version::parse(&derived), None);
    });
    assert_eq!(derived_version(None, 0, "abc1234"), "0.1.0-dev.0+gabc1234");
}

/// Oracle: `dirty-never-deploys` (R-PRE-5) — no deploy accepts an
/// artifact whose version carries `.dirty`; planner output never
/// carries the marker.
#[test]
fn oracle_dirty_never_deploys() {
    // A dirty prerelease cannot be released.
    let meta = BuildMeta {
        branch: "main".to_string(),
        sha: sha(5),
        actor: "drew".to_string(),
        datetime: dt(5),
        run: None,
        attempt: None,
        dirty: true,
    };
    let version = Version {
        core: CleanVersion { minor: 2, patch: 2 },
        dev: Some(1),
        meta: Some(meta),
        raw_meta: None,
    };
    let att = Attestation {
        unit: REPO_UNIT.to_string(),
        version: version.to_string(),
        commit: sha(5),
        gate: "main-gate".to_string(),
        runs: gate_runs(&sha(5)),
        actor: "drew".to_string(),
        tool: "fleet".to_string(),
        tool_version: "0.4.3-dev.7+g1a2b3c4".to_string(),
        timestamp: ts(5),
        minted_with: Vec::new(),
    };
    let mut record = Record::default();
    record.tags.push(TagRecord {
        name: tag_name(REPO_UNIT, &version),
        unit: REPO_UNIT.to_string(),
        version: version.clone(),
        commit: sha(5),
        attested: true,
        attestation: Some(att),
        deploy_seq: 1,
    });
    let req = release_request(&tag_name(REPO_UNIT, &version), &sha(5));
    assert_eq!(plan_release(&record, &req), Err(Refusal::DirtyArtifact));
    // Local builds mark dirty only in the derived form.
    let dirty = local_build_version(None, 3, "abc1234", true);
    assert!(analyze_version(&dirty).unwrap().dirty);
    assert!(
        !analyze_version(&local_build_version(None, 3, "abc1234", false))
            .unwrap()
            .dirty
    );
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..8))| {
        let (record, _) = run_ops(&ops, false);
        for tag in &record.tags {
            prop_assert!(!tag.version.is_dirty());
        }
    });
}

/// Oracle: `counter-from-record` (R-PRE-6) — deleting all local
/// state and recomputing from tags+ledger yields the same counter
/// as the stateful computation. Here the "state" is rebuilt from
/// tag names + rendered attestations only.
#[test]
fn oracle_counter_from_record() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (record, _) = run_ops(&ops, false);
        let mut rebuilt = Record::default();
        for tag in &record.tags {
            let text = tag.attestation.as_ref().map(|a| a.render());
            rebuilt.tags.push(TagRecord::from_tag(
                &tag.name, &tag.commit, text.as_deref(), tag.deploy_seq,
            ).unwrap());
        }
        rebuilt.ledger = record.ledger.clone();
        prop_assert_eq!(&rebuilt, &record, "record round-trips through names + attestations");
        let mut keys: Vec<LineKey> = record.tags.iter()
            .filter(|t| t.version.dev.is_some())
            .map(|t| LineKey {
                unit: t.unit.clone(),
                core: t.version.core,
                refslug: t.version.meta.as_ref().unwrap().branch.clone(),
            })
            .collect();
        keys.push(LineKey {
            unit: "pm".to_string(),
            core: CleanVersion { minor: 9, patch: 9 },
            refslug: "feat-flags-ui".to_string(),
        });
        for key in keys {
            prop_assert_eq!(next_counter(&rebuilt, &key), next_counter(&record, &key));
        }
    });
}

/// Oracle: `clean-order-is-lexicographic` (R-ORD-1) — comparison
/// agrees with lexicographic (minor, patch) order on random
/// same-line pairs, and cross-line comparison is refused, never
/// guessed.
#[test]
fn oracle_clean_order_is_lexicographic() {
    proptest!(sim_config(), |(
        a in (0u64..500, 0u64..500), b in (0u64..500, 0u64..500),
        u1 in 0usize..UNITS.len(), u2 in 0usize..UNITS.len()
    )| {
        let va = Version::clean(CleanVersion { minor: a.0, patch: a.1 });
        let vb = Version::clean(CleanVersion { minor: b.0, patch: b.1 });
        prop_assert_eq!(cmp_same_line(&va, &vb), a.cmp(&b));
        let ta = ParsedTag { unit: UNITS[u1].to_string(), version: va };
        let tb = ParsedTag { unit: UNITS[u2].to_string(), version: vb };
        if u1 == u2 {
            prop_assert_eq!(cmp_tags(&ta, &tb), Some(a.cmp(&b)));
        } else {
            prop_assert_eq!(cmp_tags(&ta, &tb), None);
        }
    });
}

/// Oracle: `prerelease-sandwich` (R-ORD-3) — for random cores and
/// counters, `0.Y.Z < 0.Y.(Z+1)-dev.k < 0.Y.(Z+1)`, same-core
/// prereleases compare by counter numerically, and build metadata
/// never affects precedence.
#[test]
fn oracle_prerelease_sandwich() {
    proptest!(sim_config(), |(
        minor in 0u64..100, patch in 0u64..100, k1 in 1u64..1000, k2 in 1u64..1000
    )| {
        let prev_clean = Version::clean(CleanVersion { minor, patch });
        let core = CleanVersion { minor, patch: patch + 1 };
        let pre = |k: u64| Version { core, dev: Some(k), meta: None, raw_meta: None };
        let next_clean = Version::clean(core);
        prop_assert_eq!(cmp_same_line(&prev_clean, &pre(k1)), Ordering::Less);
        prop_assert_eq!(cmp_same_line(&pre(k1), &next_clean), Ordering::Less);
        prop_assert_eq!(cmp_same_line(&pre(k1), &pre(k2)), k1.cmp(&k2));
        // Metadata is identity, not precedence.
        let with_meta = Version {
            core,
            dev: Some(k1),
            meta: None,
            raw_meta: Some("g1a2b3c4".to_string()),
        };
        prop_assert_eq!(cmp_same_line(&pre(k1), &with_meta), Ordering::Equal);
    });
}

/// Oracle: `latest-is-a-pointer` (R-ORD-4) — marking/unmarking
/// latest changes no tag and no version comparison result.
#[test]
fn oracle_latest_is_a_pointer() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..6))| {
        let (record, _) = run_ops(&ops, false);
        let commit = sha(777);
        let mut req = base_request(&commit, 777);
        req.units = vec![change("pm", ChangeClass::Fix)];
        let marked = plan_deploy(&record, &registry(), &req).unwrap();
        req.mark_latest_opt_out = true;
        let unmarked = plan_deploy(&record, &registry(), &req).unwrap();
        prop_assert!(marked.mark_latest);
        prop_assert!(!unmarked.mark_latest);
        let names = |p: &DeployPlan| p.all_tags().map(|t| t.name.clone()).collect::<Vec<_>>();
        prop_assert_eq!(names(&marked), names(&unmarked));
        let a = publish(&record, &marked).unwrap();
        let b = publish(&record, &unmarked).unwrap();
        prop_assert_eq!(&a.tags, &b.tags);
        prop_assert_eq!(a.last_clean("pm"), b.last_clean("pm"));
    });
}

/// Oracle: `attestation-complete` (R-ATT-1) — every minted tag's
/// annotation parses and carries every required field.
#[test]
fn oracle_attestation_complete() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 0..10))| {
        let (record, _) = run_ops(&ops, false);
        for tag in &record.tags {
            let att = tag.attestation.as_ref().expect("minted tags carry attestations");
            prop_assert!(att.is_complete(), "attestation for {} complete", tag.name);
            let rendered = att.render();
            let parsed_att = Attestation::parse(&rendered);
            prop_assert_eq!(parsed_att.as_ref(), Some(att));
            prop_assert_eq!(&att.unit, &tag.unit);
            prop_assert_eq!(&att.version, &tag.version.to_string());
            prop_assert_eq!(&att.commit, &tag.commit);
        }
    });
}

/// Oracle: `ledger-mirrors-tags` (R-ATT-2) — the multiset of
/// (unit, version, commit) in the ledger equals that of attested
/// tags, modulo entries whose disagreement has been reported;
/// every planted disagreement is reported exactly once.
#[test]
fn oracle_ledger_mirrors_tags() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 1..8))| {
        let (record, _) = run_ops(&ops, false);
        prop_assert!(ledger_disagreements(&record).is_empty());
        prop_assert!(tag_set_disagreements(&record).is_empty());
        // Remove one entry: exactly one LedgerMissing report.
        let mut tampered = record.clone();
        let removed = tampered.ledger.remove(0);
        let reports = ledger_disagreements(&tampered);
        prop_assert_eq!(reports, vec![Disagreement::LedgerMissing {
            unit: removed.unit.clone(),
            version: removed.version.clone(),
            commit: removed.commit.clone(),
        }]);
        // Add a bogus entry: exactly one LedgerExtra report.
        let mut tampered = record.clone();
        tampered.ledger.push(LedgerEntry {
            unit: "pm".to_string(),
            version: "0.99.0".to_string(),
            commit: sha(424_242),
            deploy_seq: 999,
        });
        let reports = ledger_disagreements(&tampered);
        prop_assert_eq!(reports.len(), 1);
        prop_assert!(matches!(reports[0], Disagreement::LedgerExtra { .. }),
            "expected a LedgerExtra disagreement");
    });
}

/// Oracle: `concurrent-deploys-serialize` (R-CON-1) — two deploys
/// racing on one line produce the same final tag set as some
/// sequential order of the two, with no duplicate or skipped
/// versions: the loser's publication refuses, it re-reads,
/// recomputes, and retries onto the winner's state.
#[test]
fn oracle_concurrent_deploys_serialize() {
    proptest!(sim_config(), |(prefix in prop::collection::vec(op_strategy(), 0..5))| {
        let (record, _) = run_ops(&prefix, false);
        let repo_before = record.last_clean(REPO_UNIT);
        let commit_a = sha(90_001);
        let commit_b = sha(90_002);
        let mut req_a = base_request(&commit_a, 90_001);
        req_a.units = vec![change("pm", ChangeClass::Fix)];
        let mut req_b = base_request(&commit_b, 90_002);
        req_b.units = vec![change("id", ChangeClass::Feature)];
        let plan_a = plan_deploy(&record, &registry(), &req_a).unwrap();
        let plan_b = plan_deploy(&record, &registry(), &req_b).unwrap();
        // Both computed the same repo version from the same state.
        let after_a = publish(&record, &plan_a).expect("winner publishes");
        let raced = publish(&after_a, &plan_b);
        prop_assert!(matches!(raced, Err(Refusal::TagTakenByDifferentCommit { .. })),
            "loser's stale plan must refuse, got {:?}", raced);
        // Re-read, recompute, retry: lands on top of the winner.
        let plan_b2 = plan_deploy(&after_a, &registry(), &req_b).unwrap();
        let after_b = publish(&after_a, &plan_b2).expect("retry publishes");
        // The repo line advanced by exactly two patches from the
        // pre-race state — no skip, no duplicate.
        let want = match repo_before {
            None => CleanVersion { minor: 1, patch: 1 },
            Some(v) => CleanVersion { minor: v.minor, patch: v.patch + 2 },
        };
        prop_assert_eq!(after_b.last_clean(REPO_UNIT), Some(want));
        let mut names: Vec<&String> = after_b.tags.iter().map(|t| &t.name).collect();
        names.sort();
        names.dedup();
        prop_assert_eq!(names.len(), after_b.tags.len(), "no duplicate tag names");
        prop_assert!(ledger_disagreements(&after_b).is_empty());
        prop_assert!(tag_set_disagreements(&after_b).is_empty());
    });
}

/// Oracle: `deploy-tag-set-atomic` (R-CON-2) — after any
/// interleaving (including failed stale publications), every repo
/// tag's annotated unit-tag list resolves to existing tags at the
/// same commit, and the ledger mirrors the tags.
#[test]
fn oracle_deploy_tag_set_atomic() {
    proptest!(sim_config(), |(ops in prop::collection::vec(op_strategy(), 1..10))| {
        let mut sim = Sim::new(false);
        let mut stale: Option<DeployPlan> = None;
        for op in &ops {
            if let Some(old) = &stale {
                // A stale plan may refuse (expected) or roll
                // forward; either way the record stays consistent.
                if let Ok(record) = publish(&sim.record, old) {
                    sim.record = record;
                }
            }
            prop_assert!(tag_set_disagreements(&sim.record).is_empty());
            prop_assert!(ledger_disagreements(&sim.record).is_empty());
            let (plan, _) = sim.apply(op);
            stale = Some(plan);
        }
        prop_assert!(tag_set_disagreements(&sim.record).is_empty());
        prop_assert!(ledger_disagreements(&sim.record).is_empty());
    });
}

/// Oracle: `redeploy-idempotent` (R-CON-3) — deploy; deploy again
/// identically; the tag set after the second run equals the tag
/// set after the first.
#[test]
fn oracle_redeploy_idempotent() {
    proptest!(sim_config(), |(
        picks in prop::collection::vec((0usize..UNITS.len(), any::<bool>()), 0..=3),
        feature in any::<bool>()
    )| {
        let commit = sha(777);
        let mut req = base_request(&commit, 777);
        let dedup: BTreeMap<usize, ChangeClass> = picks.iter()
            .map(|(idx, f)| (*idx, if *f { ChangeClass::Feature } else { ChangeClass::Fix }))
            .collect();
        req.units = dedup.iter().map(|(idx, class)| change(UNITS[*idx], *class)).collect();
        if feature {
            req.ref_name = "feat/flags-ui".to_string();
            req.commit_on_main = false;
        }
        let empty = Record::default();
        let first = plan_deploy(&empty, &registry(), &req).unwrap();
        let record = publish(&empty, &first).unwrap();
        let second = plan_deploy(&record, &registry(), &req).unwrap();
        prop_assert!(second.minted.is_empty(), "identical redeploy mints nothing");
        let first_names: BTreeSet<&String> = first.all_tags().map(|t| &t.name).collect();
        let second_names: BTreeSet<&String> = second.all_tags().map(|t| &t.name).collect();
        prop_assert_eq!(first_names, second_names);
        let republished = publish(&record, &second).unwrap();
        prop_assert_eq!(republished, record);
    });
}

/// Reporting surface (#25900 scope: "fleet version / capabilities
/// report all of it") — the core's analysis classifies the forms
/// the binary itself reports: clean, minted prerelease (§7.3
/// metadata fields), and derived prerelease (#8566 form).
#[test]
fn version_analysis_reporting() {
    let clean = analyze_version("0.4.2").unwrap();
    assert_eq!(clean.kind, VersionKind::Clean);
    assert_eq!(clean.core, CleanVersion { minor: 4, patch: 2 });

    let derived = analyze_version("0.4.3-dev.7+g1a2b3c4").unwrap();
    assert_eq!(derived.kind, VersionKind::DerivedPrerelease);
    assert_eq!(derived.counter, Some(7));
    assert_eq!(derived.sha.as_deref(), Some("1a2b3c4"));
    assert!(!derived.dirty);

    let branched = analyze_version("0.4.3-dev.7+g1a2b3c4.ws-h-versioning").unwrap();
    assert_eq!(branched.branch.as_deref(), Some("ws-h-versioning"));

    let minted = analyze_version(&format!(
        "0.7.0-dev.2+feat-flags-ui.g{}.drew.dt20261215T121500Z",
        sha(9)
    ))
    .unwrap();
    assert_eq!(minted.kind, VersionKind::MintedPrerelease);
    assert_eq!(minted.branch.as_deref(), Some("feat-flags-ui"));
    assert_eq!(minted.actor.as_deref(), Some("drew"));
    assert_eq!(minted.datetime.as_deref(), Some("20261215T121500Z"));
    assert!(minted.summary().contains("minted prerelease of 0.7.0"));
}

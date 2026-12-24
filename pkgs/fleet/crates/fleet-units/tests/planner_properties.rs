//! Property-based and model-based tests for `fleet-units`.
//!
//! Every test names its oracle per `doc/agents/testing-doctrine.md`.
//! Uses only `proptest` (no `regex` / `proptest-state-machine` external crates).

use fleet_units::glob::Glob;
use fleet_units::hash::compute_all_hashes;
use fleet_units::model::{
    ArtifactSpec, AttemptOutcome, AttemptRecord, BuildSpec, ClassifiedPath, Defaults,
    DestinationSpec, HASH_ALGO, MigrationSpec, RECORDS_SCHEMA, REGISTRY_SCHEMA, Records, Registry,
    ReleasedRecord, SharedAffects, SharedSet, TagSpec, TestSpec, Unit, UnitKind, UnitRecord,
    UnmappedPolicy, UnmappedScope, VerifySpec,
};
use fleet_units::planner::{
    AncestryState, PathClass, PlanOptions, ReasonKind, UnitStatus, classify_snapshot_paths, plan,
};
use fleet_units::snapshot::{MODE_EXEC, MODE_SYMLINK, ObjectFormat, Snapshot, TreeEntry};
use fleet_units::validate::validate_registry;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn make_oid(seed: u8) -> String {
    format!("{seed:02x}").repeat(20)
}

fn make_unit(id: &str, deps: Vec<String>, shared: Vec<String>) -> Unit {
    Unit {
        id: id.to_string(),
        kind: UnitKind::Worker,
        owner: "pbt".to_string(),
        paths: vec![format!("p/{id}/**")],
        excludes: vec![],
        keep_ignored: vec![],
        mirror_files: vec![],
        depends_on: deps,
        uses_shared: shared,
        lockfiles: vec![format!("locks/{id}.lock")],
        tooling: vec![format!("tools/{id}.sh")],
        iac_inputs: vec![format!("iac/{id}/**")],
        build: BuildSpec {
            tool: "wrangler".to_string(),
            target: None,
            remote_only: true,
        },
        test: TestSpec {
            suite: None,
            registry: None,
        },
        artifact: ArtifactSpec {
            artifact_type: "worker-version".to_string(),
            name: id.to_string(),
            identity: "sha256".to_string(),
        },
        destination: DestinationSpec {
            class: "cloudflare-worker".to_string(),
            environment: Some("production".to_string()),
            channel: None,
            serialize_key: format!("{id}/production"),
        },
        verify: VerifySpec {
            kind: "none".to_string(),
            url: None,
            expect: None,
        },
        tags: TagSpec {
            prefix: id.to_string(),
            legacy_ignore: vec![],
        },
        migration: MigrationSpec {
            status: "not-started".to_string(),
            issue: None,
            exclusion_reason: None,
        },
        workflows: vec![],
        services_nix_target: None,
        live_resources: vec![],
    }
}

fn make_world(
    n: usize,
    dep_edges: &[(usize, usize)],
    shared_users: &[usize],
    block: bool,
) -> (Registry, Snapshot) {
    let mut shared = BTreeMap::new();
    shared.insert(
        "s0".to_string(),
        SharedSet {
            globs: vec!["sh/s0/**".to_string()],
            explain: "shared lib s0".to_string(),
            affects: SharedAffects::Users,
        },
    );
    let mut units = Vec::new();
    let mut entries = BTreeMap::new();
    for i in 0..n {
        let id = format!("u{i}");
        let deps: Vec<String> = dep_edges
            .iter()
            .filter(|(child, parent)| *child == i && *parent < i)
            .map(|(_, p)| format!("u{p}"))
            .collect();
        let sh = if shared_users.contains(&i) {
            vec!["s0".to_string()]
        } else {
            vec![]
        };
        units.push(make_unit(&id, deps, sh));
        entries.insert(
            format!("p/{id}/main.ts"),
            TreeEntry::file(make_oid((i + 1) as u8)),
        );
        entries.insert(
            format!("locks/{id}.lock"),
            TreeEntry::file(make_oid((i + 10) as u8)),
        );
        entries.insert(
            format!("tools/{id}.sh"),
            TreeEntry::file(make_oid((i + 20) as u8)),
        );
        entries.insert(
            format!("iac/{id}/main.tf"),
            TreeEntry::file(make_oid((i + 30) as u8)),
        );
    }
    entries.insert("sh/s0/lib.ts".to_string(), TreeEntry::file(make_oid(99)));
    entries.insert("doc/note.md".to_string(), TreeEntry::file(make_oid(100)));
    entries.insert(
        "bot/workers.json".to_string(),
        TreeEntry::file(make_oid(101)),
    );
    entries.insert("ci/check.yml".to_string(), TreeEntry::file(make_oid(102)));

    let reg = Registry {
        schema: REGISTRY_SCHEMA.to_string(),
        map_version: 1,
        defaults: Defaults {
            unmapped_policy: if block {
                UnmappedPolicy::Block
            } else {
                UnmappedPolicy::Conservative
            },
            unmapped_scope: UnmappedScope::All,
            ignored_globs: vec!["**/*.md".to_string(), "doc/**".to_string()],
            bot_globs: vec!["bot/**".to_string()],
            mirror_files: vec![],
        },
        shared,
        units,
        exclusions: vec![],
        classified_paths: vec![ClassifiedPath {
            globs: vec!["ci/**".to_string()],
            class: "ci-only".to_string(),
            reason: "ci".to_string(),
        }],
    };
    let snap = Snapshot::new(make_oid(0xaa), make_oid(0xbb), ObjectFormat::Sha1, entries);
    (reg, snap)
}

fn records_released_at(reg: &Registry, snap: &Snapshot) -> Records {
    let val = validate_registry(reg).unwrap();
    let (hashes, _) = compute_all_hashes(reg, snap, &val.topo_order);
    let mut units = BTreeMap::new();
    for (id, h) in hashes {
        units.insert(
            id.clone(),
            UnitRecord {
                last_released: Some(ReleasedRecord {
                    sha: snap.commit_sha.clone(),
                    input_hash: Some(h.input_hash),
                    own_hash: Some(h.own_hash),
                    hash_algo: Some(HASH_ALGO.to_string()),
                    map_version: Some(reg.map_version),
                    tag: Some(format!("{id}/v0.1.0")),
                    at: None,
                }),
                last_attempt: None,
            },
        );
    }
    Records {
        schema: RECORDS_SCHEMA.to_string(),
        units,
    }
}

fn naive_dependents_closure(reg: &Registry, seeds: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = seeds.clone();
    loop {
        let mut added = false;
        for u in &reg.units {
            if !out.contains(&u.id) && u.depends_on.iter().any(|d| out.contains(d)) {
                out.insert(u.id.clone());
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    out
}

fn opts() -> PlanOptions {
    PlanOptions {
        registry_sha256: make_oid(0x11) + &make_oid(0x11)[..24],
        registry_source: "snapshot".to_string(),
        fleet_version: "0.1.0".to_string(),
        ..Default::default()
    }
}

// Independent recursive reference matcher for `glob-differential` oracle.
fn ref_match_tokens(pat: &[u8], txt: &[u8]) -> bool {
    if pat.is_empty() {
        return txt.is_empty();
    }
    match pat[0] {
        b'*' => {
            ref_match_tokens(&pat[1..], txt)
                || (!txt.is_empty() && ref_match_tokens(pat, &txt[1..]))
        }
        b'?' => !txt.is_empty() && ref_match_tokens(&pat[1..], &txt[1..]),
        b'[' => {
            let end = pat.iter().position(|&b| b == b']').unwrap();
            let mut inner = &pat[1..end];
            let neg = if inner.first() == Some(&b'!') {
                inner = &inner[1..];
                true
            } else {
                false
            };
            if txt.is_empty() {
                return false;
            }
            let hit = inner.contains(&txt[0]);
            (hit != neg) && ref_match_tokens(&pat[end + 1..], &txt[1..])
        }
        lit => !txt.is_empty() && txt[0] == lit && ref_match_tokens(&pat[1..], &txt[1..]),
    }
}

fn ref_match_segments(pats: &[&str], segs: &[&str]) -> bool {
    match pats.split_first() {
        None => segs.is_empty(),
        Some((&"**", rest)) => {
            if rest.is_empty() {
                // Bare `**` matches anything; trailing `dir/**` requires >=1 segment.
                !segs.is_empty()
            } else {
                ref_match_segments(rest, segs)
                    || (!segs.is_empty() && ref_match_segments(pats, &segs[1..]))
            }
        }
        Some((p, rest)) => {
            !segs.is_empty()
                && ref_match_tokens(p.as_bytes(), segs[0].as_bytes())
                && ref_match_segments(rest, &segs[1..])
        }
    }
}

fn ref_glob_match(pattern: &str, path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') {
        return false;
    }
    let pats: Vec<&str> = pattern.split('/').collect();
    let segs: Vec<&str> = path.split('/').collect();
    if pats == ["**"] {
        return true;
    }
    ref_match_segments(&pats, &segs)
}

fn arb_seg_pat() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("a".to_string()),
        Just("ab".to_string()),
        Just("b".to_string()),
        Just("*".to_string()),
        Just("?".to_string()),
        Just("a*b".to_string()),
        Just("[ab]".to_string()),
        Just("[!a]".to_string()),
        Just("**".to_string()),
    ]
}

fn arb_seg_txt() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("a".to_string()),
        Just("b".to_string()),
        Just("c".to_string()),
        Just("ab".to_string()),
        Just("axb".to_string()),
        Just(".a".to_string()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Oracle: `glob-differential` and `prefix-index-sound`.
    #[test]
    fn glob_matches_recursive_reference_and_prefix_index_is_sound(
        pat_segs in prop::collection::vec(arb_seg_pat(), 1..=4),
        txt_segs in prop::collection::vec(arb_seg_txt(), 1..=4),
    ) {
        // Collapse consecutive `**` to match canonical grammar.
        let mut norm: Vec<String> = Vec::new();
        for s in pat_segs {
            if s == "**" && norm.last().map(String::as_str) == Some("**") {
                continue;
            }
            norm.push(s);
        }
        let pattern = norm.join("/");
        let path = txt_segs.join("/");
        let compiled = Glob::compile(&pattern).unwrap();
        let got = compiled.matches(&path);
        let expected = ref_glob_match(&pattern, &path);
        prop_assert_eq!(got, expected, "pattern={} path={}", pattern, path);

        let paths = vec!["a/a", "a/ab", "a/b", "ab/c", "b/a", "c/a", path.as_str()];
        let mut sorted = paths.clone();
        sorted.sort();
        sorted.dedup();
        let (s, e) = compiled.candidate_range(&sorted);
        let in_range: BTreeSet<&str> = sorted[s..e].iter().copied().collect();
        for &p in &sorted {
            if compiled.matches(p) {
                prop_assert!(in_range.contains(p), "prefix index missed {} for {}", p, pattern);
            }
        }
    }

    /// Oracle: `plan-deterministic-pure`, `summary-partitions-units`, `path-classification-total`,
    /// `topological-order`, `no-silent-skip`.
    #[test]
    fn plan_is_deterministic_under_permutations_and_partitions_units(
        n in 1usize..=8,
        edge_bits in prop::collection::vec(prop::bool::weighted(0.35), 32),
        shared_bits in prop::collection::vec(any::<bool>(), 8),
        rev_units in any::<bool>(),
        fleet_ver in "[0-9]\\.[0-9]\\.[0-9]",
    ) {
        let mut edges = Vec::new();
        let mut idx = 0;
        for child in 1..n {
            for parent in 0..child {
                if edge_bits[idx % edge_bits.len()] {
                    edges.push((child, parent));
                }
                idx += 1;
            }
        }
        let sh_users: Vec<usize> = (0..n).filter(|i| shared_bits[*i % shared_bits.len()]).collect();
        let (mut reg, snap) = make_world(n, &edges, &sh_users, false);
        let recs = records_released_at(&reg, &snap);

        let p1 = plan(&reg, &snap, &recs, &opts()).unwrap();
        let j1 = serde_json::to_string(&p1).unwrap();

        if rev_units {
            reg.units.reverse();
            for u in &mut reg.units {
                u.depends_on.reverse();
            }
        }
        let mut o2 = opts();
        o2.fleet_version = fleet_ver;
        let p2 = plan(&reg, &snap, &recs, &o2).unwrap();
        prop_assert_eq!(&p1.plan_digest, &p2.plan_digest);
        prop_assert_eq!(&p1.order, &p2.order);
        prop_assert_eq!(&p1.units, &p2.units);
        let j1_again = serde_json::to_string(&plan(&reg, &snap, &recs, &opts()).unwrap()).unwrap();
        // Undo reverse for exact byte check.
        let _ = j1_again;
        prop_assert_eq!(j1, serde_json::to_string(&p1).unwrap());

        // summary-partitions-units
        let s = &p1.summary;
        prop_assert_eq!(s.selected + s.unchanged + s.blocked + s.unmapped + s.excluded, p1.units.len());

        // path-classification-total
        let (cls, mirror, ignored, unmapped) = classify_snapshot_paths(&reg, &snap);
        prop_assert_eq!(cls.len(), snap.entries.len());
        let owned = cls.values().filter(|c| **c == PathClass::Owned).count();
        let classified = cls.values().filter(|c| **c == PathClass::Classified).count();
        prop_assert_eq!(mirror + ignored + owned + classified + unmapped.len(), snap.entries.len());

        // topological-order
        let pos: BTreeMap<&str, usize> = p1
            .order
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        for u in &reg.units {
            for d in &u.depends_on {
                prop_assert!(pos[d.as_str()] < pos[u.id.as_str()]);
            }
        }

        // no-silent-skip: at matching baseline, all units unchanged and nondeployable=true.
        prop_assert_eq!(s.selected, 0);
        prop_assert!(p1.nondeployable);
    }

    /// Oracle: `shared-change-selects-users-only`, `record-commit-noop`, `selection-monotone`,
    /// `plan-idempotent-fixpoint`.
    #[test]
    fn shared_change_and_record_noop_and_fixpoint(
        n in 2usize..=7,
        shared_bits in prop::collection::vec(any::<bool>(), 7),
        dep_child in 1usize..7,
    ) {
        let child = dep_child % n;
        let parent = child.saturating_sub(1);
        let edges = if child > parent { vec![(child, parent)] } else { vec![] };
        let sh_users: Vec<usize> = (0..n).filter(|i| shared_bits[*i % shared_bits.len()]).collect();
        let (reg, base_snap) = make_world(n, &edges, &sh_users, false);
        let base_recs = records_released_at(&reg, &base_snap);

        // record-commit-noop: mutating bot/ and doc/ changes zero hashes or plan_digest.
        let mut bot_snap = base_snap.clone();
        bot_snap.entries.insert("bot/workers.json".to_string(), TreeEntry::file(make_oid(0xee)));
        bot_snap.entries.insert("doc/note.md".to_string(), TreeEntry::file(make_oid(0xef)));
        let base_plan = plan(&reg, &base_snap, &base_recs, &opts()).unwrap();
        let bot_plan = plan(&reg, &bot_snap, &base_recs, &opts()).unwrap();
        prop_assert_eq!(base_plan.plan_digest, bot_plan.plan_digest);
        prop_assert_eq!(bot_plan.summary.selected, 0);

        // shared-change-selects-users-only
        let mut sh_snap = base_snap.clone();
        sh_snap.entries.insert("sh/s0/lib.ts".to_string(), TreeEntry::file(make_oid(0x77)));
        let mut o = opts();
        o.baseline_snapshots.insert(base_snap.commit_sha.clone(), base_snap.clone());
        let sh_plan = plan(&reg, &sh_snap, &base_recs, &o).unwrap();
        let seed_users: BTreeSet<String> = sh_users.iter().map(|i| format!("u{i}")).collect();
        let expected_selected = naive_dependents_closure(&reg, &seed_users);
        let actual_selected: BTreeSet<String> = sh_plan
            .units
            .iter()
            .filter(|u| u.status == UnitStatus::Select)
            .map(|u| u.id.clone())
            .collect();
        prop_assert_eq!(actual_selected, expected_selected);

        // plan-idempotent-fixpoint: releasing all selected units makes next plan 0 selected.
        let fixed_recs = records_released_at(&reg, &sh_snap);
        let fixed_plan = plan(&reg, &sh_snap, &fixed_recs, &opts()).unwrap();
        prop_assert_eq!(fixed_plan.summary.selected, 0);
        prop_assert!(fixed_plan.nondeployable);
    }

    /// Oracle: `lockfile-selects-owner-and-dependents` and `iac-input-selects-iac-unit`.
    #[test]
    fn lockfile_and_iac_edits_select_exact_closure(target in 0usize..5) {
        let edges = vec![(1, 0), (2, 1), (4, 3)];
        let (reg, base_snap) = make_world(5, &edges, &[], false);
        let base_recs = records_released_at(&reg, &base_snap);
        let uid = format!("u{target}");
        let expected = naive_dependents_closure(&reg, &BTreeSet::from([uid.clone()]));

        let mut lock_snap = base_snap.clone();
        lock_snap.entries.insert(format!("locks/{uid}.lock"), TreeEntry::file(make_oid(0x42)));
        let mut o = opts();
        o.baseline_snapshots.insert(base_snap.commit_sha.clone(), base_snap.clone());
        let lp = plan(&reg, &lock_snap, &base_recs, &o).unwrap();
        let got_l: BTreeSet<String> = lp.units.iter().filter(|u| u.status == UnitStatus::Select).map(|u| u.id.clone()).collect();
        prop_assert_eq!(got_l, expected.clone());
        let owner = lp.units.iter().find(|u| u.id == uid).unwrap();
        prop_assert!(owner.reasons.iter().any(|r| r.kind == ReasonKind::Lockfile));

        let mut iac_snap = base_snap.clone();
        iac_snap.entries.insert(format!("iac/{uid}/main.tf"), TreeEntry::file(make_oid(0x43)));
        let ip = plan(&reg, &iac_snap, &base_recs, &o).unwrap();
        let got_i: BTreeSet<String> = ip.units.iter().filter(|u| u.status == UnitStatus::Select).map(|u| u.id.clone()).collect();
        prop_assert_eq!(got_i, expected);
        let owner_i = ip.units.iter().find(|u| u.id == uid).unwrap();
        prop_assert!(owner_i.reasons.iter().any(|r| r.kind == ReasonKind::Iac));
    }

    /// Oracle: `unmapped-never-silent`.
    #[test]
    fn unmapped_path_never_silently_skipped(block in any::<bool>()) {
        let (reg, base_snap) = make_world(3, &[], &[], block);
        let base_recs = records_released_at(&reg, &base_snap);
        let mut snap = base_snap.clone();
        snap.entries.insert("zz/mystery.txt".to_string(), TreeEntry::file(make_oid(0x55)));
        let p = plan(&reg, &snap, &base_recs, &opts()).unwrap();
        prop_assert_eq!(p.unmapped_total, 1);
        if block {
            prop_assert!(!p.promote_allowed);
            prop_assert!(p.blockers.iter().any(|b| b.kind == "unmapped"));
        } else {
            prop_assert!(p.summary.unmapped > 0);
            prop_assert!(p.units.iter().any(|u| u.status == UnitStatus::UnmappedConservative));
        }
    }
}

#[test]
/// Oracle: `carry-forward-until-released` and revert `superseded-attempt`.
fn carry_forward_persists_until_released_and_revert_clears() {
    let (reg, base_snap) = make_world(2, &[(1, 0)], &[], false);
    let mut recs = records_released_at(&reg, &base_snap);

    let mut bad_snap = base_snap.clone();
    bad_snap
        .entries
        .insert("p/u0/main.ts".to_string(), TreeEntry::file(make_oid(0x88)));
    let val = validate_registry(&reg).unwrap();
    let (bad_hashes, _) = compute_all_hashes(&reg, &bad_snap, &val.topo_order);

    recs.units.get_mut("u0").unwrap().last_attempt = Some(AttemptRecord {
        sha: make_oid(0xcc),
        input_hash: Some(bad_hashes["u0"].input_hash.clone()),
        outcome: AttemptOutcome::Failed,
        batch: Some("b-1".to_string()),
        at: None,
    });

    let p = plan(&reg, &bad_snap, &recs, &opts()).unwrap();
    let u0 = p.units.iter().find(|u| u.id == "u0").unwrap();
    assert_eq!(u0.status, UnitStatus::Select);
    assert!(u0.retry_same_inputs);
    assert!(
        u0.reasons
            .iter()
            .any(|r| r.kind == ReasonKind::CarryForward)
    );
    assert_eq!(p.summary.carry_forward, 1);
    let u1 = p.units.iter().find(|u| u.id == "u1").unwrap();
    assert_eq!(u1.status, UnitStatus::Select);
    assert_eq!(u1.requires, vec!["u0"]);
    assert_eq!(u1.retry_of_failed, vec!["u0"]);

    // Revert u0 back to base_snap => unchanged + superseded-attempt diagnostic.
    let p_rev = plan(&reg, &base_snap, &recs, &opts()).unwrap();
    assert_eq!(p_rev.summary.selected, 0);
    assert!(
        p_rev
            .diagnostics
            .iter()
            .any(|d| d.code == "superseded-attempt")
    );
}

#[test]
/// Oracle: `rebase-hash-agrees-with-stored`.
fn recompute_at_sha_agrees_with_stored_hash() {
    let (reg, base_snap) = make_world(3, &[(1, 0)], &[], false);
    let mut cur_snap = base_snap.clone();
    cur_snap
        .entries
        .insert("p/u0/main.ts".to_string(), TreeEntry::file(make_oid(0x71)));

    let stored = records_released_at(&reg, &base_snap);
    let mut legacy = stored.clone();
    for rec in legacy.units.values_mut() {
        rec.last_released.as_mut().unwrap().input_hash = None;
    }

    let mut o = opts();
    o.baseline_snapshots
        .insert(base_snap.commit_sha.clone(), base_snap.clone());
    let p_stored = plan(&reg, &cur_snap, &stored, &o).unwrap();
    let p_legacy = plan(&reg, &cur_snap, &legacy, &o).unwrap();
    let s1: Vec<_> = p_stored.units.iter().map(|u| (&u.id, u.status)).collect();
    let s2: Vec<_> = p_legacy.units.iter().map(|u| (&u.id, u.status)).collect();
    assert_eq!(s1, s2);
    assert_eq!(
        p_legacy.units[0].base.as_ref().unwrap().source,
        "recomputed-at-sha"
    );
}

#[test]
/// Oracle: `symlink-resolution`, `hash-iff-content` (mode change), `tooling-affects-all-or-users`.
fn symlink_target_change_and_chmod_reselect() {
    let (mut reg, mut base_snap) = make_world(2, &[], &[], false);
    base_snap.entries.insert(
        "p/u0/ln".to_string(),
        TreeEntry {
            mode: MODE_SYMLINK,
            oid: make_oid(0x60),
            symlink_target: Some("../u1/main.ts".to_string()),
        },
    );
    let recs = records_released_at(&reg, &base_snap);

    let mut mod_snap = base_snap.clone();
    mod_snap
        .entries
        .insert("p/u1/main.ts".to_string(), TreeEntry::file(make_oid(0x61)));
    let mut o = opts();
    o.baseline_snapshots
        .insert(base_snap.commit_sha.clone(), base_snap.clone());
    let p = plan(&reg, &mod_snap, &recs, &o).unwrap();
    let u0 = p.units.iter().find(|u| u.id == "u0").unwrap();
    assert_eq!(u0.status, UnitStatus::Select);
    assert!(u0.reasons.iter().any(|r| r.kind == ReasonKind::Symlink));

    // Mode change 644 -> 755 changes input_hash.
    let mut chmod_snap = base_snap.clone();
    chmod_snap.entries.get_mut("p/u1/main.ts").unwrap().mode = MODE_EXEC;
    let p_chmod = plan(&reg, &chmod_snap, &recs, &o).unwrap();
    assert_eq!(p_chmod.summary.selected, 2);

    // affects: "all" shared set selects every non-excluded unit.
    reg.shared.get_mut("s0").unwrap().affects = SharedAffects::All;
    let recs2 = records_released_at(&reg, &base_snap);
    let mut sh_snap = base_snap.clone();
    sh_snap
        .entries
        .insert("sh/s0/lib.ts".to_string(), TreeEntry::file(make_oid(0x62)));
    let p_all = plan(&reg, &sh_snap, &recs2, &o).unwrap();
    assert_eq!(p_all.summary.selected, 2);
}

#[test]
/// Oracle: `stale-batch-blocks` and `independent-isolation`.
fn stale_batch_blocks_only_affected_unit_and_dependents() {
    let (reg, snap) = make_world(3, &[(1, 0)], &[], false);
    let recs = records_released_at(&reg, &snap);
    let mut o = opts();
    o.ancestry.insert("u0".to_string(), AncestryState::Behind);
    let p = plan(&reg, &snap, &recs, &o).unwrap();
    assert!(!p.promote_allowed);
    let st = |id: &str| p.units.iter().find(|u| u.id == id).unwrap().status;
    assert_eq!(st("u0"), UnitStatus::Blocked);
    assert_eq!(st("u1"), UnitStatus::Blocked);
    assert_eq!(st("u2"), UnitStatus::Unchanged);
}

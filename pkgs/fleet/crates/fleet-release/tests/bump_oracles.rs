//! Bump, kind, class-precedence, version-file, and worked examples E1–E7 tests.
//!
//! Oracles: `repo-bump-by-kind`, `feature-deploy-no-clean-tags`,
//! `class-precedence`, `changed-units-only`, `exactly-next`, `kind-is-derived`,
//! `version-file-bare`, `version-file-mirrors-tag`.

use std::collections::BTreeSet;

use fleet_release::bump::{
    ChangeClass, ClassEvidence, DeployKind, Enrollment, RefKind, derive_kind, next_version,
    parse_class_trailers, plan_version_file_updates, repo_bump, resolve_class,
};
use fleet_release::grammar::is_bare_clean_version;
use fleet_release::model::{MemBackend, MemWorld};
use fleet_release::plan::{Ancestry, Facts, Refusal, Stage, TagState, TxPlan, plan};
use fleet_release::store::{Engine, EngineConfig, EngineError, TagStore};
use fleet_release::version::Core;
use proptest::prelude::*;

mod common;

proptest! {
    #[test]
    fn oracle_repo_bump_by_kind(ops in prop::collection::vec(any::<bool>(), 1..15)) {
        let mut last_impl: Option<Core> = None;
        let mut last_spec: Option<(u64, u64)> = None;
        for is_full in ops {
            let kind = if is_full { DeployKind::Full } else { DeployKind::Standard };
            let next_impl = repo_bump(last_impl, kind).expect("repo bump succeeds");
            let next_spec = common::spec_repo_bump(last_spec, is_full);
            prop_assert_eq!(
                (next_impl.minor, next_impl.patch),
                next_spec,
                "oracle: repo-bump-by-kind matches independent spec"
            );
            if let Some(prev) = last_impl {
                prop_assert!(next_impl > prev, "oracle: repo-bump-by-kind strictly increases (R-ORD-2)");
            }
            last_impl = Some(next_impl);
            last_spec = Some(next_spec);
        }
    }

    #[test]
    fn oracle_class_precedence(
        explicit in prop::option::of(prop_oneof![Just(ChangeClass::Fix), Just(ChangeClass::Feature)]),
        merged in prop::collection::vec(prop_oneof![Just(ChangeClass::Fix), Just(ChangeClass::Feature)], 0..6),
    ) {
        let ev = ClassEvidence {
            explicit,
            merged: merged.clone(),
        };
        let expected = if let Some(e) = explicit {
            e
        } else if merged.iter().any(|c| *c == ChangeClass::Feature) {
            ChangeClass::Feature
        } else {
            ChangeClass::Fix
        };
        prop_assert_eq!(
            resolve_class(&ev),
            expected,
            "oracle: class-precedence truth table"
        );
    }

    #[test]
    fn oracle_kind_is_derived(
        on_main in any::<bool>(),
        deploy_a in any::<bool>(),
        deploy_b in any::<bool>(),
    ) {
        let enr = common::enrollment(&["pm", "id"]);
        let mut targets = BTreeSet::new();
        if deploy_a { targets.insert(common::unit("pm")); }
        if deploy_b { targets.insert(common::unit("id")); }
        let ref_kind = if on_main {
            RefKind::Main
        } else {
            RefKind::Other(common::slug("feat/x"))
        };
        let derived = derive_kind(&ref_kind, &targets, &enr, None).unwrap();
        let expected = if !on_main {
            DeployKind::Feature
        } else if deploy_a && deploy_b {
            DeployKind::Full
        } else {
            DeployKind::Standard
        };
        prop_assert_eq!(derived, expected, "oracle: kind-is-derived");

        // Contradicting declaration refuses.
        let wrong = if derived == DeployKind::Full {
            DeployKind::Standard
        } else {
            DeployKind::Full
        };
        prop_assert!(
            matches!(
                derive_kind(&ref_kind, &targets, &enr, Some(wrong)),
                Err(Refusal::KindMismatch { .. })
            ),
            "oracle: kind-is-derived refuses contradicting declared kind"
        );
    }

    #[test]
    fn oracle_version_file_bare(minor in 0u64..100, patch in 0u64..100) {
        let mut enr = common::enrollment(&["fleet"]);
        enr.version_files.insert(common::unit("fleet"), "pkgs/fleet/VERSION".to_string());
        let updates = plan_version_file_updates(&enr, &[(common::unit("fleet"), Core::new(minor, patch))]);
        prop_assert_eq!(updates.len(), 1);
        let bare = &updates[0].bare_version;
        prop_assert!(
            is_bare_clean_version(bare),
            "oracle: version-file-bare '{}'",
            bare
        );
        prop_assert!(!bare.contains('v'), "oracle: version-file-bare must not contain 'v'");
        prop_assert!(!bare.contains('/'), "oracle: version-file-bare must not contain prefix");
    }

    #[test]
    fn oracle_version_file_mirrors_tag(minor in 0u64..50, patch in 0u64..50) {
        let mut enr = common::enrollment(&["pm"]);
        enr.version_files.insert(common::unit("pm"), "pm/VERSION".to_string());
        let core = Core::new(minor, patch);
        let updates = plan_version_file_updates(&enr, &[(common::unit("pm"), core)]);
        prop_assert_eq!(&updates[0].bare_version, &format!("0.{minor}.{patch}"),
            "oracle: version-file-mirrors-tag equals clean tag core");
    }

    #[test]
    fn oracle_exactly_next(minor in 0u64..30, patch in 0u64..30, gap in 1u64..10) {
        let mut world = MemWorld::new(1_766_000_000);
        let c1 = world.commit_on_main("c1");
        let c2 = world.commit_on_main("c2");
        common::insert_attested_clean(&mut world, "pm", Core::new(minor, patch), &c1, 1, None);
        let snap = MemBackend::new(world.clone_state()).snapshot("refs/fleet/ledger").unwrap();
        let enr = common::enrollment(&["pm"]);
        let (ts, _) = TagState::build(&snap, &enr.enrolled, &[]);
        let mut facts = Facts::default();
        facts.sha_on_main = Some(true);
        facts.ancestry.insert((c1, c2.clone()), Ancestry::Ancestor);

        let mut ureq = common::make_unit_req("pm", &c2, &common::det_digest("a"), None, Some(ChangeClass::Fix));
        ureq.requested_core = Some(Core::new(minor, patch + 1 + gap));
        let req = common::make_release_req(&c2, RefKind::Main, vec![ureq], enr, Stage::OneGo, 1_766_000_100);
        let res = plan(&ts, &snap.ledger, None, &facts, &req);
        prop_assert!(
            matches!(res, Err(ref rs) if rs.iter().any(|r| matches!(r, Refusal::NotExactlyNext { .. }))),
            "oracle: exactly-next refuses gap version"
        );
    }
}

#[test]
fn oracle_feature_deploy_no_clean_tags() {
    let mut world = MemWorld::new(1_766_000_000);
    let main_c = world.commit_on_main("main1");
    let feat_c = world.commit_on_branch(&main_c, "feat1");
    common::insert_attested_clean(&mut world, "repo", Core::new(0, 4), &main_c, 1, None);
    let before_clean: BTreeSet<String> = world
        .tags
        .keys()
        .filter(|k| fleet_release::is_clean_tag(k))
        .cloned()
        .collect();

    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    let ureq = common::make_unit_req(
        "pm",
        &feat_c,
        &common::det_digest("feat"),
        None,
        Some(ChangeClass::Feature),
    );
    let req = common::make_release_req(
        &feat_c,
        RefKind::Other(common::slug("feat/flags-ui")),
        vec![ureq],
        enr,
        Stage::PreReleaseOnly,
        1_766_000_200,
    );
    let res = engine.release(&req).expect("feature deploy succeeds");
    assert_eq!(res.kind, DeployKind::Feature);

    backend.with_world(|w| {
        let after_clean: BTreeSet<String> = w
            .tags
            .keys()
            .filter(|k| fleet_release::is_clean_tag(k))
            .cloned()
            .collect();
        assert_eq!(
            before_clean, after_clean,
            "oracle: feature-deploy-no-clean-tags"
        );
        assert!(
            w.tags
                .keys()
                .any(|k| k.starts_with("pm/v0.1.0-dev.1+feat-flags-ui."))
        );
        assert!(
            w.tags
                .keys()
                .any(|k| k.starts_with("repo/v0.0.5-dev.1+feat-flags-ui."))
        );
    });
}

#[test]
fn oracle_changed_units_only() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    let c2 = world.commit_on_main("c2");
    let ih_same = common::det_digest("same-input");
    let ih_old = common::det_digest("old-input");
    let ih_new = common::det_digest("new-input");
    common::insert_attested_clean(&mut world, "pm", Core::new(5, 1), &c1, 1, Some(ih_old));
    common::insert_attested_clean(
        &mut world,
        "fleet",
        Core::new(7, 3),
        &c1,
        1,
        Some(ih_same.clone()),
    );
    common::insert_attested_clean(&mut world, "repo", Core::new(3, 2), &c1, 1, None);

    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm", "fleet"]);
    let u_pm = common::make_unit_req(
        "pm",
        &c2,
        &common::det_digest("pm2"),
        Some(ih_new),
        Some(ChangeClass::Feature),
    );
    let u_fleet = common::make_unit_req(
        "fleet",
        &c2,
        &common::det_digest("fl2"),
        Some(ih_same),
        Some(ChangeClass::Fix),
    );
    let req = common::make_release_req(
        &c2,
        RefKind::Main,
        vec![u_pm, u_fleet],
        enr,
        Stage::OneGo,
        1_766_000_300,
    );
    let res = engine.release(&req).expect("release succeeds");
    assert_eq!(res.repo_tag.as_deref(), Some("repo/v0.4.0"));
    assert_eq!(
        res.unit_tags.get("pm").map(String::as_str),
        Some("pm/v0.6.0")
    );
    assert!(
        !res.unit_tags.contains_key("fleet"),
        "oracle: changed-units-only"
    );
    assert_eq!(res.skipped_unchanged, vec!["fleet".to_string()]);
}

#[test]
fn worked_examples_e1_e2_e4_e5_e7() {
    // E1: Full deploy changes pm (feature) and id (fix), fleet unchanged.
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("e1-base");
    let c2 = world.commit_on_main("e1-deploy");
    common::insert_attested_clean(&mut world, "repo", Core::new(3, 2), &c1, 1, None);
    common::insert_attested_clean(
        &mut world,
        "pm",
        Core::new(5, 1),
        &c1,
        1,
        Some(common::det_digest("pm1")),
    );
    common::insert_attested_clean(
        &mut world,
        "id",
        Core::new(2, 0),
        &c1,
        1,
        Some(common::det_digest("id1")),
    );
    let ih_fleet = common::det_digest("fleet-unchanged");
    common::insert_attested_clean(
        &mut world,
        "fleet",
        Core::new(7, 3),
        &c1,
        1,
        Some(ih_fleet.clone()),
    );

    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm", "id", "fleet"]);
    let r1 = engine
        .release(&common::make_release_req(
            &c2,
            RefKind::Main,
            vec![
                common::make_unit_req(
                    "pm",
                    &c2,
                    &common::det_digest("e1-pm"),
                    Some(common::det_digest("pm2")),
                    Some(ChangeClass::Feature),
                ),
                common::make_unit_req(
                    "id",
                    &c2,
                    &common::det_digest("e1-id"),
                    Some(common::det_digest("id2")),
                    Some(ChangeClass::Fix),
                ),
                common::make_unit_req(
                    "fleet",
                    &c2,
                    &common::det_digest("e1-fl"),
                    Some(ih_fleet),
                    Some(ChangeClass::Fix),
                ),
            ],
            enr.clone(),
            Stage::OneGo,
            1_766_000_100,
        ))
        .expect("E1");
    assert_eq!(r1.repo_tag.as_deref(), Some("repo/v0.4.0"));
    assert_eq!(
        r1.unit_tags.get("pm").map(String::as_str),
        Some("pm/v0.6.0")
    );
    assert_eq!(
        r1.unit_tags.get("id").map(String::as_str),
        Some("id/v0.2.1")
    );
    assert!(!r1.unit_tags.contains_key("fleet"));

    // E2: Single-unit standard deploy of pm (fix).
    let c3 = backend.with_world_mut(|w| w.commit_on_main("e2"));
    let r2 = engine
        .release(&common::make_release_req(
            &c3,
            RefKind::Main,
            vec![common::make_unit_req(
                "pm",
                &c3,
                &common::det_digest("e2-pm"),
                Some(common::det_digest("pm3")),
                Some(ChangeClass::Fix),
            )],
            enr.clone(),
            Stage::OneGo,
            1_766_000_200,
        ))
        .expect("E2");
    assert_eq!(r2.repo_tag.as_deref(), Some("repo/v0.4.1"));
    assert_eq!(
        r2.unit_tags.get("pm").map(String::as_str),
        Some("pm/v0.6.1")
    );

    // E4: Hotfix maps to standard (patch).
    let c4 = backend.with_world_mut(|w| w.commit_on_main("e4"));
    let mut hotfix_enr = enr.clone();
    hotfix_enr.enrolled.insert(common::unit("ledger-svc"));
    backend.with_world_mut(|w| {
        common::insert_attested_clean(w, "ledger-svc", Core::new(1, 4), &c3, 3, None)
    });
    let mut req4 = common::make_release_req(
        &c4,
        RefKind::Main,
        vec![common::make_unit_req(
            "ledger-svc",
            &c4,
            &common::det_digest("e4"),
            None,
            Some(ChangeClass::Fix),
        )],
        hotfix_enr,
        Stage::OneGo,
        1_766_000_300,
    );
    req4.declared_kind = DeployKind::parse("hotfix");
    let r4 = engine.release(&req4).expect("E4 hotfix");
    assert_eq!(r4.kind, DeployKind::Standard);
    assert_eq!(r4.repo_tag.as_deref(), Some("repo/v0.4.2"));
    assert_eq!(
        r4.unit_tags.get("ledger-svc").map(String::as_str),
        Some("ledger-svc/v0.1.5")
    );

    // E5: Unit-release still bumps repo patch.
    let c5 = backend.with_world_mut(|w| w.commit_on_main("e5"));
    let mut req5 = common::make_release_req(
        &c5,
        RefKind::Main,
        vec![common::make_unit_req(
            "id",
            &c5,
            &common::det_digest("e5"),
            None,
            Some(ChangeClass::Feature),
        )],
        enr.clone(),
        Stage::OneGo,
        1_766_000_400,
    );
    req5.declared_kind = Some(DeployKind::UnitRelease);
    let r5 = engine.release(&req5).expect("E5 unit-release");
    assert_eq!(r5.repo_tag.as_deref(), Some("repo/v0.4.3"));
    assert_eq!(
        r5.unit_tags.get("id").map(String::as_str),
        Some("id/v0.3.0")
    );

    // E7: Retag attempt refuses (NotExactlyNext / TagTaken).
    let c6 = backend.with_world_mut(|w| w.commit_on_main("e7"));
    let mut bad_unit = common::make_unit_req(
        "pm",
        &c6,
        &common::det_digest("e7"),
        None,
        Some(ChangeClass::Fix),
    );
    bad_unit.requested_core = Some(Core::new(6, 1));
    let err = engine
        .release(&common::make_release_req(
            &c6,
            RefKind::Main,
            vec![bad_unit],
            enr,
            Stage::OneGo,
            1_766_000_500,
        ))
        .expect_err("E7 must refuse retag");
    assert!(
        matches!(err, EngineError::Refused(rs) if rs.iter().any(|r| matches!(r, Refusal::NotExactlyNext { .. })))
    );
}

#[test]
fn class_trailers_parse_unit_and_generic() {
    let msgs = vec![
        "fix: small tweak\n\nRelease-Class: fix".to_string(),
        "feat: add ui\n\nRelease-Class-pm: feature".to_string(),
    ];
    let classes = parse_class_trailers(&msgs, &common::unit("pm"));
    assert_eq!(classes, vec![ChangeClass::Fix, ChangeClass::Feature]);
    assert_eq!(
        resolve_class(&ClassEvidence {
            explicit: None,
            merged: classes,
        }),
        ChangeClass::Feature
    );
    assert_eq!(
        next_version(None, ChangeClass::Feature, &common::unit("pm")).unwrap(),
        Core::FIRST
    );
}

#[test]
fn empty_plan_returns_empty_targets_refusal() {
    let snap = MemWorld::new(1_766_000_000);
    let ts = TagState::default();
    let req = common::make_release_req(
        &common::det_sha("empty"),
        RefKind::Main,
        Vec::new(),
        Enrollment::default(),
        Stage::OneGo,
        1_766_000_000,
    );
    let res = plan(&ts, &snap.ledger, None, &Facts::default(), &req);
    assert!(matches!(res, Err(rs) if matches!(rs.as_slice(), [Refusal::EmptyTargets])));
    assert!(matches!(
        plan(&ts, &snap.ledger, None, &Facts::default(), &common::make_release_req(
            &common::det_sha("x"),
            RefKind::Main,
            vec![common::make_unit_req("pm", &common::det_sha("x"), &common::det_digest("d"), None, None)],
            common::enrollment(&["pm"]),
            Stage::OneGo,
            1_766_000_000,
        )),
        Err(rs) if rs.iter().any(|r| matches!(r, Refusal::NotOnMainUnprovable { .. }))
    ));
    let _ = TxPlan::Noop {
        kind: DeployKind::Standard,
        repo_tag: None,
        unit_tags: Default::default(),
        prerelease_tags: Default::default(),
        skipped_unchanged: Vec::new(),
        github: Vec::new(),
    };
}

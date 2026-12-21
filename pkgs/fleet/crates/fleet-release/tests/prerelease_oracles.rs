//! Prerelease, counter, derivation, dirty-build, and promotion oracle tests.
//!
//! Oracles: `prerelease-core-is-next`, `counter-rules`,
//! `prerelease-string-unique`, `derivation-shape`, `dirty-never-deploys`,
//! `counter-from-record`, `promotion-mints-cores`.

use std::collections::BTreeSet;

use fleet_release::bump::{ChangeClass, DeployKind, RefKind};
use fleet_release::ledger::LedgerState;
use fleet_release::model::{MemBackend, MemWorld};
use fleet_release::plan::{Refusal, Stage, TagState};
use fleet_release::prerelease::{
    DeriveBranch, derive_version, is_dirty_version_string, next_counter, prerelease_core_unit,
};
use fleet_release::store::{Engine, EngineConfig, EngineError, TagStore};
use fleet_release::version::{Core, Counter};
use proptest::prelude::*;

mod common;

proptest! {
    #[test]
    fn oracle_counter_rules(
        prev in prop::option::of((1u64..100, 0u64..50)),
        tip_seq in 0u64..100,
    ) {
        let p = prev.map(|(c, s)| (Counter::new(c).unwrap(), s));
        let got = next_counter(p, tip_seq, &common::unit("pm")).unwrap().get();
        let expected = common::spec_counter(prev, tip_seq);
        prop_assert_eq!(got, expected, "oracle: counter-rules mismatch");
    }

    #[test]
    fn oracle_prerelease_core_is_next(
        last in prop::option::of((0u64..30, 0u64..30)),
        is_feature in any::<bool>(),
    ) {
        let lc = last.map(|(m, p)| Core::new(m, p));
        let class = if is_feature { ChangeClass::Feature } else { ChangeClass::Fix };
        let got = prerelease_core_unit(lc, class, &common::unit("pm")).unwrap();
        let exp = common::spec_next(last, is_feature);
        prop_assert_eq!((got.minor, got.patch), exp, "oracle: prerelease-core-is-next");
    }

    #[test]
    fn oracle_derivation_shape(
        last in prop::option::of((0u64..20, 0u64..20)),
        distance in 0u64..50,
        hash in "[0-9a-f]{7}",
        dirty in any::<bool>(),
    ) {
        let lc = last.map(|(m, p)| Core::new(m, p));
        let d = derive_version(lc, distance, Some(&hash), &DeriveBranch::Main, dirty);
        // Must never equal a clean version when distance > 0, no tag, or dirty.
        if distance > 0 || lc.is_none() || dirty {
            prop_assert!(
                d.contains("-dev"),
                "oracle: derivation-shape expected -dev in '{}'",
                d
            );
        }
        prop_assert_eq!(is_dirty_version_string(&d), dirty, "oracle: derivation-shape dirty flag");
    }
}

#[test]
fn oracle_prerelease_string_unique_and_e3_sequence() {
    let mut world = MemWorld::new(1_766_000_000);
    let m1 = world.commit_on_main("m1");
    let m2 = world.commit_on_main("m2");
    let c1 = world.commit_on_branch(&m1, "f1");
    let c2 = world.commit_on_branch(&m1, "f2");
    common::insert_attested_clean(&mut world, "repo", Core::new(4, 1), &m1, 1, None);
    common::insert_attested_clean(&mut world, "pm", Core::new(6, 1), &m1, 1, None);

    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    let branch = RefKind::Other(common::slug("feat/flags-ui"));

    // Step 1: feature deploy at c1 -> pm/v0.7.0-dev.1, repo/v0.4.2-dev.1.
    let r1 = engine
        .release(&common::make_release_req(
            &c1,
            branch.clone(),
            vec![common::make_unit_req(
                "pm",
                &c1,
                &common::det_digest("f1"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr.clone(),
            Stage::PreReleaseOnly,
            1_766_000_100,
        ))
        .expect("step 1");
    let pm_pre_1 = r1.prerelease_tags.get("pm").unwrap().clone();
    assert!(pm_pre_1.starts_with("pm/v0.7.0-dev.1+feat-flags-ui."));
    assert!(
        r1.repo_tag
            .as_deref()
            .unwrap()
            .starts_with("repo/v0.4.2-dev.1+feat-flags-ui.")
    );

    // Step 2: intervening deploy on main (repo -> 0.4.2).
    backend.with_world_mut(|w| {
        common::insert_attested_clean(w, "repo", Core::new(4, 2), &m2, 3, None);
    });

    // Step 3: feature deploy at c2 -> pm/v0.7.0-dev.2 (counter +1), repo/v0.4.3-dev.1.
    let r3 = engine
        .release(&common::make_release_req(
            &c2,
            branch.clone(),
            vec![common::make_unit_req(
                "pm",
                &c2,
                &common::det_digest("f2"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr.clone(),
            Stage::PreReleaseOnly,
            1_766_000_200,
        ))
        .expect("step 3");
    let pm_pre_2 = r3.prerelease_tags.get("pm").unwrap().clone();
    assert!(pm_pre_2.starts_with("pm/v0.7.0-dev.2+feat-flags-ui."));
    assert!(
        r3.repo_tag
            .as_deref()
            .unwrap()
            .starts_with("repo/v0.4.3-dev.1+feat-flags-ui.")
    );
    assert_ne!(pm_pre_1, pm_pre_2, "oracle: prerelease-string-unique");

    // Step 4: identical redeploy at c2 -> noop.
    let r4 = engine
        .release(&common::make_release_req(
            &c2,
            branch,
            vec![common::make_unit_req(
                "pm",
                &c2,
                &common::det_digest("f2"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr,
            Stage::PreReleaseOnly,
            1_766_000_250,
        ))
        .expect("step 4");
    assert!(
        r4.noop,
        "oracle: redeploy-idempotent for feature prerelease"
    );
}

#[test]
fn oracle_dirty_never_deploys() {
    let mut world = MemWorld::new(1_766_000_000);
    let sha = world.commit_on_main("dirty");
    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["fleet"]);
    let mut ureq = common::make_unit_req(
        "fleet",
        &sha,
        &common::det_digest("d"),
        None,
        Some(ChangeClass::Fix),
    );
    ureq.evidence.reported_version = Some("0.1.0-dev.3+gabcdef1.dirty".to_string());
    let err = engine
        .release(&common::make_release_req(
            &sha,
            RefKind::Main,
            vec![ureq],
            enr,
            Stage::OneGo,
            1_766_000_100,
        ))
        .expect_err("dirty artifact must be refused");
    assert!(
        matches!(err, EngineError::Refused(ref rs) if rs.iter().any(|r| matches!(r, Refusal::DirtyArtifact { .. }))),
        "oracle: dirty-never-deploys"
    );
    backend.with_world(|w| assert!(w.tags.is_empty()));
}

#[test]
fn oracle_counter_from_record() {
    let mut world = MemWorld::new(1_766_000_000);
    let m1 = world.commit_on_main("m1");
    let f1 = world.commit_on_branch(&m1, "f1");
    let m2 = world.commit_on_main("m2");
    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    engine
        .release(&common::make_release_req(
            &f1,
            RefKind::Other(common::slug("feat/a")),
            vec![common::make_unit_req(
                "pm",
                &f1,
                &common::det_digest("a"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr.clone(),
            Stage::PreReleaseOnly,
            1_766_000_100,
        ))
        .expect("initial pre");
    backend.with_world_mut(|w| {
        common::insert_attested_clean(w, "repo", Core::new(1, 0), &m2, 2, None)
    });

    // Clone world and wipe ALL ledger state (keep tags only).
    let mut wiped = backend.with_world(MemWorld::clone_state);
    wiped.ledger = LedgerState::empty();
    wiped.ledger_tip = None;

    let snap = MemBackend::new(wiped)
        .snapshot("refs/fleet/ledger")
        .unwrap();
    let known: BTreeSet<_> = enr.enrolled.clone();
    let (ts, _) = TagState::build(&snap, &known, &[]);
    let (rebuilt, _) = snap.ledger.rebuild_from_tags(&ts);
    let orig_seq = backend.with_world(|w| w.ledger.deploy_seq);
    assert_eq!(
        rebuilt.deploy_seq, orig_seq,
        "oracle: counter-from-record seq matches"
    );
}

#[test]
fn oracle_promotion_mints_cores() {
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
    let enr = common::enrollment(&["id"]);

    // Stage 1: pre-release on main.
    let pre = engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![common::make_unit_req(
                "id",
                &c1,
                &common::det_digest("id1"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr.clone(),
            Stage::PreReleaseOnly,
            1_766_000_100,
        ))
        .expect("pre-release");
    let from_repo_pre = pre.repo_tag.clone().unwrap();

    // Stage 2: promote prerelease to clean tags.
    let prom = engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![common::make_unit_req(
                "id",
                &c1,
                &common::det_digest("id1"),
                None,
                Some(ChangeClass::Feature),
            )],
            enr.clone(),
            Stage::Promote {
                from: from_repo_pre.clone(),
            },
            1_766_000_200,
        ))
        .expect("promote");
    assert_eq!(prom.repo_tag.as_deref(), Some("repo/v0.1.0"));
    assert_eq!(
        prom.unit_tags.get("id").map(String::as_str),
        Some("id/v0.1.0")
    );

    // Prerelease tag must still stand (immutable).
    backend.with_world(|w| assert!(w.tags.contains_key(&from_repo_pre)));

    // If someone else minted id/v0.1.0 and repo/v0.1.0, promoting a stale pre refuses.
    let c2 = backend.with_world_mut(|w| w.commit_on_main("c2"));
    let pre2 = engine
        .release(&common::make_release_req(
            &c2,
            RefKind::Main,
            vec![common::make_unit_req(
                "id",
                &c2,
                &common::det_digest("id2"),
                None,
                Some(ChangeClass::Fix),
            )],
            enr.clone(),
            Stage::PreReleaseOnly,
            1_766_000_300,
        ))
        .expect("pre2");
    let c3 = backend.with_world_mut(|w| w.commit_on_main("c3"));
    backend.with_world_mut(|w| {
        common::insert_attested_clean(w, "repo", Core::new(1, 1), &c3, 9, None)
    });
    backend
        .with_world_mut(|w| common::insert_attested_clean(w, "id", Core::new(1, 1), &c3, 9, None));

    let err = engine
        .release(&common::make_release_req(
            &c2,
            RefKind::Main,
            vec![common::make_unit_req(
                "id",
                &c2,
                &common::det_digest("id2"),
                None,
                Some(ChangeClass::Fix),
            )],
            enr,
            Stage::Promote {
                from: pre2.repo_tag.unwrap(),
            },
            1_766_000_400,
        ))
        .expect_err("stale promote must refuse");
    assert!(
        matches!(err, EngineError::Refused(ref rs) if rs.iter().any(|r| matches!(r, Refusal::NotExactlyNext { .. }))),
        "oracle: promotion-mints-cores refuses when core is no longer next"
    );
    let _ = DeployKind::Standard;
}

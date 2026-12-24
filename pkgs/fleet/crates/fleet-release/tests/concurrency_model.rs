//! Model-based concurrency, atomicity, idempotency, staleness, and retry tests.
//!
//! Oracles: `tag-immutability`, `same-commit-tag-set`,
//! `concurrent-deploys-serialize`, `deploy-tag-set-atomic`,
//! `redeploy-idempotent`, `stale-sha-never-overwrites`,
//! `retry-no-duplicate-release`, `partial-failure-isolation`,
//! `record-commit-retry`.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use fleet_release::bump::{ChangeClass, RefKind};
use fleet_release::model::{MemBackend, MemWorld};
use fleet_release::plan::{Refusal, Stage, TagAttestation, TagState};
use fleet_release::record_commit::{
    MainFileSnapshot, MainRecorder, RecordOutcome, RecordRetryPolicy, record_with_retry,
};
use fleet_release::store::{
    AttemptRequest, BackendError, Engine, EngineConfig, EngineError, Identity, NewTag, PushResult,
    PushSet, TagStore,
};
use fleet_release::version::Core;

mod common;

#[test]
fn oracle_tag_immutability() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    let c2 = world.commit_on_main("c2");
    let backend = MemBackend::new(world);

    let t1 = NewTag {
        name: "pm/v0.1.0".to_string(),
        commit: c1.clone(),
        message: "first".to_string(),
        tagger: Identity::default(),
        at: common::stamp(1_766_000_001),
    };
    let r1 = backend
        .push_atomic(
            "refs/fleet/ledger",
            &PushSet {
                tags: vec![t1],
                ledger: None,
            },
        )
        .unwrap();
    assert!(matches!(r1, PushResult::Landed { .. }));

    // Attempting to point the same tag name at c2 must reject and leave c1 intact.
    let t2 = NewTag {
        name: "pm/v0.1.0".to_string(),
        commit: c2,
        message: "second".to_string(),
        tagger: Identity::default(),
        at: common::stamp(1_766_000_002),
    };
    let r2 = backend
        .push_atomic(
            "refs/fleet/ledger",
            &PushSet {
                tags: vec![t2],
                ledger: None,
            },
        )
        .unwrap();
    assert!(
        matches!(r2, PushResult::Rejected(_)),
        "oracle: tag-immutability rejects move"
    );
    backend.with_world(|w| {
        assert_eq!(
            w.tags.get("pm/v0.1.0").unwrap().commit,
            c1,
            "original commit preserved"
        );
    });
}

#[test]
fn oracle_same_commit_tag_set() {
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
    let enr = common::enrollment(&["pm", "id"]);
    let res = engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![
                common::make_unit_req(
                    "pm",
                    &c1,
                    &common::det_digest("pm1"),
                    None,
                    Some(ChangeClass::Feature),
                ),
                common::make_unit_req(
                    "id",
                    &c1,
                    &common::det_digest("id1"),
                    None,
                    Some(ChangeClass::Fix),
                ),
            ],
            enr.clone(),
            Stage::OneGo,
            1_766_000_100,
        ))
        .expect("release");
    let snap = backend.snapshot("refs/fleet/ledger").unwrap();
    let (ts, _) = TagState::build(&snap, &enr.enrolled, &[]);
    let repo_tag = ts.get_tag(res.repo_tag.as_deref().unwrap()).unwrap();
    assert_eq!(
        repo_tag.commit, c1,
        "oracle: same-commit-tag-set repo tag at c1"
    );
    let TagAttestation::Attested(att) = &repo_tag.att else {
        panic!("expected attested repo tag");
    };
    assert_eq!(att.unit_tags.len(), 2);
    for ut in &att.unit_tags {
        assert!(
            ts.has_tag_at_commit(ut, &c1),
            "oracle: same-commit-tag-set unit tag '{ut}' at c1"
        );
    }
}

#[test]
fn oracle_concurrent_deploys_serialize() {
    // Two deploys (A: pm, B: id) both start from the same initial state.
    // Right before A's first push, B lands via before_push_hook (racing deploy).
    // A must reject, re-read, recompute repo/v0.1.1, and land cleanly so the
    // final tag set equals the serial order B then A.
    let mut base = MemWorld::new(1_766_000_000);
    let c1 = base.commit_on_main("c1");
    let c2 = base.commit_on_main("c2");
    let enr = common::enrollment(&["pm", "id"]);

    let req_a = common::make_release_req(
        &c2,
        RefKind::Main,
        vec![common::make_unit_req(
            "pm",
            &c2,
            &common::det_digest("a"),
            None,
            Some(ChangeClass::Fix),
        )],
        enr.clone(),
        Stage::OneGo,
        1_766_000_100,
    );
    let req_b = common::make_release_req(
        &c1,
        RefKind::Main,
        vec![common::make_unit_req(
            "id",
            &c1,
            &common::det_digest("b"),
            None,
            Some(ChangeClass::Fix),
        )],
        enr.clone(),
        Stage::OneGo,
        1_766_000_101,
    );

    // Compute serial order B then A on a clean world.
    let serial_backend = MemBackend::new(base.clone_state());
    let serial_engine = Engine {
        git: &serial_backend,
        gh: &serial_backend,
        clock: &serial_backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    serial_engine.release(&req_b).expect("serial B");
    serial_engine.release(&req_a).expect("serial A");
    let serial_triples = serial_backend.with_world(common::tag_triples);

    // Now run concurrent race where B commits inside A's first push_atomic.
    let race_world = Rc::new(RefCell::new(base.clone_state()));
    let req_b_clone = req_b.clone();
    race_world.borrow_mut().before_push_hook = Some(Box::new(move |attempt, w| {
        if attempt == 1 {
            // Simulate rival B committing before A's atomic push checks CAS.
            let snap_b = MemBackend::new(w.clone_state());
            let eng_b = Engine {
                git: &snap_b,
                gh: &snap_b,
                clock: &snap_b,
                cfg: EngineConfig::default(),
                grandfathered: &[],
            };
            eng_b.release(&req_b_clone).expect("rival B lands");
            let updated = snap_b.with_world(MemWorld::clone_state);
            w.tags = updated.tags;
            w.ledger = updated.ledger;
            w.ledger_tip = updated.ledger_tip;
            w.releases = updated.releases;
            w.next_release_id = updated.next_release_id;
        }
    }));

    let race_backend = MemBackend::shared(race_world);
    let race_engine = Engine {
        git: &race_backend,
        gh: &race_backend,
        clock: &race_backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let res_a = race_engine.release(&req_a).expect("A retries and lands");
    assert_eq!(
        res_a.attempts, 2,
        "oracle: concurrent-deploys-serialize retried once"
    );
    assert_eq!(res_a.repo_tag.as_deref(), Some("repo/v0.1.1"));

    let race_triples = race_backend.with_world(common::tag_triples);
    assert_eq!(
        race_triples, serial_triples,
        "oracle: concurrent-deploys-serialize matches serial order B -> A"
    );

    // Exhaustion variant: rival rejects every attempt -> CasExhausted, nothing minted by loser.
    let mut exh_world = base;
    exh_world.force_reject_remaining = 10;
    let exh_backend = MemBackend::new(exh_world);
    let exh_engine = Engine {
        git: &exh_backend,
        gh: &exh_backend,
        clock: &exh_backend,
        cfg: EngineConfig {
            max_attempts: 3,
            ..EngineConfig::default()
        },
        grandfathered: &[],
    };
    let err = exh_engine.release(&req_a).expect_err("exhausted");
    assert!(matches!(err, EngineError::CasExhausted { attempts: 3 }));
    exh_backend.with_world(|w| assert!(w.tags.is_empty(), "loser minted nothing"));
}

#[test]
fn oracle_deploy_tag_set_atomic() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    let backend = MemBackend::new(world);

    // Seed an existing tag so the second tag in an atomic batch collides.
    backend
        .push_atomic(
            "refs/fleet/ledger",
            &PushSet {
                tags: vec![NewTag {
                    name: "id/v0.1.0".to_string(),
                    commit: c1.clone(),
                    message: "existing".to_string(),
                    tagger: Identity::default(),
                    at: common::stamp(1_766_000_001),
                }],
                ledger: None,
            },
        )
        .unwrap();
    let before = backend.with_world(|w| (w.tags.clone(), w.ledger_tip.clone()));

    let res = backend
        .push_atomic(
            "refs/fleet/ledger",
            &PushSet {
                tags: vec![
                    NewTag {
                        name: "pm/v0.1.0".to_string(),
                        commit: c1.clone(),
                        message: "new1".to_string(),
                        tagger: Identity::default(),
                        at: common::stamp(1_766_000_002),
                    },
                    NewTag {
                        name: "id/v0.1.0".to_string(),
                        commit: c1,
                        message: "colliding".to_string(),
                        tagger: Identity::default(),
                        at: common::stamp(1_766_000_002),
                    },
                ],
                ledger: None,
            },
        )
        .unwrap();
    assert!(matches!(res, PushResult::Rejected(_)));
    let after = backend.with_world(|w| (w.tags.clone(), w.ledger_tip.clone()));
    assert_eq!(
        before, after,
        "oracle: deploy-tag-set-atomic zero partial mutation"
    );
}

#[test]
fn oracle_redeploy_idempotent_and_retry_no_duplicate_release() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    // Simulate lost ack on first push AND transient GH failure after tags landed.
    world.lose_ack_remaining = 1;
    world.fail_gh_remaining = 1;
    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    let art = common::det_digest("art-idem");
    let req = common::make_release_req(
        &c1,
        RefKind::Main,
        vec![common::make_unit_req(
            "pm",
            &c1,
            &art,
            None,
            Some(ChangeClass::Fix),
        )],
        enr.clone(),
        Stage::OneGo,
        1_766_000_100,
    );

    // First attempt: push actually landed, ack lost -> retry sees Noop -> GH fails once.
    let err = engine.release(&req).expect_err("first GH failure surfaced");
    assert!(matches!(
        err,
        EngineError::GithubSyncFailed {
            tags_landed: true,
            ..
        }
    ));

    let tags_after_1 = backend.with_world(|w| w.tags.clone());
    let tip_after_1 = backend.with_world(|w| w.ledger_tip.clone());

    // Second attempt: completely idempotent Noop AND converges GH Release!
    let res2 = engine.release(&req).expect("retry heals GH");
    assert!(res2.noop, "oracle: redeploy-idempotent");
    assert!(res2.github_converged);
    assert_eq!(backend.with_world(|w| w.tags.clone()), tags_after_1);
    assert_eq!(backend.with_world(|w| w.ledger_tip.clone()), tip_after_1);
    assert_eq!(
        backend.with_world(|w| w.releases.len()),
        1,
        "oracle: retry-no-duplicate-release"
    );

    // Same (unit, sha) with DIFFERENT artifact digest must refuse (DigestMismatch).
    let req_diff = common::make_release_req(
        &c1,
        RefKind::Main,
        vec![common::make_unit_req(
            "pm",
            &c1,
            &common::det_digest("art-other"),
            None,
            Some(ChangeClass::Fix),
        )],
        enr,
        Stage::OneGo,
        1_766_000_200,
    );
    let err_diff = engine
        .release(&req_diff)
        .expect_err("digest mismatch refuses");
    assert!(
        matches!(err_diff, EngineError::Refused(rs) if rs.iter().any(|r| matches!(r, Refusal::DigestMismatch { .. })))
    );
}

#[test]
fn oracle_stale_sha_never_overwrites() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("batch1-older");
    let c2 = world.commit_on_main("batch2-newer");
    // Batch 2 (newer) finalized first.
    common::insert_attested_clean(&mut world, "pm", Core::new(1, 0), &c2, 1, None);
    common::insert_attested_clean(&mut world, "repo", Core::new(1, 0), &c2, 1, None);

    let backend = MemBackend::new(world);
    let engine = Engine {
        git: &backend,
        gh: &backend,
        clock: &backend,
        cfg: EngineConfig::default(),
        grandfathered: &[],
    };
    let enr = common::enrollment(&["pm"]);
    let err = engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![common::make_unit_req(
                "pm",
                &c1,
                &common::det_digest("old-art"),
                None,
                Some(ChangeClass::Fix),
            )],
            enr,
            Stage::OneGo,
            1_766_000_200,
        ))
        .expect_err("older SHA must be refused");
    assert!(
        matches!(err, EngineError::Refused(ref rs) if rs.iter().any(|r| matches!(r, Refusal::StaleSha { .. }))),
        "oracle: stale-sha-never-overwrites"
    );
}

#[test]
fn oracle_partial_failure_isolation() {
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
    let enr = common::enrollment(&["pm", "id"]);

    // Record failure attempt for `id` (does NOT bump deploy_seq).
    engine
        .record_attempt(&AttemptRequest {
            unit: common::unit("id"),
            sha: c1.clone(),
            outcome: "failed".to_string(),
            batch: Some("b1".to_string()),
            reason: Some("unit test failed".to_string()),
        })
        .expect("record attempt");
    assert_eq!(backend.with_world(|w| w.ledger.deploy_seq), 0);

    // Passing unit `pm` still releases independently.
    let res = engine
        .release(&common::make_release_req(
            &c1,
            RefKind::Main,
            vec![common::make_unit_req(
                "pm",
                &c1,
                &common::det_digest("pm-ok"),
                None,
                Some(ChangeClass::Fix),
            )],
            enr,
            Stage::OneGo,
            1_766_000_100,
        ))
        .expect("pm releases independently");
    assert_eq!(
        res.unit_tags.get("pm").map(String::as_str),
        Some("pm/v0.1.0")
    );
    assert_eq!(res.seq, Some(1), "attempt did not bump deploy_seq");

    let recs = engine
        .records(Some(&BTreeSet::from([
            common::unit("id"),
            common::unit("pm"),
        ])))
        .unwrap();
    assert_eq!(
        recs.units
            .get("id")
            .unwrap()
            .last_attempt
            .as_ref()
            .unwrap()
            .outcome,
        "failed"
    );
    assert!(recs.units.get("id").unwrap().last_released.is_none());
    assert_eq!(
        recs.units
            .get("pm")
            .unwrap()
            .last_released
            .as_ref()
            .unwrap()
            .tag,
        "pm/v0.1.0"
    );
}

struct FakeRecorder {
    head: RefCell<String>,
    content: RefCell<String>,
    reject_remaining: RefCell<usize>,
}

impl MainRecorder for FakeRecorder {
    fn read_main_file(&self, _path: &str) -> Result<MainFileSnapshot, BackendError> {
        Ok(MainFileSnapshot {
            head_oid: self.head.borrow().clone(),
            content: self.content.borrow().clone(),
        })
    }

    fn push_record_commit(
        &self,
        expected_head: &str,
        _path: &str,
        new_content: &str,
        _commit_message: &str,
    ) -> Result<PushResult, BackendError> {
        let mut rem = self.reject_remaining.borrow_mut();
        if *rem > 0 {
            *rem -= 1;
            *self.head.borrow_mut() = format!("{expected_head}-rival");
            return Ok(PushResult::Rejected(fleet_release::store::RejectInfo {
                ref_name: Some("refs/heads/main".to_string()),
                reason: "non-fast-forward".to_string(),
            }));
        }
        *self.head.borrow_mut() = format!("{expected_head}-rec");
        *self.content.borrow_mut() = new_content.to_string();
        Ok(PushResult::Landed {
            ledger_tip: Some(self.head.borrow().clone()),
        })
    }
}

#[test]
fn oracle_record_commit_retry() {
    let rec = FakeRecorder {
        head: RefCell::new("h0".to_string()),
        content: RefCell::new("0.1.0\n".to_string()),
        reject_remaining: RefCell::new(2),
    };
    let clock = MemBackend::new(MemWorld::new(1_766_000_000));
    let out = record_with_retry(
        &rec,
        &clock,
        RecordRetryPolicy::default(),
        "VERSION",
        "mirror",
        |_| Ok("0.2.0\n".to_string()),
    )
    .expect("retry succeeds");
    assert!(matches!(out, RecordOutcome::Recorded { attempts: 3, .. }));
    assert_eq!(clock.with_world(|w| w.slept.len()), 2);

    // Re-running is an idempotent no-op.
    let noop = record_with_retry(
        &rec,
        &clock,
        RecordRetryPolicy::default(),
        "VERSION",
        "mirror",
        |_| Ok("0.2.0\n".to_string()),
    )
    .expect("noop");
    assert!(matches!(
        noop,
        RecordOutcome::AlreadyRecorded { attempts: 1, .. }
    ));
}

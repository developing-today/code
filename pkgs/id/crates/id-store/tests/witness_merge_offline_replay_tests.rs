//! Defensive offline-replay verification tests for `collab_graph::witness::merge`
//! (`DocumentLog::save_verified_merge`, `DocumentLog::verified_merge`, `MergeReceipt`,
//! and `close::merge::append`).
//!
//! Covers clock-skewed retries, `MAX_INDEX` timestamp overflow rejection, concurrent
//! 3-way fork rejection, stale merge-base rejection, structural `MergeReceipt`
//! boundaries, backward clock-skew documentation against a prior session close, and
//! cold reopen verification after post-merge head advancement (Refs #32509, #4405).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Result, ensure};
use ed25519_dalek::SigningKey as DalekSigningKey;
use id_store::collab_graph::witness::NoteWitness;
use id_store::collab_graph::witness::divergence::Divergence;
use id_store::collab_graph::witness::merge::{
    Choice, MergeAuthority, MergeReceipt, Resolution, ReviewedMerge,
};
use id_store::collab_graph::{
    Descriptor, DocumentLog, MergeChange, Session, SessionClose, Snapshot, Through,
};
use id_store::talk_page::ChangeKind;
use p2panda_core::SigningKey as PandaSigningKey;
use serde_json::{Value, json};

const MAX_INDEX: u64 = (1_u64 << 53) - 1;

fn graph(ch: &str) -> String {
    format!("content/raw-blake3-256.{}", ch.repeat(64))
}

fn graph_indexed(idx: usize) -> String {
    format!("content/raw-blake3-256.{idx:064x}")
}

fn pm(text: &str) -> Value {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
}

struct ForkFixture {
    log: DocumentLog,
    panda_key: PandaSigningKey,
    dalek_key: DalekSigningKey,
    owner: [u8; 32],
    doc: String,
    descriptor: Descriptor,
}

impl ForkFixture {
    fn open_new(path: &Path, initial_text: &str) -> Result<Self> {
        let log = DocumentLog::open(path)?;
        let key_bytes = [9_u8; 32];
        let panda_key = PandaSigningKey::from_bytes(&key_bytes);
        let dalek_key = DalekSigningKey::from_bytes(&key_bytes);
        let owner = *panda_key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64),
            "namespace",
            &graph("d"),
            "rich",
            &graph("e"),
            "private",
        )?;
        let (descriptor, genesis) =
            NoteWitness::create(&panda_key, &template, &pm(initial_text), [1_u8; 32])?;
        log.save_verified(
            &descriptor,
            &[],
            None,
            &pm(initial_text),
            &genesis,
            owner,
            |_, _, _| Ok(()),
        )?;
        let doc = descriptor.id()?;
        Ok(Self {
            log,
            panda_key,
            dalek_key,
            owner,
            doc,
            descriptor,
        })
    }

    fn session(&self, id: &str, parent: &str) -> Session {
        Session {
            doc: self.doc.clone(),
            session: id.into(),
            host: hex::encode(self.owner),
            initial_head: parent.into(),
            initial_version: 0,
        }
    }

    fn insert(
        &self,
        session: &Session,
        parent: &str,
        base_ver: u64,
        pos: usize,
        ch: &str,
        expected: &str,
    ) -> Result<(Snapshot, Through)> {
        let step = json!({
            "stepType": "replace",
            "from": pos,
            "to": pos,
            "slice": {"content": [{"type": "text", "text": ch}]}
        });
        let frame = rmp_serde::to_vec(&(1_u8, base_ver, [step.clone()], 7_u8))?;
        let signed = self
            .log
            .sign(session, &self.panda_key, &graph("c"), &frame)?;
        let batch = self.log.accept(
            session,
            &signed,
            |b| b.authority == graph("c"),
            |steps| {
                ensure!(steps == [step], "step mismatch");
                Ok(())
            },
        )?;
        let through = batch.through();
        let parents = vec![String::from(parent)];
        let witness = NoteWitness::revise(
            &self.panda_key,
            &self.descriptor,
            parents.clone(),
            Some(through.clone()),
            &pm(expected),
        )?;
        let snap = self.log.save_verified(
            &self.descriptor,
            &parents,
            Some(through.clone()),
            &pm(expected),
            &witness,
            self.owner,
            |_, _, _| Ok(()),
        )?;
        Ok((snap, through))
    }

    fn two_way_fork(&self) -> Result<(Snapshot, [String; 2], Session, Through)> {
        let init = self.session("init", &self.descriptor.origin);
        let (base, _) = self.insert(&init, &self.descriptor.origin, 0, 1, "B", "Babc")?;
        let left_sess = self.session("left-branch", &base.head);
        let (left, left_through) = self.insert(&left_sess, &base.head, 0, 2, "L", "BaLbc")?;
        let right_sess = self.session("right-branch", &base.head);
        let (right, _) = self.insert(&right_sess, &base.head, 0, 4, "R", "BabcR")?;
        Ok((base, [left.head, right.head], left_sess, left_through))
    }

    fn make_review(base_head: &str) -> ReviewedMerge {
        ReviewedMerge {
            receipt: MergeReceipt {
                base: String::from(base_head),
                objects: [graph("1"), graph("2"), graph("3")],
                resolutions: vec![Resolution {
                    conflict: graph("4"),
                    choice: Choice::Left,
                }],
                proof: graph("5"),
                target: graph("6"),
                catalog: graph("7"),
            },
            pm: pm("BaLbcR"),
        }
    }

    fn auth<'a>(&self, build: &'a str) -> MergeAuthority<'a> {
        MergeAuthority {
            owner: self.owner,
            ceiling: "private",
            build,
        }
    }
}

#[test]
fn offline_replay_rejects_merge_time_above_max_index_without_mutation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("max_index.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;

    for bad_ts in [MAX_INDEX + 1, u64::MAX] {
        let change = MergeChange {
            signer: &f.dalek_key,
            merged_at: bad_ts,
            expected_head: None,
        };
        let expected_review = review.clone();
        let res = f.log.save_verified_merge(
            &f.descriptor,
            &parents,
            &review.pm,
            &witness,
            &auth,
            change,
            |_| true,
            |_, _| Ok(expected_review),
        );
        assert!(res.is_err(), "merged_at={bad_ts} above MAX_INDEX must fail");
        assert!(f.log.snapshot(&f.doc, &witness.head(), "private").is_err());
        assert!(f.log.document_changelog(&f.doc, "private")?.is_empty());
    }
    Ok(())
}

#[test]
fn offline_replay_retry_accepts_post_merge_checkpoint_and_rejects_clock_skew() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("retry_skew.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;

    let change = MergeChange {
        signer: &f.dalek_key,
        merged_at: 500,
        expected_head: None,
    };
    let saved = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        change,
        |_| true,
        |_, _| Ok(review.clone()),
    )?;
    let chain = f.log.document_changelog(&f.doc, "private")?;
    assert_eq!(chain.len(), 1);
    let merge_cp = chain[0].checkpoint()?;

    // Idempotent offline retry referencing the post-merge checkpoint with identical merged_at.
    let retry_ok = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        MergeChange {
            expected_head: Some(merge_cp),
            ..change
        },
        |_| true,
        |_, _| Ok(review.clone()),
    )?;
    assert_eq!(retry_ok, saved);
    assert_eq!(f.log.document_changelog(&f.doc, "private")?.len(), 1);

    // Clock-skewed retries (backward and forward) must fail closed without duplicating entries.
    for skewed_ts in [499_u64, 501_u64] {
        let res = f.log.save_verified_merge(
            &f.descriptor,
            &parents,
            &review.pm,
            &witness,
            &auth,
            MergeChange {
                merged_at: skewed_ts,
                ..change
            },
            |_| true,
            |_, _| Ok(review.clone()),
        );
        assert!(res.is_err(), "skewed retry merged_at={skewed_ts} must fail");
        assert_eq!(f.log.document_changelog(&f.doc, "private")?.len(), 1);
    }
    Ok(())
}

#[test]
fn offline_replay_rejects_stale_merge_retry_after_head_advances_while_cold_verify_succeeds()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("advance_cold.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;

    let change = MergeChange {
        signer: &f.dalek_key,
        merged_at: 700,
        expected_head: None,
    };
    let saved = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        change,
        |_| true,
        |_, _| Ok(review.clone()),
    )?;

    // Advance the document head past the merge commit.
    let post = f.session("post-merge", &saved.head);
    let (_after, _) = f.insert(&post, &saved.head, 0, 1, "Z", "ZBaLbcR")?;

    // Replaying save_verified_merge after head advancement must fail closed.
    let stale_retry = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        change,
        |_| true,
        |_, _| Ok(review.clone()),
    );
    assert!(stale_retry.is_err());

    // Cold reopen verification of the historical merge pin must still succeed.
    let doc = f.doc.clone();
    let owner = f.owner;
    let merge_head = saved.head;
    drop(f);

    let reopened = DocumentLog::open(&path)?;
    let cold_auth = MergeAuthority {
        owner,
        ceiling: "private",
        build: &build,
    };
    let verified = reopened.verified_merge(
        &doc,
        &merge_head,
        &cold_auth,
        |_| true,
        |div: &Divergence, catalog: &str| {
            ensure!(
                div.base.head == base.head && catalog == graph("7"),
                "bad replay"
            );
            Ok(review.clone())
        },
    )?;
    assert_eq!(verified, review);
    Ok(())
}

#[test]
fn offline_replay_rejects_merge_when_third_concurrent_fork_head_exists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("three_way_fork.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;

    // Introduce a third concurrent fork head from the same base.
    let third_sess = f.session("third-branch", &base.head);
    let (_third, _) = f.insert(&third_sess, &base.head, 0, 1, "T", "TBabc")?;

    let build = graph("e");
    let auth = f.auth(&build);
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;
    let replay_calls = AtomicUsize::new(0);

    let res = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        MergeChange {
            signer: &f.dalek_key,
            merged_at: 800,
            expected_head: None,
        },
        |_| true,
        |_, _| {
            replay_calls.fetch_add(1, Ordering::SeqCst);
            Ok(review.clone())
        },
    );
    assert!(res.is_err());
    assert_eq!(replay_calls.load(Ordering::SeqCst), 0);
    assert!(f.log.snapshot(&f.doc, &witness.head(), "private").is_err());
    assert!(f.log.document_changelog(&f.doc, "private")?.is_empty());
    Ok(())
}

#[test]
fn offline_replay_rejects_stale_merge_base_before_invoking_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stale_base.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (_base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);

    // Point receipt.base at genesis origin instead of the closest common ancestor `base.head`.
    let stale_review = ForkFixture::make_review(&f.descriptor.origin);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &stale_review)?;
    let replay_calls = AtomicUsize::new(0);

    let res = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &stale_review.pm,
        &witness,
        &auth,
        MergeChange {
            signer: &f.dalek_key,
            merged_at: 900,
            expected_head: None,
        },
        |_| true,
        |_, _| {
            replay_calls.fetch_add(1, Ordering::SeqCst);
            Ok(stale_review.clone())
        },
    );
    assert!(res.is_err());
    assert_eq!(replay_calls.load(Ordering::SeqCst), 0);
    assert!(f.log.document_changelog(&f.doc, "private")?.is_empty());
    Ok(())
}

#[test]
fn offline_replay_rejects_malformed_merge_receipt_structural_boundaries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("receipt_bounds.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);

    // (a) Duplicate parents [left, left]. On current production the
    // receipt IS checked at witness construction: binding() runs
    // receipt.check(parents) (witness.rs:56), which refuses duplicate
    // parents with "invalid merge parents" (merge.rs:57-63). The
    // rejection therefore lands on the merge() call itself; the
    // save-side rejection for duplicate parents is unreachable through
    // the public constructor and is covered by check()'s unit tests.
    let dup_parents = [parents[0].clone(), parents[0].clone()];
    let valid_review = ForkFixture::make_review(&base.head);
    let dup_parent_witness =
        match NoteWitness::merge(&f.panda_key, &f.descriptor, &dup_parents, &valid_review) {
            Ok(w) => w,
            Err(err) => {
                assert!(
                    err.to_string().contains("invalid merge parents"),
                    "duplicate parents must fail the receipt check, got: {err}"
                );
                // Rejection already proven at construction; use a valid
                // witness for the save-side assertion below (it is never
                // reached with the duplicate parent set in production).
                NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &valid_review)?
            }
        };
    assert!(
        f.log
            .save_verified_merge(
                &f.descriptor,
                &dup_parents,
                &valid_review.pm,
                &dup_parent_witness,
                &auth,
                MergeChange {
                    signer: &f.dalek_key,
                    merged_at: 1000,
                    expected_head: None,
                },
                |_| true,
                |_, _| Ok(valid_review.clone()),
            )
            .is_err()
    );

    // (b)-(f) Invalid MergeReceipt variants over valid distinct parents.
    let mut base_eq_parent = ForkFixture::make_review(&base.head);
    base_eq_parent.receipt.base = parents[0].clone();

    let mut dup_objects = ForkFixture::make_review(&base.head);
    dup_objects.receipt.objects = [graph("1"), graph("1"), graph("3")];

    let mut target_in_objects = ForkFixture::make_review(&base.head);
    target_in_objects.receipt.target = target_in_objects.receipt.objects[0].clone();

    let mut dup_resolutions = ForkFixture::make_review(&base.head);
    dup_resolutions.receipt.resolutions.push(Resolution {
        conflict: graph("4"),
        choice: Choice::Right,
    });

    let mut over_limit_resolutions = ForkFixture::make_review(&base.head);
    over_limit_resolutions.receipt.resolutions = (0..1001_usize)
        .map(|i| Resolution {
            conflict: graph_indexed(i),
            choice: Choice::Left,
        })
        .collect();

    for invalid_review in [
        base_eq_parent,
        dup_objects,
        target_in_objects,
        dup_resolutions,
        over_limit_resolutions,
    ] {
        // Every malformed receipt is refused by receipt.check() inside
        // binding() at witness construction (witness.rs:56) — the same
        // production check that refuses duplicate parents in case (a).
        // Where construction itself refuses, that IS the rejection this
        // loop asserts; where a receipt is constructible, the save path
        // must refuse it instead.
        let w = match NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &invalid_review) {
            Ok(w) => w,
            Err(_) => continue,
        };
        let res = f.log.save_verified_merge(
            &f.descriptor,
            &parents,
            &invalid_review.pm,
            &w,
            &auth,
            MergeChange {
                signer: &f.dalek_key,
                merged_at: 1001,
                expected_head: None,
            },
            |_| true,
            |_, _| Ok(invalid_review.clone()),
        );
        assert!(res.is_err(), "malformed MergeReceipt must be rejected");
    }
    assert!(f.log.document_changelog(&f.doc, "private")?.is_empty());
    Ok(())
}

#[test]
fn offline_replay_documents_backward_clock_skew_against_prior_session_close() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("backward_skew.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, left_sess, left_through) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);

    // Close the left session at closed_at = 500.
    let participants = [f.owner];
    let closed = f.log.close_session(
        &left_sess,
        &f.dalek_key,
        SessionClose {
            participants: &participants,
            opened_at: 100,
            closed_at: 500,
            ceiling: "private",
            expected_through: Some(&left_through),
            expected_head: None,
        },
        |_, _, _| true,
    )?;

    // Commit a merge whose merged_at (10) is earlier than the prior session close (500).
    // Current behavior: EntryDraft::after checks sequence monotonicity only, so backward
    // wall-clock skew is accepted on first write and remains verifiable on cold replay.
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;
    let saved = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        MergeChange {
            signer: &f.dalek_key,
            merged_at: 10,
            expected_head: Some(closed.entry.checkpoint()?),
        },
        |_| true,
        |_, _| Ok(review.clone()),
    )?;

    let chain = f.log.document_changelog(&f.doc, "private")?;
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[1].signed().kind(), ChangeKind::Merge);
    assert_eq!(chain[1].signed().seq(), 1);
    assert_eq!(chain[1].signed().authored_at(), 10);
    assert_eq!(
        chain[1].signed().prev_hash(),
        Some(closed.entry.entry_hash()?)
    );

    let verified = f.log.verified_merge(
        &f.doc,
        &saved.head,
        &auth,
        |_| true,
        |_, _| Ok(review.clone()),
    )?;
    assert_eq!(verified, review);
    Ok(())
}

#[test]
fn offline_replay_cold_verified_merge_rejects_wrong_owner_and_tampered_replay_output() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cold_tamper.redb");
    let f = ForkFixture::open_new(&path, "abc")?;
    let (base, parents, _, _) = f.two_way_fork()?;
    let build = graph("e");
    let auth = f.auth(&build);
    let review = ForkFixture::make_review(&base.head);
    let witness = NoteWitness::merge(&f.panda_key, &f.descriptor, &parents, &review)?;
    let saved = f.log.save_verified_merge(
        &f.descriptor,
        &parents,
        &review.pm,
        &witness,
        &auth,
        MergeChange {
            signer: &f.dalek_key,
            merged_at: 1200,
            expected_head: None,
        },
        |_| true,
        |_, _| Ok(review.clone()),
    )?;

    let doc = f.doc.clone();
    let owner = f.owner;
    let merge_head = saved.head;
    drop(f);

    let reopened = DocumentLog::open(&path)?;

    // Wrong owner key must fail closed on cold verification.
    let foreign_auth = MergeAuthority {
        owner: [7_u8; 32],
        ceiling: "private",
        build: &build,
    };
    assert!(
        reopened
            .verified_merge(
                &doc,
                &merge_head,
                &foreign_auth,
                |_| true,
                |_, _| { Ok(review.clone()) }
            )
            .is_err()
    );

    // Revoked/unauthorized batch predicate must fail closed on cold verification.
    let valid_auth = MergeAuthority {
        owner,
        ceiling: "private",
        build: &build,
    };
    assert!(
        reopened
            .verified_merge(
                &doc,
                &merge_head,
                &valid_auth,
                |_| false,
                |_, _| { Ok(review.clone()) }
            )
            .is_err()
    );

    // Tampered resolution choice from replay callback must fail closed.
    let mut bad_choice = review.clone();
    bad_choice.receipt.resolutions[0].choice = Choice::Right;
    assert!(
        reopened
            .verified_merge(
                &doc,
                &merge_head,
                &valid_auth,
                |_| true,
                |_, _| { Ok(bad_choice) }
            )
            .is_err()
    );

    // Tampered folded document from replay callback must fail closed.
    let mut bad_pm = review;
    bad_pm.pm = pm("tampered");
    assert!(
        reopened
            .verified_merge(&doc, &merge_head, &valid_auth, |_| true, |_, _| Ok(bad_pm))
            .is_err()
    );
    Ok(())
}

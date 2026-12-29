//! Offline-replay adversarial tests for `id_events::idset::project`.
//!
//! Covers fail-closed snapshot duplicate rejection, undefined view/writer-set
//! rejection, non-owner writer-set forgery rejection, applied/frontier gates,
//! prospective vs. retroactive `include_history` admission, bounded `Rescind`
//! and `AuthorRemoved` transitions, and `Scope` vs. `exceptions` precedence.

#![allow(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_events::idset::project::{
    OwnerVersion, Scope, ScopeMismatch, Snapshot, SnapshotEvent, View, WhyNotCounted, project,
};
use id_events::idset::view::ProjectionError;
use id_events::idset::{Entry, Excludes, Rescind, WriterSet};
use p2panda_core::Hash;

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn hash(label: &[u8]) -> Hash {
    Hash::digest(label)
}

fn ev(
    id: Hash,
    signer: AuthorKey,
    kind: &str,
    subject: Option<&str>,
    deps: Vec<Hash>,
) -> SnapshotEvent {
    SnapshotEvent {
        id,
        author: signer,
        kind: kind.to_owned(),
        subject: subject.map(str::to_owned),
        deps,
    }
}

fn key_set(set_id: Hash, version: u64, owner: AuthorKey, entries: Vec<Entry>) -> WriterSet {
    WriterSet {
        set_id,
        version,
        owner,
        scope: None,
        entries,
        excludes: Excludes(Vec::new()),
    }
}

fn base_view(
    owner: AuthorKey,
    set_id: Hash,
    set_seq: u64,
    config_event: Hash,
    frontier: Vec<Hash>,
    resolution: Hash,
) -> View {
    View {
        view_id: hash(b"view-id"),
        config_seq: 1,
        config_event,
        owner,
        set_id,
        set_seq,
        frontier,
        resolution,
        subject_scope: Scope::Any,
        kind_scope: Scope::Any,
        exceptions: BTreeSet::new(),
    }
}

#[test]
fn offline_replay_snapshot_and_project_reject_duplicates_unapplied_roots_and_forged_owner() {
    let owner = author(1);
    let imposter = author(9);
    let writer = author(2);
    let set_id = hash(b"set-1");
    let resolution = hash(b"res-1");
    let cfg_id = hash(b"cfg-1");
    let set_v1_id = hash(b"set-v1");

    // 1. Duplicate event insertion fails closed.
    let mut snap = Snapshot::new();
    snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true)
        .expect("insert cfg");
    assert_eq!(
        snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true),
        Err(ProjectionError::DuplicateEvent(cfg_id))
    );

    // 2. Unapplied config_event fails closed with Undefined("view").
    let mut unapplied_cfg_snap = Snapshot::new();
    unapplied_cfg_snap
        .insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), false)
        .expect("insert unapplied cfg");
    let view = base_view(owner, set_id, 1, cfg_id, vec![cfg_id], resolution);
    assert_eq!(
        project(&view, &[], &unapplied_cfg_snap, &[]),
        Err(ProjectionError::Undefined("view"))
    );

    // 3. Unapplied selected writer-set head fails closed with Undefined("writer-set").
    snap.insert(
        ev(set_v1_id, owner, "idset.writer", None, Vec::new()),
        false,
    )
    .expect("insert unapplied set");
    let ws = key_set(
        set_id,
        1,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: false,
        }],
    );
    let ov = OwnerVersion::admission(set_v1_id, &ws, &[], &resolution, &[]).expect("admission");
    assert_eq!(
        project(&view, &[ov], &snap, &[]),
        Err(ProjectionError::Undefined("writer-set"))
    );

    // 4. Writer-set event signed by non-owner fails closed with InvalidWriterSet.
    let forged_id = hash(b"forged-set-v1");
    snap.insert(
        ev(forged_id, imposter, "idset.writer", None, Vec::new()),
        true,
    )
    .expect("insert forged set");
    let forged_ov =
        OwnerVersion::admission(forged_id, &ws, &[], &resolution, &[]).expect("forged admission");
    assert_eq!(
        project(&view, &[forged_ov], &snap, &[]),
        Err(ProjectionError::InvalidWriterSet(forged_id))
    );
}

#[test]
fn offline_replay_frontier_and_applied_gates_filter_claims_deterministically() {
    let owner = author(1);
    let writer = author(2);
    let set_id = hash(b"set-frontier");
    let resolution = hash(b"res-frontier");
    let cfg_id = hash(b"cfg-frontier");
    let set_v1_id = hash(b"set-v1-frontier");
    let claim_in = hash(b"claim-in-frontier");
    let claim_after = hash(b"claim-after-frontier");
    let claim_unapplied = hash(b"claim-unapplied");

    let mut snap = Snapshot::new();
    snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true)
        .expect("cfg");
    snap.insert(ev(set_v1_id, owner, "idset.writer", None, Vec::new()), true)
        .expect("set v1");
    snap.insert(
        ev(
            claim_in,
            writer,
            "claim.note",
            Some("sub-a"),
            vec![set_v1_id],
        ),
        true,
    )
    .expect("claim_in");
    snap.insert(
        ev(
            claim_after,
            writer,
            "claim.note",
            Some("sub-a"),
            vec![claim_in],
        ),
        true,
    )
    .expect("claim_after");
    snap.insert(
        ev(
            claim_unapplied,
            writer,
            "claim.note",
            Some("sub-a"),
            vec![set_v1_id],
        ),
        false,
    )
    .expect("claim_unapplied");

    let ws = key_set(
        set_id,
        1,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: false,
        }],
    );
    let ov = OwnerVersion::admission(set_v1_id, &ws, &[], &resolution, &[]).expect("admission");
    let view = base_view(owner, set_id, 1, cfg_id, vec![claim_in], resolution);

    let proj = project(
        &view,
        &[ov],
        &snap,
        &[claim_in, claim_after, claim_unapplied],
    )
    .expect("project");

    // Unapplied claim appears in neither counted nor uncounted.
    assert_eq!(proj.counted.len(), 1);
    assert_eq!(proj.counted[0].claim, claim_in);
    assert_eq!(proj.counted[0].governed_by, Some(1));

    assert_eq!(proj.uncounted.len(), 1);
    assert_eq!(proj.uncounted[0].claim, claim_after);
    assert_eq!(proj.uncounted[0].reason, WhyNotCounted::AfterFrontier);
    assert!(proj.uncounted[0].signature_ok);

    assert_eq!(proj.provenance.set_head, set_v1_id);
    assert_eq!(proj.provenance.resolution, resolution);
}

#[test]
fn offline_replay_retro_history_import_and_never_admitted_boundaries() {
    let owner = author(1);
    let writer = author(2);
    let stranger = author(7);
    let set_id = hash(b"set-retro");
    let resolution = hash(b"res-retro");
    let cfg_id = hash(b"cfg-retro");
    let early_claim = hash(b"early-claim");
    let stranger_claim = hash(b"stranger-claim");
    let set_v1_id = hash(b"set-v1-no-retro");
    let set_v2_id = hash(b"set-v2-retro");

    let mut snap = Snapshot::new();
    snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true)
        .expect("cfg");
    snap.insert(
        ev(early_claim, writer, "claim.note", Some("s"), Vec::new()),
        true,
    )
    .expect("early");
    snap.insert(
        ev(
            stranger_claim,
            stranger,
            "claim.note",
            Some("s"),
            Vec::new(),
        ),
        true,
    )
    .expect("stranger");
    // v1 sees early_claim but sets include_history: false.
    snap.insert(
        ev(set_v1_id, owner, "idset.writer", None, vec![early_claim]),
        true,
    )
    .expect("v1");
    // v2 sees v1 (and transitively early_claim) and enables include_history: true.
    snap.insert(
        ev(set_v2_id, owner, "idset.writer", None, vec![set_v1_id]),
        true,
    )
    .expect("v2");

    let ws1 = key_set(
        set_id,
        1,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: false,
        }],
    );
    let ws2 = key_set(
        set_id,
        2,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: true,
        }],
    );
    let ov1 = OwnerVersion::admission(set_v1_id, &ws1, &[], &resolution, &[]).expect("ov1");
    let ov2 = OwnerVersion::admission(set_v2_id, &ws2, &[], &resolution, &[]).expect("ov2");

    // At set_seq == 1: early_claim is HistoryNotImported; stranger is AuthorNeverAdmitted.
    let view_v1 = base_view(
        owner,
        set_id,
        1,
        cfg_id,
        vec![set_v1_id, stranger_claim],
        resolution,
    );
    let proj_v1 = project(
        &view_v1,
        &[ov1.clone(), ov2.clone()],
        &snap,
        &[early_claim, stranger_claim],
    )
    .expect("proj v1");
    assert!(proj_v1.counted.is_empty());
    let reasons_v1: Vec<(Hash, WhyNotCounted)> = proj_v1
        .uncounted
        .iter()
        .map(|u| (u.claim, u.reason))
        .collect();
    assert!(reasons_v1.contains(&(early_claim, WhyNotCounted::HistoryNotImported)));
    assert!(reasons_v1.contains(&(stranger_claim, WhyNotCounted::AuthorNeverAdmitted)));

    // At set_seq == 2: retro import brings early_claim into counted governed by seq 2.
    let view_v2 = base_view(
        owner,
        set_id,
        2,
        cfg_id,
        vec![set_v2_id, stranger_claim],
        resolution,
    );
    let proj_v2 =
        project(&view_v2, &[ov1, ov2], &snap, &[early_claim, stranger_claim]).expect("proj v2");
    assert_eq!(proj_v2.counted.len(), 1);
    assert_eq!(proj_v2.counted[0].claim, early_claim);
    assert_eq!(proj_v2.counted[0].governed_by, Some(2));
    assert_eq!(proj_v2.uncounted.len(), 1);
    assert_eq!(proj_v2.uncounted[0].claim, stranger_claim);
    assert_eq!(
        proj_v2.uncounted[0].reason,
        WhyNotCounted::AuthorNeverAdmitted
    );
}

#[test]
fn offline_replay_rescind_through_bound_and_author_removal() {
    let owner = author(1);
    let writer = author(2);
    let set_id = hash(b"set-rescind");
    let resolution = hash(b"res-rescind");
    let cfg_id = hash(b"cfg-rescind");
    let v1_id = hash(b"v1-admit");
    let c_old = hash(b"c-old");
    let c_mid = hash(b"c-mid");
    let v2_rescind_id = hash(b"v2-rescind");
    let v3_remove_id = hash(b"v3-remove");
    let c_post_remove = hash(b"c-post-remove");

    let mut snap = Snapshot::new();
    snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true)
        .expect("cfg");
    snap.insert(ev(v1_id, owner, "idset.writer", None, Vec::new()), true)
        .expect("v1");
    snap.insert(
        ev(c_old, writer, "claim.note", Some("s"), vec![v1_id]),
        true,
    )
    .expect("c_old");
    snap.insert(
        ev(c_mid, writer, "claim.note", Some("s"), vec![c_old]),
        true,
    )
    .expect("c_mid");
    // Rescind at seq 2 sees c_mid, but bounds erasure `through: Some(c_old)`.
    snap.insert(
        ev(
            v2_rescind_id,
            owner,
            "idset.rescind",
            None,
            vec![v1_id, c_mid],
        ),
        true,
    )
    .expect("v2");
    // Admission at seq 3 removes writer.
    snap.insert(
        ev(
            v3_remove_id,
            owner,
            "idset.writer",
            None,
            vec![v2_rescind_id],
        ),
        true,
    )
    .expect("v3");
    snap.insert(
        ev(
            c_post_remove,
            writer,
            "claim.note",
            Some("s"),
            vec![v3_remove_id],
        ),
        true,
    )
    .expect("c_post_remove");

    let ws1 = key_set(
        set_id,
        1,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: false,
        }],
    );
    let ov1 = OwnerVersion::admission(v1_id, &ws1, &[], &resolution, &[]).expect("ov1");

    let rescind = Rescind {
        set_id,
        from_version: 1,
        target: Entry::Key {
            author: writer,
            include_history: false,
        },
        through: Some(c_old),
    };
    let ov2 = OwnerVersion::rescind(v2_rescind_id, 2, owner, &rescind, &[], &resolution, &[])
        .expect("ov2");

    let ws3 = key_set(set_id, 3, owner, Vec::new());
    let ov3 = OwnerVersion::admission(v3_remove_id, &ws3, &[], &resolution, &[]).expect("ov3");

    let view = base_view(owner, set_id, 3, cfg_id, vec![c_post_remove], resolution);
    let proj = project(
        &view,
        &[ov1, ov2, ov3],
        &snap,
        &[c_old, c_mid, c_post_remove],
    )
    .expect("project");

    // c_mid survives because it is outside `through: Some(c_old)`.
    assert_eq!(proj.counted.len(), 1);
    assert_eq!(proj.counted[0].claim, c_mid);
    assert_eq!(proj.counted[0].governed_by, Some(1));

    let uncounted: Vec<(Hash, WhyNotCounted)> =
        proj.uncounted.iter().map(|u| (u.claim, u.reason)).collect();
    assert!(uncounted.contains(&(c_old, WhyNotCounted::RescindedSince(2))));
    assert!(uncounted.contains(&(c_post_remove, WhyNotCounted::AuthorRemoved(3))));
}

#[test]
fn offline_replay_scope_filters_and_view_exceptions_override() {
    let owner = author(1);
    let writer = author(2);
    let outsider = author(8);
    let set_id = hash(b"set-scope");
    let resolution = hash(b"res-scope");
    let cfg_id = hash(b"cfg-scope");
    let v1_id = hash(b"v1-scope");
    let bad_subject = hash(b"claim-bad-subject");
    let bad_kind = hash(b"claim-bad-kind");
    let excepted_outsider = hash(b"claim-excepted-outsider");
    let missing_exception = hash(b"claim-not-in-snapshot");

    let mut snap = Snapshot::new();
    snap.insert(ev(cfg_id, owner, "idset.view", None, Vec::new()), true)
        .expect("cfg");
    snap.insert(ev(v1_id, owner, "idset.writer", None, Vec::new()), true)
        .expect("v1");
    snap.insert(
        ev(
            bad_subject,
            writer,
            "claim.vote",
            Some("other-sub"),
            vec![v1_id],
        ),
        true,
    )
    .expect("bad_subject");
    snap.insert(
        ev(
            bad_kind,
            writer,
            "claim.other",
            Some("target-sub"),
            vec![v1_id],
        ),
        true,
    )
    .expect("bad_kind");
    snap.insert(
        ev(
            excepted_outsider,
            outsider,
            "claim.other",
            Some("other-sub"),
            vec![v1_id],
        ),
        true,
    )
    .expect("excepted");

    let ws1 = key_set(
        set_id,
        1,
        owner,
        vec![Entry::Key {
            author: writer,
            include_history: false,
        }],
    );
    let ov1 = OwnerVersion::admission(v1_id, &ws1, &[], &resolution, &[]).expect("ov1");

    let mut view = base_view(
        owner,
        set_id,
        1,
        cfg_id,
        vec![bad_subject, bad_kind, excepted_outsider],
        resolution,
    );
    view.subject_scope = Scope::Only(BTreeSet::from(["target-sub".to_owned()]));
    view.kind_scope = Scope::Only(BTreeSet::from(["claim.vote".to_owned()]));
    view.exceptions = BTreeSet::from([excepted_outsider, missing_exception]);

    // Note: excepted_outsider is evaluated even when omitted from `candidates`,
    // and missing_exception does not error or fire.
    let proj = project(&view, &[ov1], &snap, &[bad_subject, bad_kind]).expect("project");

    assert_eq!(proj.counted.len(), 1);
    assert_eq!(proj.counted[0].claim, excepted_outsider);
    assert_eq!(proj.counted[0].governed_by, None);

    let uncounted: Vec<(Hash, WhyNotCounted)> =
        proj.uncounted.iter().map(|u| (u.claim, u.reason)).collect();
    assert!(uncounted.contains(&(
        bad_subject,
        WhyNotCounted::OutOfScope(ScopeMismatch::Subject)
    )));
    assert!(uncounted.contains(&(bad_kind, WhyNotCounted::OutOfScope(ScopeMismatch::Kind))));
}

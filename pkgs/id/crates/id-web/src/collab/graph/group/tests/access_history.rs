use id_events::groups::event::encode;
use id_store::collab_graph::{AccessChange, AccessOp, DocumentLog, SessionClose};
use id_store::talk_page::{ChangeKind, Checkpoint, EntryRef, verify_chain_to_head};

use super::super::history::{record, replay};
use super::*;

fn position(log: &DocumentLog, d: &Descriptor) -> Result<Checkpoint> {
    Ok(log
        .document_changelog(&d.id()?, "private")?
        .last()
        .context("access head")?
        .checkpoint()?)
}

fn member(event: &Event) -> Result<AccessOp> {
    Ok(AccessOp::Membership(encode(event)?))
}

#[test]
fn private_access_chain_rebuilds_grants_and_roles_without_plaintext() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.redb");
    let log = DocumentLog::open(&path)?;
    let (gate, session) = setup()?;
    let d = &gate.descriptor;
    let down = MemberOp::SetRole {
        member: key(2),
        role: Role::Read,
    };
    let leave = MemberOp::Remove {
        member: key(2),
        mode: RemoveMode::Revoke,
    };
    let feed = events(&[down, leave])?;
    let admin = signer(1);
    let opening = AccessChange {
        signer: &admin,
        at_ms: 1_000,
        ceiling: "private",
        expected_head: None,
    };
    let first = record(&log, d, group(), &feed[..1], member(&feed[0])?, opening)?;
    let retry = record(&log, d, group(), &feed[..1], member(&feed[0])?, opening)?;
    assert_eq!(retry.current, first.current);
    assert!(
        first
            .authority
            .allows(&session, &key(2), Write, None, check(30))
    );
    assert!(log.descriptor(&session.doc, "private").is_err());
    assert!(
        log.create(
            d,
            &serde_json::json!({"type":"doc","content":[{"type":"paragraph"}]})
        )
        .is_err()
    );
    assert!(log.document_changelog(&session.doc, "internal").is_err());
    assert!(replay(&log, d, group(), &feed[..1], "internal").is_err());

    let signed = root()?.sign("admin", &admin)?;
    let parent = signed.id(ID_PROFILE)?;
    let next = |at_ms| -> Result<AccessChange<'_>> {
        Ok(AccessChange {
            at_ms,
            expected_head: Some(position(&log, d)?),
            ..opening
        })
    };
    let grant = next(30_000)?;
    let active = record(
        &log,
        d,
        group(),
        &feed[..1],
        AccessOp::Grant(signed.clone()),
        grant,
    )?;
    assert!(
        active
            .authority
            .allows(&session, &key(6), Read, Some(parent), check(31))
    );
    assert_ne!(active.current, first.current);
    let delegate = signer(6);
    let leaf = child(parent, &session.doc)?.sign("delegate", &delegate)?;
    let grant_id = leaf.id(ID_PROFILE)?;
    let by_guest = AccessChange {
        signer: &delegate,
        ..next(31_000)?
    };
    let guest = record(
        &log,
        d,
        group(),
        &feed[..1],
        AccessOp::Grant(leaf),
        by_guest,
    )?;
    assert!(
        guest
            .authority
            .allows(&session, &key(7), Read, Some(grant_id), check(32))
    );
    assert!(
        !guest
            .authority
            .allows(&session, &key(7), Write, Some(grant_id), check(32))
    );

    let downgrade = record(
        &log,
        d,
        group(),
        &feed[..2],
        member(&feed[1])?,
        next(32_000)?,
    )?;
    assert!(
        !downgrade
            .authority
            .allows(&session, &key(2), Write, None, check(32))
    );
    assert!(
        downgrade
            .authority
            .allows(&session, &key(2), Read, None, check(32))
    );
    let revoke = AccessOp::Revoke(sign_revocation(parent, "admin", &admin)?);
    let cut = record(&log, d, group(), &feed[..2], revoke, next(33_000)?)?;
    assert!(
        !cut.authority
            .allows(&session, &key(7), Read, Some(grant_id), check(33))
    );
    let final_state = record(&log, d, group(), &feed, member(&feed[2])?, next(34_000)?)?;
    assert_ne!(cut.current, final_state.current);
    assert!(
        !final_state
            .authority
            .allows(&session, &key(2), Read, None, check(35))
    );
    let head = position(&log, d)?;
    assert_eq!(head.seq, 5);
    assert_eq!(
        final_state.current,
        format!("content/raw-blake3-256.{}", hex_encode(head.hash.digest()))
    );
    drop(log);

    let cold = DocumentLog::open_existing(path)?;
    let state = replay(&cold, d, group(), &feed, "private")?;
    assert_eq!(state.current, final_state.current);
    assert!(
        !state
            .authority
            .allows(&session, &key(7), Read, Some(grant_id), check(35))
    );
    assert!(
        !state
            .authority
            .allows(&session, &key(2), Read, None, check(35))
    );
    assert!(
        state
            .authority
            .allows(&session, &key(1), Write, None, check(35))
    );
    assert!(replay(&cold, d, group(), &feed[..2], "private").is_err());
    let chain = cold.document_changelog(&session.doc, "private")?;
    assert_eq!(chain.len(), 6);
    for (entry, actor) in chain.iter().zip([1, 1, 6, 1, 1, 1]) {
        let signed = entry.signed();
        assert_eq!(signed.kind(), ChangeKind::Mark);
        assert_eq!(signed.actor(), &key(actor));
        assert!(matches!(signed.refs(), [EntryRef::Content(_)]));
    }
    let object = chain[0].signed().object_id();
    assert_eq!(
        session.doc,
        format!("content/raw-blake3-256.{}", hex_encode(object))
    );
    assert_eq!(
        verify_chain_to_head(object, None, &chain, Some(head))?,
        Some(head)
    );
    assert!(verify_chain_to_head(object, None, &chain[..5], Some(head)).is_err());
    Ok(())
}

#[test]
fn access_denials_are_atomic_and_cannot_shorten_the_verified_group_feed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let log = DocumentLog::open(dir.path().join("access.redb"))?;
    let (gate, session) = setup()?;
    let d = &gate.descriptor;
    let feed = events(&[MemberOp::Remove {
        member: key(2),
        mode: RemoveMode::Revoke,
    }])?;
    let admin = signer(1);
    let first = AccessChange {
        signer: &admin,
        at_ms: 1_000,
        ceiling: "private",
        expected_head: None,
    };
    let wrong = AccessChange {
        signer: &signer(99),
        ..first
    };
    let enroll = member(&feed[0])?;
    for invalid in [
        wrong,
        AccessChange {
            ceiling: "public",
            ..first
        },
    ] {
        assert!(record(&log, d, group(), &feed[..1], enroll.clone(), invalid).is_err());
    }
    assert!(record(&log, d, group(), &feed, enroll.clone(), first).is_err());
    assert!(log.access_history(d, "private").is_err());
    record(&log, d, group(), &feed[..1], enroll, first)?;
    let before = position(&log, d)?;
    let next = AccessChange {
        expected_head: Some(before),
        at_ms: 30_000,
        ..first
    };
    let signed = root()?.sign("admin", &admin)?;
    let parent = signed.id(ID_PROFILE)?;
    let grant = AccessOp::Grant(signed.clone());
    let stale = AccessChange {
        expected_head: None,
        ..next
    };
    assert!(record(&log, d, group(), &feed[..1], grant.clone(), stale).is_err());
    assert!(record(&log, d, group(), &feed, grant.clone(), next).is_err());
    let mut altered = feed.clone();
    altered[1].body = Body::Member(MemberOp::SetRole {
        member: key(2),
        role: Role::Read,
    });
    assert!(record(&log, d, group(), &altered, member(&feed[1])?, next).is_err());
    let mut forged = signed;
    forged.signature[1] ^= 1;
    assert!(record(&log, d, group(), &feed[..1], AccessOp::Grant(forged), next).is_err());
    assert_eq!(position(&log, d)?, before);
    record(&log, d, group(), &feed[..1], grant, next)?;
    let grant_head = position(&log, d)?;
    let guest = signer(6);
    let by_guest = AccessChange {
        signer: &guest,
        expected_head: Some(grant_head),
        at_ms: 31_000,
        ..next
    };
    let mut widened = child(parent, &session.doc)?;
    widened.area.time.start = Some(19);
    let bad = AccessOp::Grant(widened.sign("delegate", &guest)?);
    assert!(record(&log, d, group(), &feed[..1], bad, by_guest).is_err());
    let bad = AccessOp::Revoke(sign_revocation(parent, "delegate", &guest)?);
    assert!(record(&log, d, group(), &feed[..1], bad, by_guest).is_err());
    assert_eq!(position(&log, d)?, grant_head);
    assert!(replay(&log, d, group(), &feed, "private").is_err());
    Ok(())
}

#[test]
fn group_access_and_session_changes_share_one_retained_head() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let log = DocumentLog::open(dir.path().join("internal.redb"))?;
    let (gate, mut session) = setup()?;
    let mut d = gate.descriptor;
    d.classification = "internal".into();
    session.doc = d.id()?;
    session.initial_head.clone_from(&d.origin);
    log.create(
        &d,
        &serde_json::json!({"type":"doc","content":[{"type":"paragraph"}]}),
    )?;
    let feed = events(&[])?;
    let admin = signer(1);
    let first = AccessChange {
        signer: &admin,
        at_ms: 1_000,
        ceiling: "internal",
        expected_head: None,
    };
    record(&log, &d, group(), &feed, member(&feed[0])?, first)?;
    let prior = Some(position(&log, &d)?);
    let close = SessionClose {
        participants: &[key(1)],
        expected_through: None,
        opened_at: 2_000,
        closed_at: 3_000,
        ceiling: "internal",
        expected_head: prior,
    };
    let closed = log.close_session(&session, &signer(99), close, |s, _, _| s == &session)?;
    let grant = AccessOp::Grant(root()?.sign("admin", &admin)?);
    let stale = AccessChange {
        expected_head: prior,
        at_ms: 30_000,
        ..first
    };
    assert!(record(&log, &d, group(), &feed, grant.clone(), stale).is_err());
    let next = AccessChange {
        expected_head: Some(closed.entry.checkpoint()?),
        ..stale
    };
    record(&log, &d, group(), &feed, grant, next)?;
    let chain = log.document_changelog(&session.doc, "internal")?;
    assert_eq!(
        chain.iter().map(|e| e.signed().kind()).collect::<Vec<_>>(),
        [ChangeKind::Mark, ChangeKind::Session, ChangeKind::Mark]
    );
    assert_eq!(log.access_history(&d, "internal")?.len(), 2);
    assert!(log.session_close(&session, "internal")?.as_ref() == Some(&closed));
    Ok(())
}

//! Reopen the signed document history between two encrypted batches.
//! The assisting relay stores neither the editor frame nor any member keys.

use id_events::groups::event::encode;
use id_store::collab_graph::{AccessChange, AccessOp};

use super::super::super::history::{record, replay};
use super::super::super::tests::events;
use super::super::audit::{Admission, Evidence};
use super::*;
use super::*;

#[test]
fn cold_access_history_controls_delivery_after_revocation_and_removal() -> Result<()> {
    let (gate, opening, dir) = fixture()?;
    let descriptor = &gate.descriptor;
    let path = dir.path().join("group.redb");
    let log = DocumentLog::open_existing(&path)?;
    let feed = events(&[MemberOp::Remove {
        member: key(2),
        mode: RemoveMode::Revoke,
    }])?;
    let owner = signer(1);
    let first = AccessChange {
        signer: &owner,
        at_ms: 1_000,
        ceiling: "private",
        expected_head: None,
    };
    let next = |at_ms| -> Result<AccessChange<'_>> {
        let head = log
            .document_changelog(&opening.doc, "private")?
            .last()
            .context("signed access head")?
            .checkpoint()?;
        Ok(AccessChange {
            at_ms,
            expected_head: Some(head),
            ..first
        })
    };
    record(
        &log,
        descriptor,
        group(),
        &feed[..1],
        AccessOp::Membership(encode(&feed[0])?),
        first,
    )?;
    let grant = root()?.sign("admin", &owner)?;
    let leaf = grant.id(id_core::graph::delegation::ID_PROFILE)?;
    let initial = record(
        &log,
        descriptor,
        group(),
        &feed[..1],
        AccessOp::Grant(grant),
        next(30_000)?,
    )?;
    let before = initial.delivery(&opening, 30, |_, tier| tier == "private")?;
    let mut keys = devices(before.audience(), &[1, 2, 3, 6])?;
    let [admin, member, reader, guest] = keys.as_mut_slice() else {
        anyhow::bail!("devices")
    };
    let signed = before.sign(&signer(2), Position::default(), &frame(0)?)?;
    let first_packet = before.protect(&signed, &signer(2), Some(member))?;
    let relay = dir.path().join("first-packet");
    std::fs::write(&relay, first_packet.encode()?)?;
    for (actor, client) in [(1, &mut *admin), (3, &mut *reader), (6, &mut *guest)] {
        assert_eq!(
            before.open(
                &first_packet,
                Position::default(),
                &key(actor),
                Some(client)
            )?,
            signed
        );
    }
    let revoke = id_core::graph::delegation::sign_revocation(leaf, "admin", &owner)?;
    let cut = record(
        &log,
        descriptor,
        group(),
        &feed[..1],
        AccessOp::Revoke(revoke),
        next(31_000)?,
    )?;
    let fewer = cut.delivery(&opening, 31, |_, _| true)?;
    assert!(fewer.join(&key(6), Some(guest)).is_err());
    assert!(fewer.join(&key(1), Some(admin)).is_err());
    for change in admin.remove(
        fewer.audience(),
        &DeviceSets::new(),
        key(6),
        &Default::default(),
    )? {
        for client in [&mut *member, &mut *reader, &mut *guest] {
            client.process(&change)?;
        }
    }
    fewer.join(&key(1), Some(admin))?;
    let changed = record(
        &log,
        descriptor,
        group(),
        &feed,
        AccessOp::Membership(encode(&feed[1])?),
        next(32_000)?,
    )?;
    drop(log);
    let reopened = DocumentLog::open_existing(path)?;
    let state = replay(&reopened, descriptor, group(), &feed, "private")?;
    assert_eq!(changed.current, state.current);
    let after = state.delivery(&opening, 33, |_, _| true)?;
    assert!(after.join(&key(1), Some(admin)).is_err());
    assert!(after.join(&key(2), Some(member)).is_err());
    for change in admin.remove(
        after.audience(),
        &DeviceSets::new(),
        key(2),
        &Default::default(),
    )? {
        member.process(&change)?;
        reader.process(&change)?;
    }
    let old = Packet::decode(&std::fs::read(relay)?, true)?;
    let (_, previous) = old.audit_at(true, Position::default())?;
    assert_eq!(previous.authority, initial.current);
    assert_eq!(previous.author, hex_encode(&key(2)));
    assert!(
        after
            .open(&old, Position::default(), &key(3), Some(reader))
            .is_err()
    );
    let position = Position {
        session: Some(previous),
        author: None,
    };
    // Resolve the old authority from the complete signed record after the
    // revocation and removal. No encryption key is available to this check.
    let evidence = Evidence {
        log: &reopened,
        descriptor,
        group: group(),
        verified: &feed,
        ceiling: "private",
    };
    let original = Admission {
        opening: &opening,
        position: Position::default(),
        authority: &initial.current,
        at_ms: 30_500,
    };
    let cleared = |_: &Key, tier: &str| tier == "private";
    assert_eq!(old.audit_history(evidence, original, cleared)?, previous);
    assert!(
        old.audit_history(evidence, original, |actor, _| actor != &key(2))
            .is_err()
    );
    for invalid in [
        Admission {
            authority: &state.current,
            ..original
        },
        Admission {
            at_ms: 29_999,
            ..original
        },
        Admission {
            at_ms: 31_001,
            ..original
        },
        Admission {
            position,
            ..original
        },
    ] {
        assert!(old.audit_history(evidence, invalid, cleared).is_err());
    }
    let mut altered = feed.clone();
    altered[1].at = Some(17);
    for invalid in [
        Evidence {
            verified: &feed[..1],
            ..evidence
        },
        Evidence {
            verified: &altered,
            ..evidence
        },
        Evidence {
            ceiling: "internal",
            ..evidence
        },
    ] {
        assert!(old.audit_history(invalid, original, cleared).is_err());
    }
    let mut broken = Packet::decode(&old.encode()?, true)?;
    let Body::Encrypted { signature, .. } = &mut broken.body else {
        anyhow::bail!("expected ciphertext")
    };
    signature[0] ^= 1;
    assert!(broken.audit_history(evidence, original, cleared).is_err());

    let second = after.sign(&owner, position, &frame(1)?)?;
    let packet = after.protect(&second, &owner, Some(admin))?;
    assert_eq!(packet.audit_at(true, position)?.1.authority, state.current);
    let current = Admission {
        opening: &opening,
        position,
        authority: &state.current,
        at_ms: 33_000,
    };
    let audited = packet.audit_history(evidence, current, cleared)?;
    assert_eq!(audited.author, hex_encode(&key(1)));
    assert_eq!(audited.previous_batch.as_ref(), Some(&previous.operation));
    assert!(packet.audit_history(evidence, original, cleared).is_err());
    assert_eq!(
        after.open(&packet, position, &key(3), Some(reader))?,
        second
    );
    let Body::Encrypted { messages, .. } = packet.body else {
        anyhow::bail!("unprotected")
    };
    for client in [member, guest] {
        let held = client.process(messages.last().context("application")?)?;
        assert!(matches!(held.as_slice(), [Received::Withheld(_)]));
    }
    Ok(())
}

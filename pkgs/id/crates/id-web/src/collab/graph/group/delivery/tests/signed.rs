//! Two independently populated signed event stores. Only the authority
//! has the access signer. A cold replica receives an untrusted copy of
//! the closed access database and opaque packets via a non-member host.

use id_core::membership::body::{decode_body, encode_body};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::chain::{self, ChainExt};
use id_store::collab_graph::{AccessChange, AccessOp, Descriptor};
use id_store::talk_page::Checkpoint;
use p2panda_core::Hash;
use std::path::Path;

use super::super::super::super::directory::{Carrier, Directory, SignedHint};
use super::super::super::signed::{Live, SignedGroup};
use super::*;

use super::super::audit::{Admission, Evidence};
use super::super::relay::OpaqueRelay;

mod browser;

const TIER: &str = "private";

fn cleared(_: &Key, tier: &str) -> bool {
    tier == TIER
}

// Canonical group.op v1 vectors. Each pair is an individual account
// followed by its p2panda-auth access level. The production codec must
// decode and round-trip the fixture before a real chain signature is made.
fn operation(kind: &str, target: u8, access: u8) -> Result<Vec<u8>> {
    let mut wire = b"\x84\x68group.op\x01".to_vec();
    wire.push(0x60 + u8::try_from(kind.len())?);
    wire.extend_from_slice(kind.as_bytes());
    let member = |wire: &mut Vec<u8>, n| {
        wire.extend_from_slice(b"\x82\x00\x58\x21\x00");
        wire.extend_from_slice(&key(n));
    };
    if kind == "create" {
        wire.extend_from_slice(b"\x82\x82");
        member(&mut wire, 1);
        wire.push(3);
    }
    wire.push(if kind == "remove" { 0x81 } else { 0x82 });
    member(&mut wire, target);
    if kind != "remove" {
        wire.push(access);
    }
    let action = decode_body(&wire)?.context("group operation")?;
    assert_eq!(encode_body(&action)?, wire);
    Ok(wire)
}

fn ingest(
    stores: [&mut EventStore; 2],
    group: Option<Hash>,
    seq: u32,
    parent: Option<Hash>,
    body: &[u8],
) -> Result<Hash> {
    let ext = ChainExt {
        kind: "group.op".into(),
        group,
        after: parent.into_iter().collect(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let admin = p2panda_core::SigningKey::from_bytes(&[1; 32]);
    let event = chain::sign(&admin, seq, parent, Some(body), ext)?;
    for store in stores {
        let decision = store.ingest_with_body(&event.bytes, Some(body), 0)?;
        assert!(matches!(decision, Ingest::Accepted { id, .. } if id == event.id));
    }
    Ok(event.id)
}

fn copy_access(source: &Path, dir: &Path, number: u64) -> Result<DocumentLog> {
    let target = dir.join(format!("reader-{number}.redb"));
    std::fs::copy(source, &target)?;
    DocumentLog::open_existing(target)
}

fn tip(log: &DocumentLog, opening: &Session) -> Result<Checkpoint> {
    Ok(log
        .document_changelog(&opening.doc, TIER)?
        .last()
        .context("head")?
        .checkpoint()?)
}

fn directory(opening: &Session, head: &str, current: &str) -> Result<Directory> {
    let mut dir = Directory::default();
    let signed = SignedHint::issue(&signer(99), opening, head, current, 1, 30_000, 140_000)?;
    assert!(dir.ingest(&opening.doc, key(99), &signed.wire()?, 30_000)?);
    Ok(dir)
}

#[test]
fn test_signed_membership_and_cold_replica_gate_live_group_delivery() -> Result<()> {
    let host = tempfile::tempdir()?;
    let recipient = tempfile::tempdir()?;
    let mut a = EventStore::open(host.path(), WaitingLimits::default(), 0)?;
    let mut b = EventStore::open(recipient.path(), WaitingLimits::default(), 0)?;
    let g = ingest([&mut a, &mut b], None, 0, None, &operation("create", 3, 1)?)?;
    let join = ingest(
        [&mut a, &mut b],
        Some(g),
        1,
        Some(g),
        &operation("join", 2, 1)?,
    )?;
    let up = ingest(
        [&mut a, &mut b],
        Some(g),
        2,
        Some(join),
        &operation("promote", 2, 2)?,
    )?;
    let owner = format!("content/raw-blake3-256.{}", g.to_hex());
    let d = Descriptor::new(&"11".repeat(32), "group", &owner, "rich", &owner, TIER)?;
    let opening = Session {
        doc: d.id()?,
        session: "group".into(),
        host: hex_encode(&key(99)),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    let admin = signer(1);
    let base = AccessChange {
        signer: &admin,
        at_ms: 1_000,
        ceiling: TIER,
        expected_head: None,
    };
    let source = host.path().join("access.redb");
    let mut log = DocumentLog::open(&source)?;
    assert!(SignedGroup::new(&a, &mut log, &d, join).is_err());
    let bad = AccessChange {
        signer: &signer(2),
        ..base
    };
    assert!(
        SignedGroup::new(&a, &mut log, &d, g)?
            .membership(g, bad)
            .is_err()
    );
    SignedGroup::new(&a, &mut log, &d, g)?.membership(g, base)?;
    let next = |log: &DocumentLog, at_ms| -> Result<AccessChange<'_>> {
        Ok(AccessChange {
            at_ms,
            expected_head: Some(tip(log, &opening)?),
            ..base
        })
    };
    let change = next(&log, 2_000)?;
    let mut doc = SignedGroup::new(&a, &mut log, &d, g)?;
    assert!(doc.membership(up, change).is_err());
    doc.membership(join, change)?;
    assert!(doc.audience(&opening, key(1), check(30), cleared).is_err());
    let change = next(&log, 3_000)?;
    SignedGroup::new(&a, &mut log, &d, g)?.membership(up, change)?;
    let mut grant = root()?;
    grant.area.namespace.clone_from(&owner);
    let envelope = grant.sign("admin", &admin)?;
    let leaf = envelope.id(id_core::graph::delegation::ID_PROFILE)?;
    let change = next(&log, 30_000)?;
    let current =
        SignedGroup::new(&a, &mut log, &d, g)?.access(AccessOp::Grant(envelope), change)?;
    drop(log);

    let mut replica = copy_access(&source, recipient.path(), 1)?;
    let mut log = DocumentLog::open_existing(&source)?;
    let leader = SignedGroup::new(&a, &mut log, &d, g)?;
    let peer = SignedGroup::new(&b, &mut replica, &d, g)?;
    let audience = leader.audience(&opening, key(1), check(30), cleared)?;
    assert!(
        peer.audience(&opening, key(99), check(30), cleared)
            .is_err()
    );
    let mut ciphers = devices(&audience, &[1, 2, 3, 6])?;
    let [manager, editor, reader, guest] = ciphers.as_mut_slice() else {
        anyhow::bail!("devices")
    };
    let hints = directory(&opening, &d.origin, &current)?;
    let start = Live {
        directory: &hints,
        opening: &opening,
        host: key(99),
        actor: key(2),
        leaf: None,
        now_ms: 30_000,
        ceiling: TIER,
        carrier: Carrier::WebSocket,
        position: Position::default(),
    };
    assert_eq!(leader.join(start, Some(editor), cleared)?.roster, current);
    let read = Live {
        carrier: Carrier::Iroh,
        actor: key(3),
        ..start
    };
    let delegated = Live {
        actor: key(6),
        leaf: Some(leaf),
        ..read
    };
    assert_eq!(peer.join(delegated, Some(guest), cleared)?.roster, current);
    for denied in [
        Live {
            leaf: None,
            ..delegated
        },
        Live {
            now_ms: 90_000,
            ..delegated
        },
        Live {
            actor: key(99),
            ..delegated
        },
        Live {
            ceiling: "internal",
            ..delegated
        },
        Live {
            host: key(98),
            ..delegated
        },
    ] {
        assert!(peer.join(denied, Some(guest), cleared).is_err());
    }
    assert!(peer.join(read, Some(reader), |_, _| false).is_err());
    let owner_live = Live {
        actor: key(1),
        ..start
    };
    let writers = [
        leader.join_access(owner_live, Some(manager), cleared)?.1,
        leader.join_access(start, Some(editor), cleared)?.1,
        peer.join_access(delegated, Some(guest), cleared)?.1,
    ];
    assert_eq!(writers, [true, true, false]);
    let mut ui = browser::Editors::start()?;
    let words = ui.edit(json!({
        "action": "open", "descriptor": d, "opening": opening, "roster": current,
        "writers": writers, "authors": [hex_encode(&key(1)), hex_encode(&key(2)), hex_encode(&key(6))],
    }), 0)?;
    assert!(
        peer.send(delegated, &signer(6), &words, Some(guest), cleared)
            .is_err()
    );
    assert!(
        leader
            .send(start, &admin, &words, Some(editor), cleared)
            .is_err()
    );
    let packet = leader.send(start, &signer(2), &words, Some(editor), cleared)?;

    // The non-member host retains and checks only ciphertext and the
    // author-signed header. Both independent accounts use the same wire.
    let relay = tempfile::tempdir()?;
    let retained = relay.path().join("opaque.redb");
    let wire = packet.encode()?;
    assert!(!wire.windows(words.len()).any(|w| w == words));
    let mut small = OpaqueRelay::open(&retained, &d, u64::try_from(wire.len())? - 1)?;
    assert!(
        leader
            .retain_packet(start, &mut small, &wire, cleared)
            .is_err()
    );
    drop(small);
    let mut store = OpaqueRelay::open(&retained, &d, 16 << 20)?;
    let mut damaged = wire.clone();
    *damaged.last_mut().context("wire")? ^= 1;
    assert!(
        leader
            .retain_packet(start, &mut store, &damaged, cleared)
            .is_err()
    );
    assert!(
        leader
            .retain_packet(owner_live, &mut store, &wire, cleared)
            .is_err()
    );
    assert!(
        leader
            .retain_packet(start, &mut store, &wire, |_, _| false)
            .is_err()
    );
    let committed = leader.retain_packet(start, &mut store, &wire, cleared)?;
    drop(store);
    let mut wrong = d.clone();
    wrong.origin = "a1".repeat(32);
    assert!(OpaqueRelay::open(&retained, &wrong, 16 << 20).is_err());
    let mut store = OpaqueRelay::open(&retained, &d, 16 << 20)?;
    assert_eq!(
        leader.retain_packet(start, &mut store, &wire, cleared)?,
        committed
    );
    let mut other_devices = devices(&audience, &[1, 2, 3, 6])?;
    let rival = leader.send(
        owner_live,
        &admin,
        &frame(0)?,
        Some(&mut other_devices[0]),
        cleared,
    )?;
    let Err(conflict) = leader.retain_packet(owner_live, &mut store, &rival.encode()?, cleared)
    else {
        anyhow::bail!("expected conflicting rival packet to be rejected");
    };
    assert!(conflict.is::<id_store::collab_graph::DocumentConflict>());
    assert!(
        peer.relay_packet(
            Live {
                leaf: None,
                ..delegated
            },
            &store,
            cleared
        )
        .is_err()
    );
    assert!(
        peer.relay_packet(
            Live {
                now_ms: 90_000,
                ..delegated
            },
            &store,
            cleared
        )
        .is_err()
    );
    assert!(peer.relay_packet(read, &store, |_, _| false).is_err());
    let first = peer.relay_packet(read, &store, cleared)?;
    assert_eq!(first.encode()?, wire);
    let (_, prior) = first.audit_at(true, Position::default())?;
    assert_eq!(prior.author, hex_encode(&key(2)));
    assert_eq!(prior.authority, current);
    assert_eq!(
        peer.receive(read, &first, Some(reader), cleared)?.frame,
        words
    );
    let guest_copy = peer.relay_packet(delegated, &store, cleared)?;
    let delivered = peer
        .receive(delegated, &guest_copy, Some(guest), cleared)?
        .frame;
    assert_eq!(delivered, words);
    let own_copy = leader.relay_packet(owner_live, &store, cleared)?;
    assert_eq!(
        leader
            .receive(owner_live, &own_copy, Some(manager), cleared)?
            .frame,
        words
    );
    assert_eq!(prior, &committed);
    ui.accept(json!({"action": "confirmed", "batch": prior, "frame": delivered}))?;

    // Replication of the demotion alone blocks service until the separate
    // document access record catches up. The old hint also remains stale.
    let demote = ingest(
        [&mut a, &mut b],
        Some(g),
        3,
        Some(up),
        &operation("demote", 2, 1)?,
    )?;
    let old = directory(&opening, &prior.operation, &current)?;
    let position = Position {
        session: Some(prior),
        author: Some(prior),
    };
    let stale = Live {
        position,
        directory: &old,
        now_ms: 31_000,
        ..start
    };
    assert!(
        SignedGroup::new(&b, &mut replica, &d, g)?
            .join(stale, Some(editor), cleared)
            .is_err()
    );
    let change = next(&log, 31_000)?;
    let mut leader = SignedGroup::new(&a, &mut log, &d, g)?;
    let demoted = leader.membership(demote, change)?;
    assert!(leader.join(stale, Some(editor), cleared).is_err());
    let down = directory(&opening, &prior.operation, &demoted)?;
    let viewer = Live {
        directory: &down,
        ..stale
    };
    let (target, writable) = leader.join_access(viewer, Some(editor), cleared)?;
    assert!(!writable);
    ui.accept(json!({"action": "demoted", "writable": writable, "roster": target.roster}))?;
    assert!(leader.relay_packet(start, &store, cleared).is_err());
    assert!(
        leader
            .send(viewer, &signer(2), &frame(1)?, Some(editor), cleared)
            .is_err()
    );
    let remove = ingest(
        [&mut a, &mut b],
        Some(g),
        4,
        Some(demote),
        &operation("remove", 2, 0)?,
    )?;
    let change = next(&log, 32_000)?;
    let latest = SignedGroup::new(&a, &mut log, &d, g)?.membership(remove, change)?;
    drop(log);
    drop(replica);
    let mut replica = copy_access(&source, recipient.path(), 2)?;
    let mut log = DocumentLog::open_existing(&source)?;
    drop(b);
    let b = EventStore::open(recipient.path(), WaitingLimits::default(), 32_000)?;
    let leader = SignedGroup::new(&a, &mut log, &d, g)?;
    let peer = SignedGroup::new(&b, &mut replica, &d, g)?;
    let post = directory(&opening, &prior.operation, &latest)?;
    let next = Live {
        position: Position {
            session: Some(prior),
            author: None,
        },
        directory: &post,
        now_ms: 32_000,
        ..owner_live
    };
    assert!(
        leader
            .join(
                Live {
                    actor: key(2),
                    ..next
                },
                Some(editor),
                cleared
            )
            .is_err()
    );
    assert!(leader.join(next, Some(manager), cleared).is_err());
    let audience = leader.audience(&opening, key(1), check(32), cleared)?;
    for control in manager.remove(&audience, &DeviceSets::new(), key(2), &Default::default())? {
        reader.process(&control)?;
        guest.process(&control)?;
        editor.process(&control)?;
    }
    let next_guest = Live {
        actor: key(6),
        leaf: Some(leaf),
        ..next
    };
    let (target, writable) = leader.join_access(next, Some(manager), cleared)?;
    assert!(writable);
    assert!(!peer.join_access(next_guest, Some(guest), cleared)?.1);
    let body = ui.edit(json!({"action":"removed", "roster": target.roster}), 1)?;
    let packet = leader.send(next, &admin, &body, Some(manager), cleared)?;
    let second = leader.retain_packet(next, &mut store, &packet.encode()?, cleared)?;
    drop(store);
    let store = OpaqueRelay::open(&retained, &d, 16 << 20)?;
    let receiver = Live {
        actor: key(3),
        carrier: Carrier::Iroh,
        ..next
    };
    assert!(
        peer.relay_packet(
            Live {
                actor: key(2),
                ..next
            },
            &store,
            cleared
        )
        .is_err()
    );
    let packet = peer.relay_packet(receiver, &store, cleared)?;
    assert_eq!(
        peer.receive(receiver, &packet, Some(reader), cleared)?
            .frame,
        body
    );
    let copy = peer.relay_packet(next_guest, &store, cleared)?;
    let delivered = peer.receive(next_guest, &copy, Some(guest), cleared)?.frame;
    assert_eq!(delivered, body);
    ui.finish(json!({"action":"confirmed", "batch": second, "frame": delivered}))?;
    let Body::Encrypted { messages, .. } = packet.body else {
        anyhow::bail!("private body")
    };
    let held = editor.process(messages.last().context("message")?)?;
    assert!(matches!(held.as_slice(), [Received::Withheld(_)]));
    let feed = b.membership_history(&g)?.context("signed history")?;
    let evidence = Evidence {
        log: &replica,
        descriptor: &d,
        group: g,
        verified: &feed,
        ceiling: TIER,
    };
    let then = Admission {
        opening: &opening,
        position: Position::default(),
        authority: &current,
        at_ms: 30_000,
    };
    assert_eq!(store.audit(evidence, then, cleared)?, committed);
    assert!(
        store
            .audit(
                evidence,
                Admission {
                    authority: &latest,
                    ..then
                },
                cleared
            )
            .is_err()
    );
    assert_eq!(
        store.audit(
            evidence,
            Admission {
                opening: &opening,
                position: next.position,
                authority: &latest,
                at_ms: 32_000,
            },
            cleared
        )?,
        second
    );
    drop(store);
    let disk = std::fs::read(retained)?;
    for plain in [&words, &body] {
        assert!(!disk.windows(plain.len()).any(|value| value == plain));
    }
    Ok(())
}

#[test]
fn test_signed_internal_opt_in_requires_the_admin_and_current_encryption_keys() -> Result<()> {
    use id_events::groups::{Body as GroupBody, Event, Policy, event};
    let paths = [tempfile::tempdir()?, tempfile::tempdir()?];
    let mut a = EventStore::open(paths[0].path(), WaitingLimits::default(), 0)?;
    let mut b = EventStore::open(paths[1].path(), WaitingLimits::default(), 0)?;
    let g = ingest([&mut a, &mut b], None, 0, None, &operation("create", 3, 1)?)?;
    let owner = format!("content/raw-blake3-256.{}", g.to_hex());
    let d = Descriptor::new(
        &"44".repeat(32),
        "group",
        &owner,
        "rich",
        &owner,
        "internal",
    )?;
    let opening = Session {
        doc: d.id()?,
        session: "internal".into(),
        host: hex_encode(&key(99)),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    let admin = signer(1);
    let base = AccessChange {
        signer: &admin,
        at_ms: 1_000,
        ceiling: TIER,
        expected_head: None,
    };
    let mut log = DocumentLog::open(paths[0].path().join("internal.redb"))?;
    let mut doc = SignedGroup::new(&a, &mut log, &d, g)?;
    let initial = doc.membership(g, base)?;
    let hints = directory(&opening, &d.origin, &initial)?;
    let live = Live {
        directory: &hints,
        carrier: Carrier::Iroh,
        opening: &opening,
        position: Position::default(),
        actor: key(1),
        host: key(99),
        leaf: None,
        now_ms: 30_000,
        ceiling: "internal",
    };
    let allow = |_: &Key, tier: &str| tier == "internal";
    let words = frame(0)?;
    let clear = doc.send(live, &admin, &words, None, allow)?;
    assert!(clear.audit(false).is_ok());
    assert!(clear.audit(true).is_err());

    let scheme = Scheme {
        name: encryption::DATASCHEME.into(),
        version: encryption::SCHEME_V1,
    };
    let mut policy = Event {
        id: Hash::from_bytes([0; 32]),
        author: key(1),
        group: Some(g),
        after: vec![g],
        at: Some(31),
        body: GroupBody::Policy(Policy {
            scheme: Some(scheme),
            ..Policy::default()
        }),
    };
    policy.id = Hash::digest(serde_json::to_vec(&policy)?);
    let bytes = event::encode(&policy)?;
    let ext = ChainExt {
        kind: event::TAG.into(),
        group: Some(g),
        after: vec![g],
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    // An outsider with a matching body and no admin signature cannot
    // impose a policy or stall access by sending a header alone.
    let other = p2panda_core::SigningKey::from_bytes(&[99; 32]);
    let lie = chain::sign(&other, 0, None, Some(&bytes), ext.clone())?;
    a.ingest(&lie.bytes, 0)?;
    a.ingest_with_body(&lie.bytes, Some(&bytes), 0)?;
    b.ingest(&lie.bytes, 0)?;
    assert_eq!(a.membership_history(&g)?.context("admin")?.len(), 1);
    assert_eq!(a.membership_history(&g)?, b.membership_history(&g)?);
    let account = p2panda_core::SigningKey::from_bytes(&[1; 32]);
    let signed = chain::sign(&account, 1, Some(g), Some(&bytes), ext)?;
    for store in [&mut a, &mut b] {
        store.ingest(&signed.bytes, 0)?;
        assert!(store.membership_history(&g)?.is_none());
        store.ingest_with_body(&signed.bytes, Some(&bytes), 0)?;
    }
    assert_eq!(a.membership_history(&g)?, b.membership_history(&g)?);
    let change = AccessChange {
        at_ms: 31_000,
        expected_head: Some(tip(&log, &opening)?),
        ..base
    };
    let mut doc = SignedGroup::new(&a, &mut log, &d, g)?;
    assert!(doc.membership(lie.id, change).is_err());
    let opted = doc.membership(signed.id, change)?;
    let new_hints = directory(&opening, &d.origin, &opted)?;
    let current = Live {
        directory: &new_hints,
        now_ms: 31_000,
        ..live
    };
    assert!(doc.send(current, &admin, &words, None, allow).is_err());
    let mut keys = devices(&doc.audience(&opening, key(1), check(31), allow)?, &[1, 3])?;
    let [writer, reader] = keys.as_mut_slice() else {
        anyhow::bail!("devices")
    };
    assert!(doc.join(live, Some(writer), allow).is_err());
    let packet = doc.send(current, &admin, &words, Some(writer), allow)?;
    assert_eq!(packet.audit(true)?.1.authority, opted);
    let viewer = Live {
        actor: key(3),
        ..current
    };
    assert!(doc.receive(viewer, &clear, Some(reader), allow).is_err());
    assert_eq!(
        doc.receive(viewer, &packet, Some(reader), allow)?.frame,
        words
    );
    Ok(())
}

use id_core::hex::hex_encode;
use id_events::groups::{MemberOp, RemoveMode};
use id_store::collab_graph::DocumentLog;
use serde_json::json;

use super::super::tests::{check, group, key, projection, root, setup, signer};
use super::*;

mod history;
mod signed;

fn fixture() -> Result<(GroupAuthority, Session, tempfile::TempDir)> {
    let (gate, mut session) = setup()?;
    session.initial_head.clone_from(&gate.descriptor.origin);
    let dir = tempfile::tempdir()?;
    let log = DocumentLog::open(dir.path().join("group.redb"))?;
    let pm = json!({"type":"doc","content":[{"type":"paragraph"}]});
    assert!(log.create(&gate.descriptor, &pm).is_err());
    Ok((gate, session, dir))
}

fn frame(base: u64) -> Result<Vec<u8>> {
    let step = json!({"stepType":"replace","from":1,"to":1,
        "slice":{"content":[{"type":"text","text":"private document words"}]}});
    Ok(rmp_serde::to_vec_named(&(1_u8, base, vec![step], 7_u64))?)
}

fn devices(view: &GroupView, actors: &[u8]) -> Result<Vec<Cipher>> {
    let mut keys = Vec::new();
    let mut bundles = Vec::new();
    for actor in actors {
        let device = p2panda_core::SigningKey::from_bytes(&[*actor; 32]).verifying_key();
        let (_, state) = encryption::scheme::enroll_device()?;
        bundles.push((device, encryption::key_bundle(&state)?));
        keys.push((device, state));
    }
    let registry = encryption::registry(&bundles)?;
    let mut sessions = Vec::new();
    for (device, state) in keys {
        sessions.push(Cipher::init(device, state, registry.clone(), &view.policy)?);
    }
    let (creator, rest) = sessions.split_first_mut().context("creator")?;
    let create = creator.create(view, &DeviceSets::new(), &Default::default())?;
    for other in rest {
        other.process(&create)?;
    }
    Ok(sessions)
}

#[test]
fn private_bodies_cross_an_opaque_relay_and_rekey_on_removal() -> Result<()> {
    let (mut gate, session, dir) = fixture()?;
    let auth = gate.descriptor.owner.id.clone();
    let old = projection(&[])?;
    let scope = gate.delivery(&old, &session, &auth, 30, |_, tier| tier == "private")?;
    assert!(scope.encrypted());
    assert!(!scope.audience().members.contains_key(&key(4)));
    let mut sessions = devices(scope.audience(), &[1, 2, 3])?;
    let [writer, member, reader] = sessions.as_mut_slice() else {
        anyhow::bail!("devices")
    };
    let first = scope.sign(&signer(1), Position::default(), &frame(0)?)?;
    assert!(scope.protect(&first, &signer(1), None).is_err());
    assert!(scope.protect(&first, &signer(2), Some(writer)).is_err());
    assert!(scope.join(&key(1), Some(member)).is_err());
    let packet = scope.protect(&first, &signer(1), Some(writer))?;
    let bytes = packet.encode()?;
    let words = b"private document words";
    assert!(first.frame.windows(words.len()).any(|w| w == words));
    assert!(!bytes.windows(words.len()).any(|w| w == words));
    let relay = dir.path().join("opaque");
    std::fs::write(&relay, &bytes)?;
    let mut stored = Packet::decode(&std::fs::read(relay)?, true)?;
    assert_eq!(stored.audit(true)?.1.author, hex_encode(&key(1)));
    assert_eq!(
        scope.open(&stored, Position::default(), &key(2), Some(member))?,
        first
    );
    assert_eq!(
        scope.open(&stored, Position::default(), &key(3), Some(reader))?,
        first
    );
    let batch = first.decode()?.0;
    assert_eq!(&batch, stored.audit(true)?.1);

    stored.opening.initial_version += 1;
    assert!(stored.audit(true).is_err());
    stored.opening.initial_version -= 1;
    stored.batch.sequence += 1;
    assert!(stored.audit(true).is_err());
    stored.batch.sequence -= 1;
    let mut tampered = bytes.clone();
    tampered.push(0);
    assert!(Packet::decode(&tampered, true).is_err());
    let Body::Encrypted { signature, .. } = &mut stored.body else {
        anyhow::bail!("unprotected")
    };
    signature[0] ^= 1;
    assert!(stored.audit(true).is_err());
    stored.body = Body::Clear(first.frame.clone());
    assert!(stored.audit(false).is_err());

    let new = projection(&[MemberOp::Remove {
        member: key(2),
        mode: RemoveMode::Revoke,
    }])?;
    assert!(
        gate.delivery(&new, &session, &auth, 31, |_, _| true)
            .is_err()
    );
    gate.membership(&new);
    let auth2 = format!("content/raw-blake3-256.{}", "ab".repeat(32));
    let scope = gate.delivery(&new, &session, &auth2, 31, |_, _| true)?;
    let position = Position {
        session: Some(&batch),
        author: Some(&batch),
    };
    assert!(scope.sign(&signer(2), position, &frame(1)?).is_err());
    assert!(scope.sign(&signer(1), position, &frame(0)?).is_err());
    let second = scope.sign(&signer(1), position, &frame(1)?)?;
    assert!(scope.protect(&second, &signer(1), Some(writer)).is_err());
    let epoch = writer.epoch();
    for change in writer.remove(
        scope.audience(),
        &DeviceSets::new(),
        key(2),
        &Default::default(),
    )? {
        reader.process(&change)?;
        member.process(&change)?;
    }
    assert_ne!(epoch, writer.epoch());
    assert_eq!(writer.epoch(), reader.epoch());
    let next = scope.protect(&second, &signer(1), Some(writer))?;
    assert_eq!(
        next.audit_at(true, position)?.1.previous_batch.as_ref(),
        Some(&batch.operation)
    );
    assert!(next.audit_at(true, Position::default()).is_err());
    assert!(
        Packet::decode(&bytes, true)?
            .audit_at(true, position)
            .is_err()
    );
    assert!(
        scope
            .open(&next, Position::default(), &key(3), Some(reader))
            .is_err()
    );
    assert!(scope.open(&next, position, &key(2), Some(member)).is_err());
    assert_eq!(scope.open(&next, position, &key(3), Some(reader))?, second);
    // Even delivering the raw ciphertext outside the gate releases no PM bytes.
    let Body::Encrypted { messages, .. } = next.body else {
        anyhow::bail!("unprotected")
    };
    let held = member.process(messages.last().context("application")?)?;
    assert!(matches!(held.as_slice(), [Received::Withheld(_)]));
    Ok(())
}

#[test]
fn guest_keys_are_read_only_and_expiry_requires_rotation() -> Result<()> {
    let (mut gate, opening, _dir) = fixture()?;
    let groups = projection(&[])?;
    let auth = gate.descriptor.owner.id.clone();
    let grant = root()?.sign("admin", &signer(1))?;
    gate.admit(&grant, check(30))?;
    let cleared = |k: &Key, _: &str| *k != key(3);
    let scope = gate.delivery(&groups, &opening, &auth, 30, cleared)?;
    assert_eq!(scope.audience().members.get(&key(6)), Some(&Role::Read));
    assert!(!scope.audience().members.contains_key(&key(3)));
    let mut sessions = devices(scope.audience(), &[1, 2, 6])?;
    let [writer, _, guest] = sessions.as_mut_slice() else {
        anyhow::bail!("devices")
    };
    let first = scope.sign(&signer(1), Position::default(), &frame(0)?)?;
    assert!(
        scope
            .sign(&signer(6), Position::default(), &frame(0)?)
            .is_err()
    );
    let packet = scope.protect(&first, &signer(1), Some(writer))?;
    assert_eq!(
        scope.open(&packet, Position::default(), &key(6), Some(guest))?,
        first
    );
    let expired = gate.delivery(&groups, &opening, &auth, 90, cleared)?;
    assert!(!expired.audience().members.contains_key(&key(6)));
    assert!(expired.join(&key(6), Some(guest)).is_err());
    assert!(expired.protect(&first, &signer(1), Some(writer)).is_err());
    Ok(())
}

#[test]
fn internal_delivery_requires_encryption_only_on_signed_opt_in() -> Result<()> {
    let (template, mut opening) = setup()?;
    let mut d = template.descriptor;
    d.classification = "internal".into();
    opening.doc = d.id()?;
    opening.initial_head.clone_from(&d.origin);
    let auth = d.owner.id.clone();
    let mut gate = GroupAuthority::new(&d, group())?;
    let groups = projection(&[])?;
    gate.membership(&groups);
    let public = gate.delivery(&groups, &opening, &auth, 30, |_, _| true)?;
    assert!(!public.encrypted());
    let dir = tempfile::tempdir()?;
    let log = DocumentLog::open(dir.path().join("group.redb"))?;
    log.create(&d, &json!({"type":"doc","content":[{"type":"paragraph"}]}))?;
    let writer = p2panda_core::SigningKey::from_bytes(&[1; 32]);
    let first = log.sign(&opening, &writer, &auth, &frame(0)?)?;
    assert_eq!(
        public.sign(&signer(1), Position::default(), &frame(0)?)?,
        first
    );
    let packet = public.protect(&first, &signer(1), None)?;
    assert_eq!(
        public.open(&packet, Position::default(), &key(2), None)?,
        first
    );
    let policy = Some(Scheme {
        name: encryption::DATASCHEME.into(),
        version: 1,
    });
    let unencrypted = groups;
    let groups = super::super::tests::projection_with(&[], policy)?;
    assert!(
        gate.delivery(&groups, &opening, &auth, 31, |_, _| true)
            .is_err()
    );
    gate.membership(&groups);
    assert!(
        gate.delivery(&unencrypted, &opening, &auth, 31, |_, _| true)
            .is_err()
    );
    let private = gate.delivery(&groups, &opening, &auth, 31, |_, _| true)?;
    assert!(private.encrypted());
    assert!(private.protect(&first, &signer(1), None).is_err());
    assert!(packet.audit(true).is_err());
    let invalid = Some(Scheme {
        name: encryption::DATASCHEME.into(),
        version: 999,
    });
    let groups = super::super::tests::projection_with(&[], invalid)?;
    gate.membership(&groups);
    assert!(
        gate.delivery(&groups, &opening, &auth, 31, |_, _| true)
            .is_err()
    );
    Ok(())
}

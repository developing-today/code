//! Private host admission and cold CLI reads for #32950.
use anyhow::{Context as _, Result, bail, ensure};
use id_store::collab_graph::{
    Descriptor, DocumentLog, Session, Snapshot, snapshot_bytes, witness::NoteWitness,
};
use p2panda_core::SigningKey;
use redb::{Database, TableDefinition};
use serde_json::{Value, json};

fn graph(x: &str) -> String {
    format!("content/raw-blake3-256.{}", x.repeat(64))
}

fn template() -> Result<Descriptor> {
    Descriptor::new(
        &"0".repeat(64),
        "namespace",
        &graph("d"),
        "rich",
        &graph("e"),
        "private",
    )
}

fn allow(_: &Descriptor, _: &Snapshot, _: &[u8]) -> Result<()> {
    Ok(())
}

fn deny(_: &Descriptor, _: &Snapshot, _: &[u8]) -> Result<()> {
    bail!("authority withdrawn")
}

#[test]
fn signed_frontier_requires_the_authorized_fold_and_survives_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.redb");
    let log = DocumentLog::open(&path)?;
    let key = SigningKey::from_bytes(&[9; 32]);
    let owner = *key.verifying_key().as_bytes();
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../web/src/test-fixtures/prosemirror-step-corpus.json"
    ))?;
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../web/src/test-fixtures/collab-graph-v1.json"
    ))?;
    let base = &corpus["cases"][0]["base"];
    let case = &vectors["cases"][0];
    let folded = case["expected"]["pmJson"]
        .as_str()
        .context("missing editor output")?;
    let expected: Value = serde_json::from_str(folded)?;
    let (d, creation) = NoteWitness::create(&key, &template()?, base, [1; 32])?;
    let doc = d.id()?;
    assert_eq!(creation.author()?, owner);
    assert_eq!(creation.head(), d.origin);
    assert!(
        log.save_verified(&d, &[], None, base, &creation, owner, deny)
            .is_err()
    );
    assert!(log.descriptor(&doc, "private").is_err());
    log.save_verified(&d, &[], None, base, &creation, owner, allow)?;
    let session = Session {
        doc: doc.clone(),
        session: "fixture".into(),
        host: hex::encode(owner),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    let frame = hex::decode(case["frameHex"].as_str().context("missing fixture frame")?)?;
    let signed = log.sign(&session, &key, &graph("c"), &frame)?;
    let batch = log.accept(
        &session,
        &signed,
        |b| b.author == hex::encode(owner) && b.authority == graph("c"),
        |steps| {
            ensure!(
                steps
                    == corpus["cases"][0]["steps"]
                        .as_array()
                        .context("steps")?
                        .as_slice()
            );
            Ok(())
        },
    )?;
    let parents = vec![d.origin.clone()];
    let sign = |value: &Value| {
        NoteWitness::revise(&key, &d, parents.clone(), Some(batch.through()), value)
    };
    let compare = |_: &Descriptor, s: &Snapshot, bytes: &[u8]| {
        ensure!(
            s.through == Some(batch.through()) && bytes == folded.as_bytes(),
            "PM mismatch"
        );
        Ok(())
    };
    // Even the right owner signing a real accepted frontier cannot replace
    // the host's authorized fold with different, syntactically valid PM.
    let wrong = sign(base)?;
    assert!(
        log.save_verified(
            &d,
            &parents,
            Some(batch.through()),
            base,
            &wrong,
            owner,
            compare,
        )
        .is_err()
    );
    assert_eq!(log.latest(&doc, "private")?.0.head, d.origin);
    let good = sign(&expected)?;
    assert!(good.validate(&d, &expected, &parents, None, owner).is_err());
    let checkpoint = log.save_verified(
        &d,
        &parents,
        Some(batch.through()),
        &expected,
        &good,
        owner,
        compare,
    )?;
    assert!(
        log.save_verified(
            &d,
            &parents,
            Some(batch.through()),
            &expected,
            &good,
            owner,
            deny,
        )
        .is_err()
    );
    drop(log);

    let log = DocumentLog::open_existing(&path)?;
    let (saved, bytes) = log.verified_snapshot(&doc, None, owner, "private")?;
    assert_eq!(saved, checkpoint);
    assert_eq!(bytes, folded.as_bytes());
    assert!(log.verified_snapshot(&doc, None, owner, "public").is_err());
    assert!(
        log.verified_snapshot(&doc, None, [4; 32], "private")
            .is_err()
    );
    assert_eq!(
        log.verified_snapshot(&doc, Some(&d.origin), owner, "private")?
            .1,
        snapshot_bytes(base)?
    );
    // A raw import may contain an authentic but ungranted author's steps.
    // Even a fresh owner signature over their result cannot authorize them.
    let other = Session {
        session: "foreign".into(),
        ..session
    };
    let alien = SigningKey::from_bytes(&[8; 32]);
    let foreign = log.sign(&other, &alien, &graph("a"), &frame)?;
    let foreign = log.accept(&other, &foreign, |_| true, |_| Ok(()))?;
    let seal = NoteWitness::revise(
        &key,
        &d,
        parents.clone(),
        Some(foreign.through()),
        &expected,
    )?;
    assert!(
        log.save_verified(
            &d,
            &parents,
            Some(foreign.through()),
            &expected,
            &seal,
            owner,
            allow,
        )
        .is_err()
    );
    // Importing a raw projection with a genuine signature for different
    // parents and frontier must not affect an exact authorized pin.
    log.checkpoint(&doc, &wrong.head(), &[checkpoint.head.clone()], None, base)?;
    assert!(log.attest(&doc, &wrong, owner, allow).is_err());
    assert!(log.verified_snapshot(&doc, None, owner, "private").is_err());
    assert_eq!(
        log.verified_snapshot(&doc, Some(&good.head()), owner, "private")?
            .0,
        saved
    );
    Ok(())
}

#[test]
fn origin_identity_policy_and_exact_parent_order_are_signed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let log = DocumentLog::open(dir.path().join("notes.redb"))?;
    let signer = SigningKey::from_bytes(&[7; 32]);
    let owner = *signer.verifying_key().as_bytes();
    let pm = json!({"type":"doc"});
    let (d, w) = NoteWitness::create(&signer, &template()?, &pm, [2; 32])?;
    let (other, _) = NoteWitness::create(&signer, &template()?, &pm, [3; 32])?;
    assert_ne!(d.id()?, other.id()?);
    assert!(w.validate(&other, &pm, &[], None, owner).is_err());
    let mut restamped = d.clone();
    restamped.classification = "public".into();
    assert!(w.validate(&restamped, &pm, &[], None, owner).is_err());
    let mut moved = d.clone();
    moved.owner.id = graph("f");
    assert!(w.validate(&moved, &pm, &[], None, owner).is_err());
    let mut tampered = serde_json::to_value(&w)?;
    tampered["header"][0] = json!(0);
    assert!(
        serde_json::from_value::<NoteWitness>(tampered)?
            .author()
            .is_err()
    );
    let doc = d.id()?;
    assert!(log.has_note_witness(&doc, "private").is_err());
    log.create(&d, &pm)?;
    assert!(!log.has_note_witness(&doc, "private")?);
    assert!(log.has_note_witness(&doc, "public").is_err());
    assert!(log.verified_snapshot(&doc, None, owner, "private").is_err());
    assert!(log.attest(&doc, &w, owner, deny).is_err());
    let parents = vec![d.origin.clone()];
    let left = NoteWitness::revise(&signer, &d, parents.clone(), None, &pm)?;
    assert!(
        log.save_verified(&d, &parents, None, &pm, &left, owner, allow)
            .is_err()
    );
    assert!(!log.has_note_witness(&doc, "private")?);
    log.attest(&doc, &w, owner, allow)?;
    assert!(log.has_note_witness(&doc, "private")?);
    assert!(log.has_note_witness(&doc, "public").is_err());
    assert!(log.attest(&doc, &w, owner, deny).is_err());
    let stranger = SigningKey::from_bytes(&[8; 32]);
    let foreign = NoteWitness::revise(&stranger, &d, parents.clone(), None, &pm)?;
    assert!(
        log.save_verified(&d, &parents, None, &pm, &foreign, owner, allow)
            .is_err()
    );
    assert!(
        log.save_verified(
            &d,
            &parents,
            None,
            &pm,
            &foreign,
            *stranger.verifying_key().as_bytes(),
            allow,
        )
        .is_err()
    );
    log.save_verified(&d, &parents, None, &pm, &left, owner, allow)?;
    let change = json!({"type":"doc","content":[{"type":"paragraph"}]});
    let right = NoteWitness::revise(&signer, &d, parents.clone(), None, &change)?;
    log.save_verified(&d, &parents, None, &change, &right, owner, allow)?;
    assert!(log.verified_snapshot(&doc, None, owner, "private").is_err());
    assert!(log.has_note_witness(&doc, "private")?);
    let both = vec![left.head(), right.head()];
    let joined = NoteWitness::revise(&signer, &d, both.clone(), None, &change)?;
    assert!(
        joined
            .validate(&d, &change, &[right.head(), left.head()], None, owner)
            .is_err()
    );
    assert!(joined.validate(&d, &pm, &both, None, owner).is_err());
    log.save_verified(&d, &both, None, &change, &joined, owner, allow)?;
    assert_eq!(
        log.verified_snapshot(&doc, None, owner, "private")?.0.head,
        joined.head()
    );
    Ok(())
}

#[test]
fn restored_collection_rejects_replaced_ancestry_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("restore.redb");
    let log = DocumentLog::open(&path)?;
    let signer = SigningKey::from_bytes(&[4; 32]);
    let owner = *signer.verifying_key().as_bytes();
    let pm = json!({"type":"doc"});
    let (d, w) = NoteWitness::create(&signer, &template()?, &pm, [9; 32])?;
    log.save_verified(&d, &[], None, &pm, &w, owner, allow)?;
    let parents = vec![w.head()];
    let next = NoteWitness::revise(&signer, &d, parents.clone(), None, &pm)?;
    log.save_verified(&d, &parents, None, &pm, &next, owner, allow)?;
    drop(log);
    let doc = d.id()?;
    let slot = format!("{doc}/admitted/{}", d.origin);
    {
        let records: TableDefinition<'static, &'static str, &'static [u8]> =
            TableDefinition::new("collab_records_v1");
        let db = Database::open(&path)?;
        let tx = db.begin_write()?;
        tx.open_table(records)?
            .insert(slot.as_str(), serde_json::to_vec(&next)?.as_slice())?;
        tx.commit()?;
    }
    let log = DocumentLog::open_existing(&path)?;
    assert!(log.verified_snapshot(&doc, None, owner, "private").is_err());
    assert!(log.has_note_witness(&doc, "private").is_err());
    drop(log);
    {
        let records: TableDefinition<'static, &'static str, &'static [u8]> =
            TableDefinition::new("collab_records_v1");
        let db = Database::open(&path)?;
        let tx = db.begin_write()?;
        tx.open_table(records)?.remove(slot.as_str())?;
        tx.commit()?;
    }
    let log = DocumentLog::open_existing(&path)?;
    assert!(log.has_note_witness(&doc, "private").is_err());
    Ok(())
}

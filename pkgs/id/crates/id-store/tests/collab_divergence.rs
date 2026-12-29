//! Signed graph forks under one namespace owner's private policy (#32509).
use anyhow::{Context as _, Result, ensure};
use id_core::id_shape::{ContentId, HashProfile};
use id_store::collab_graph::witness::{
    divergence::Divergence,
    merge::{Choice, MergeAuthority, MergeReceipt, Resolution, ReviewedMerge},
};
use id_store::collab_graph::{
    Descriptor, DocumentLog, Session, Snapshot, Through, witness::NoteWitness,
};
use id_store::collab_graph::{MergeChange, SessionClose};
use id_store::talk_page::{ChangeKind, EntryRef, verify_chain_to_head};
use p2panda_core::SigningKey;
use redb::{Database, ReadableTable as _, TableDefinition};
use serde_json::{Value, json};

const RECORDS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_records_v1");

fn graph(c: &str) -> String {
    format!("content/raw-blake3-256.{}", c.repeat(64))
}

fn pm(text: &str) -> Value {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
}

struct Fixture {
    log: DocumentLog,
    key: SigningKey,
    genesis: NoteWitness,
    owner: [u8; 32],
    doc: String,
    d: Descriptor,
}

impl Fixture {
    fn new(path: &std::path::Path) -> Result<Self> {
        Self::with_text(path, "abc")
    }

    fn with_text(path: &std::path::Path, text: &str) -> Result<Self> {
        Self::with_namespace(path, text, &graph("d"))
    }

    fn with_namespace(path: &std::path::Path, text: &str, namespace: &str) -> Result<Self> {
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[9; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64),
            "namespace",
            namespace,
            "rich",
            &graph("e"),
            "private",
        )?;
        let (d, w) = NoteWitness::create(&key, &template, &pm(text), [1; 32])?;
        log.save_verified(&d, &[], None, &pm(text), &w, owner, |_, _, _| Ok(()))?;
        Ok(Self {
            log,
            key,
            genesis: w,
            owner,
            doc: d.id()?,
            d,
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

    fn seal(&self, parents: &[String], through: Option<Through>, text: &str) -> Result<Snapshot> {
        let w = NoteWitness::revise(
            &self.key,
            &self.d,
            parents.to_vec(),
            through.clone(),
            &pm(text),
        )?;
        self.log.save_verified(
            &self.d,
            parents,
            through,
            &pm(text),
            &w,
            self.owner,
            |_, _, _| Ok(()),
        )
    }

    fn insert(
        &self,
        session: &Session,
        parent: &str,
        base: u64,
        pos: usize,
        ch: &str,
        expected: &str,
    ) -> Result<(Snapshot, Vec<u8>)> {
        let step = json!({"stepType":"replace","from":pos,"to":pos,
            "slice":{"content":[{"type":"text","text":ch}]}});
        let frame = rmp_serde::to_vec(&(1_u8, base, [step.clone()], 7_u8))?;
        let signed = self.log.sign(session, &self.key, &graph("c"), &frame)?;
        let batch = self.log.accept(
            session,
            &signed,
            |b| b.authority == graph("c"),
            |steps| {
                ensure!(steps == [step], "step mismatch");
                Ok(())
            },
        )?;
        Ok((
            self.seal(&[parent.into()], Some(batch.through()), expected)?,
            frame,
        ))
    }
}

#[test]
fn cold_projection_replays_only_the_suffix_after_the_closest_signed_checkpoint() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fork.redb");
    let f = Fixture::new(&path)?;
    let open = f.session("original", &f.d.origin);
    let (base, _) = f.insert(&open, &f.d.origin, 0, 1, "X", "Xabc")?;
    let (first, frame) = f.insert(&open, &base.head, 1, 3, "L", "XaLbc")?;
    let reset = f.session("restart", &first.head);
    let (left, plus) = f.insert(&reset, &first.head, 0, 4, "+", "XaL+bc")?;
    let offline = f.session("offline", &base.head);
    let (right, tail) = f.insert(&offline, &base.head, 0, 5, "R", "XabcR")?;
    let Fixture {
        log, owner, doc, ..
    } = f;
    drop(log);
    let log = DocumentLog::open_existing(&path)?;
    assert!(log.latest(&doc, "private").is_err());
    let parents = [left.head.as_str(), right.head.as_str()];
    let proposal = log.verified_divergence(&doc, parents, owner, "private", &graph("e"), |b| {
        b.authority == graph("c")
    })?;
    assert_eq!(proposal.base.head, base.head);
    assert_eq!(proposal.base.pm, pm("Xabc"));
    assert_eq!(proposal.left.tip.pm, pm("XaL+bc"));
    assert_eq!(proposal.right.tip.pm, pm("XabcR"));
    assert_eq!(proposal.left.batches.len(), 2);
    assert_eq!(proposal.left.batches[0].base_version, 1);
    assert_eq!(proposal.left.batches[0].frame, frame);
    assert_eq!(proposal.left.batches[1].base_version, 0);
    assert_eq!(proposal.left.batches[1].frame, plus);
    assert_eq!(proposal.right.batches.len(), 1);
    assert_eq!(proposal.right.batches[0].frame, tail);
    assert_eq!(
        proposal.right.batches[0].operation,
        right.through.as_ref().context("tip")?.operation
    );
    let wire = serde_json::to_value(&proposal)?;
    assert_eq!(wire["left"]["head"], left.head);
    assert_eq!(wire["left"]["batches"][0]["baseVersion"], 1);
    assert_eq!(wire["right"]["batches"][0]["frame"], json!(tail));
    if let Some(file) = std::env::var_os("ID_GRAPH_DIVERGENCE_WRITE") {
        serde_json::to_writer(std::fs::File::create_new(file)?, &proposal)?;
    }

    let check = |pins, key, ceiling: &str, build: &str| {
        log.verified_divergence(&doc, pins, key, ceiling, build, |_| true)
    };
    let reversed = check([parents[1], parents[0]], owner, "private", &graph("e"))?;
    assert_eq!(reversed.left.tip.head, right.head);
    assert_eq!(reversed.right.tip.head, left.head);
    assert!(check(parents, [7; 32], "private", &graph("e")).is_err());
    assert!(check(parents, owner, "public", &graph("e")).is_err());
    assert!(check(parents, owner, "private", &graph("f")).is_err());
    assert!(check([parents[0], &base.head], owner, "private", &graph("e")).is_err());
    assert!(check([parents[1]; 2], owner, "private", &graph("e")).is_err());
    assert!(
        log.verified_divergence(&doc, parents, owner, "private", &graph("e"), |b| b.session
            != "original"
            || b.sequence != 0)
            .is_err()
    );
    assert!(log.latest(&doc, "private").is_err());
    drop(log);

    // Mutate the original operation before the chosen base. Authenticating
    // only the projected suffix would mistake this for a healthy history.
    let db = Database::open(&path)?;
    let tx = db.begin_write()?;
    {
        let position = format!("{doc}/session/{}/0", blake3::hash(open.session.as_bytes()));
        let mut rows = tx.open_table(RECORDS)?;
        let mut bytes = rows
            .get(position.as_str())?
            .context("base op")?
            .value()
            .to_vec();
        *bytes.last_mut().context("frame")? ^= 1;
        rows.insert(position.as_str(), bytes.as_slice())?;
    }
    tx.commit()?;
    drop(db);
    let cold = DocumentLog::open_existing(&path)?;
    assert!(
        cold.verified_divergence(&doc, parents, owner, "private", &graph("e"), |_| true)
            .is_err()
    );
    Ok(())
}

#[test]
fn missing_steps_duplicate_operations_and_criss_cross_bases_refuse_review() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let f = Fixture::new(&dir.path().join("cross.redb"))?;
    let opening = f.session("a", &f.d.origin);
    let (a, _) = f.insert(&opening, &f.d.origin, 0, 1, "A", "Aabc")?;
    let b = f.seal(&a.parents, None, "Babc")?;
    let repeated = f.seal(&a.parents, a.through.clone(), "Cabc")?;
    let ab = f.seal(&[a.head.clone(), b.head.clone()], None, "ABabc")?;
    let ba = f.seal(&[b.head.clone(), a.head.clone()], None, "BAabc")?;
    let refuse = |left: &Snapshot, right: &Snapshot| -> Result<String> {
        match f.log.verified_divergence(
            &f.doc,
            [&left.head, &right.head],
            f.owner,
            "private",
            &graph("e"),
            |_| true,
        ) {
            Err(error) => Ok(error.to_string()),
            Ok(_) => anyhow::bail!("expected verified_divergence to refuse review"),
        }
    };
    assert!(refuse(&a, &b)?.contains("missing signed step history"));
    assert!(refuse(&a, &repeated)?.contains("repeated branch operation"));
    assert!(refuse(&ab, &ba)?.contains("one closest common checkpoint"));
    let raw = f
        .log
        .checkpoint(&f.doc, &"b".repeat(64), &a.parents, None, &pm("raw"))?;
    assert!(refuse(&a, &raw)?.contains("no verified note witness"));
    Ok(())
}

fn color_fork(path: &std::path::Path, offline: bool) -> Result<(Fixture, [String; 2])> {
    color_fork_at(path, offline, &graph("d"))
}

fn color_fork_at(
    path: &std::path::Path,
    offline: bool,
    namespace: &str,
) -> Result<(Fixture, [String; 2])> {
    let mut f = Fixture::with_namespace(path, "a brown cat", namespace)?;
    let peer_path = path.with_extension("peer.redb");
    let peer = if offline {
        let log = DocumentLog::open(&peer_path)?;
        log.save_verified(
            &f.d,
            &[],
            None,
            &pm("a brown cat"),
            &f.genesis,
            f.owner,
            |_, _, _| Ok(()),
        )?;
        Some(Fixture {
            log,
            key: SigningKey::from_bytes(&[9; 32]),
            genesis: f.genesis.clone(),
            owner: f.owner,
            doc: f.doc.clone(),
            d: f.d.clone(),
        })
    } else {
        None
    };
    let replace = |from: usize, to: usize, text: &str| {
        json!({
            "stepType":"replace","from":from,"to":to,"slice":{"content":[{"type":"text","text":text}]}
        })
    };
    let side = |f: &Fixture, name: &str, steps: Vec<Value>, text: &str| -> Result<String> {
        let session = f.session(if offline { "disconnected" } else { name }, &f.d.origin);
        let frame = rmp_serde::to_vec(&(1_u8, 0_u8, &steps, 7_u8))?;
        let signed = f.log.sign(&session, &f.key, &graph("c"), &frame)?;
        let b = f.log.accept(
            &session,
            &signed,
            |_| true,
            |decoded| {
                ensure!(decoded == steps, "color steps");
                Ok(())
            },
        )?;
        Ok(f.seal(&[f.d.origin.clone()], Some(b.through()), text)?.head)
    };
    let left = side(&f, "blue", vec![replace(3, 8, "blue")], "a blue cat")?;
    let right = side(
        peer.as_ref().unwrap_or(&f),
        "green",
        vec![replace(3, 8, "green"), replace(12, 12, "!")],
        "a green cat!",
    )?;
    let parents = [left, right];
    if let Some(peer) = peer {
        offline_review(&f, &peer, &parents)?;
        drop(peer);
        drop(f.log);
        f.log = DocumentLog::open_existing(path)?;
        let remote = DocumentLog::open_existing(&peer_path)?;
        for log in [&f.log, &remote] {
            assert!(log.latest(&f.doc, "private").is_err());
            for id in &parents {
                let read = log.verified_snapshot(&f.doc, Some(id), f.owner, "private")?;
                assert_eq!(&read.0.head, id);
            }
        }
        println!("PASS bidirectional proof exchange, explicit collision and two cold signed tips");
    }
    Ok((f, parents))
}

fn expected(base: &str) -> ReviewedMerge {
    ReviewedMerge {
        receipt: MergeReceipt {
            base: base.into(),
            objects: [graph("1"), graph("2"), graph("3")],
            resolutions: vec![Resolution {
                conflict: graph("4"),
                choice: Choice::Left,
            }],
            proof: graph("5"),
            target: graph("6"),
            catalog: graph("7"),
        },
        pm: pm("a blue cat!"),
    }
}

// The optional Fleet run sends only synthetic projections and public
// receipts across the browser boundary. Never serialize a signing key.
fn browser(projection: &Divergence) -> Result<String> {
    browser_at(projection, None)
}

fn browser_at(projection: &Divergence, catalog: Option<&std::path::Path>) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("projection.json");
    let output = dir.path().join("decision.json");
    std::fs::write(&input, serde_json::to_vec(projection)?)?;
    let mut command = std::process::Command::new("node");
    if let Some(db) = catalog {
        command.env("ID_GRAPH_DOCUMENT_CATALOG", db);
    }
    let status = command
        .current_dir("../../../id-explorer")
        .arg("test/fork-view-browser.mjs")
        .env("ID_GRAPH_DOCUMENT_FORK", "1")
        .env("ID_GRAPH_DOCUMENT_INPUT", input)
        .env("ID_GRAPH_DOCUMENT_OUTPUT", &output)
        .status()?;
    ensure!(status.success(), "browser merge failed");
    Ok(std::fs::read_to_string(output)?)
}

fn editor(projection: &Divergence, catalog: &str, evidence: &str) -> Result<ReviewedMerge> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("node")
        .arg("../../web/dist/graph-fork-replay.mjs")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(
        child.stdin.take().context("editor input")?,
        &json!({ "projection":projection, "catalog":catalog, "evidence":evidence }),
    )?;
    let result = child.wait_with_output()?;
    ensure!(result.status.success(), "editor rejected receipt");
    Ok(serde_json::from_slice(&result.stdout)?)
}

#[test]
fn resolved_color_preserves_punctuation_and_both_parents_through_cold_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("review.redb");
    let (f, parents) = color_fork(&path, true)?;
    let build = graph("e");
    let auth = MergeAuthority {
        owner: f.owner,
        ceiling: "private",
        build: &build,
    };
    let pins = [parents[0].as_str(), parents[1].as_str()];
    let fork = f
        .log
        .verified_divergence(&f.doc, pins, f.owner, "private", &build, |_| true)?;
    assert_eq!(fork.base.head, f.d.origin);
    let evidence = std::env::var_os("ID_GRAPH_FORK_REPLAY")
        .map(|_| browser(&fork))
        .transpose()?;
    let replay = |path: &Divergence, catalog: &str| -> Result<ReviewedMerge> {
        if let Some(json) = &evidence {
            return editor(path, catalog, json);
        }
        ensure!(
            catalog == graph("7") && path.base.head == f.d.origin,
            "unrecognized receipt"
        );
        Ok(expected(&path.base.head))
    };
    let review = if let Some(json) = &evidence {
        let value: Value = serde_json::from_str(json)?;
        replay(&fork, value["record"]["id"].as_str().context("receipt")?)?
    } else {
        expected(&fork.base.head)
    };
    assert_eq!(review.pm, pm("a blue cat!"));
    assert_eq!(review.receipt.resolutions.len(), 1);
    assert_eq!(review.receipt.resolutions[0].choice, Choice::Left);
    let signer = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
    let local = f.session("disconnected", &f.d.origin);
    let through = f.log.batches(&local, "private")?[0].0.through();
    let participants = [f.owner];
    let close = SessionClose {
        participants: &participants,
        opened_at: 1,
        closed_at: 2,
        ceiling: "private",
        expected_head: None,
        expected_through: Some(&through),
    };
    let first = f
        .log
        .close_session(&local, &signer, close, |_, _, _| true)?;
    let change = MergeChange {
        signer: &signer,
        merged_at: 3,
        expected_head: Some(first.entry.checkpoint()?),
    };
    let w = NoteWitness::merge(&f.key, &f.d, &parents, &review)?;
    assert!(
        w.validate(
            &f.d,
            &review.pm,
            &[parents[1].clone(), parents[0].clone()],
            None,
            f.owner
        )
        .is_err()
    );
    let mut tampered = serde_json::to_value(&w)?;
    tampered["merge"]["resolutions"][0]["choice"] = json!("right");
    let altered: NoteWitness = serde_json::from_value(tampered)?;
    assert!(
        altered
            .validate(&f.d, &review.pm, &parents, None, f.owner)
            .is_err()
    );
    assert!(
        f.log
            .save_verified(&f.d, &parents, None, &review.pm, &w, f.owner, |_, _, _| Ok(
                ()
            ))
            .is_err()
    );
    assert!(
        f.log
            .save_verified_merge(
                &f.d,
                &parents,
                &review.pm,
                &w,
                &auth,
                change,
                |_| false,
                replay
            )
            .is_err()
    );
    let foreign = ed25519_dalek::SigningKey::from_bytes(&[3; 32]);
    for invalid in [
        MergeChange {
            signer: &foreign,
            ..change
        },
        MergeChange {
            expected_head: None,
            ..change
        },
    ] {
        assert!(
            f.log
                .save_verified_merge(
                    &f.d,
                    &parents,
                    &review.pm,
                    &w,
                    &auth,
                    invalid,
                    |_| true,
                    replay
                )
                .is_err()
        );
        assert!(f.log.snapshot(&f.doc, &w.head(), "private").is_err());
        assert_eq!(
            f.log.document_changelog(&f.doc, "private")?,
            [first.entry.clone()]
        );
    }
    for incorrect in [false, true] {
        let mut wrong = review.clone();
        if incorrect {
            wrong.pm = pm("a blue cat");
        } else {
            wrong.receipt.proof = graph("f");
        }
        assert!(
            f.log
                .save_verified_merge(
                    &f.d,
                    &parents,
                    &review.pm,
                    &w,
                    &auth,
                    change,
                    |_| true,
                    |_, _| Ok(wrong)
                )
                .is_err()
        );
        assert!(f.log.latest(&f.doc, "private").is_err());
        assert!(f.log.snapshot(&f.doc, &w.head(), "private").is_err());
    }
    let save = || {
        f.log.save_verified_merge(
            &f.d,
            &parents,
            &review.pm,
            &w,
            &auth,
            change,
            |op| op.authority == graph("c"),
            replay,
        )
    };
    let saved = save()?;
    assert_eq!(saved.parents.as_slice(), &parents);
    assert_eq!(saved, save()?);
    assert_eq!(f.log.latest(&f.doc, "private")?.0, saved);
    assert!(
        f.log
            .save_verified_merge(
                &f.d,
                &parents,
                &review.pm,
                &w,
                &auth,
                change,
                |_| true,
                |_, _| anyhow::bail!("grant withdrawn")
            )
            .is_err()
    );
    let chain = f.log.document_changelog(&f.doc, "private")?;
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0], first.entry);
    let merge = chain[1].signed();
    assert_eq!(merge.kind(), ChangeKind::Merge);
    assert_eq!(merge.actor(), &f.owner);
    assert_eq!(merge.prev_hash(), Some(first.entry.entry_hash()?));
    assert_eq!(merge.authored_at(), 3);
    assert_eq!(merge.refs().len(), 7);
    let refs = [
        &saved.head,
        &parents[0],
        &parents[1],
        &review.receipt.base,
        &review.receipt.catalog,
        &review.receipt.proof,
        &review.receipt.target,
    ];
    for (entry, raw) in merge.refs().iter().zip(refs) {
        let value = raw.rsplit('.').next().context("reference")?;
        let digest: [u8; 32] = hex::decode(value)?.as_slice().try_into()?;
        assert_eq!(
            *entry,
            EntryRef::Content(ContentId::new(HashProfile::RawBlake3_256, digest))
        );
    }
    let later = f.session("after-merge", &saved.head);
    let last = f.log.close_session(
        &later,
        &signer,
        SessionClose {
            expected_head: Some(chain[1].checkpoint()?),
            expected_through: None,
            opened_at: 4,
            closed_at: 5,
            ..close
        },
        |_, _, _| true,
    )?;
    assert_eq!(saved, save()?);
    let next = f.seal(&[saved.head.clone()], None, "later")?;
    assert!(save().is_err());
    assert_eq!(f.log.latest(&f.doc, "private")?.0, next);
    drop(f.log);
    let cold = DocumentLog::open_existing(&path)?;
    let entries = cold.document_changelog(&f.doc, "private")?;
    assert_eq!(
        entries,
        [first.entry.clone(), chain[1].clone(), last.entry.clone()]
    );
    let object = hex::decode(f.doc.split_once('.').context("descriptor")?.1)?;
    verify_chain_to_head(&object, None, &entries, Some(last.entry.checkpoint()?))?;
    assert!(cold.document_changelog(&f.doc, "public").is_err());
    assert_eq!(
        cold.session_close(&local, "private")?
            .context("session")?
            .entry,
        first.entry
    );
    assert_eq!(
        cold.session_close(&later, "private")?
            .context("later")?
            .entry,
        last.entry
    );
    let lineage = cold.verified_history(&f.doc, f.owner, "private", &build, |_| true)?;
    assert_eq!(lineage.heads.iter().collect::<Vec<_>>(), [&next.head]);
    assert_eq!(
        lineage.revisions[&saved.head].merge,
        Some((review.receipt.clone(), chain[1].checkpoint()?))
    );
    let result = cold.verified_merge(&f.doc, &saved.head, &auth, |_| true, replay)?;
    assert_eq!(result, review);
    assert!(
        cold.verified_merge(&f.doc, &next.head, &auth, |_| true, replay)
            .is_err()
    );
    assert!(
        cold.verified_merge(&f.doc, &saved.head, &auth, |_| false, replay)
            .is_err()
    );
    assert_eq!(
        cold.verified_snapshot(&f.doc, Some(&saved.head), f.owner, "private")?
            .0,
        saved
    );
    // Detached readers must retain the intervening merge commitment and
    // use the explicitly authorized opening on each side of that join.
    use id_store::collab_graph::audit::{Pins, Recording};
    for (opening, count) in [(&local, 1), (&later, 0)] {
        let bundle = Recording::capture(&cold, opening, "private", Some(f.owner))?;
        let recording = Recording::decode(&bundle.encode()?)?;
        let (initial, bytes) =
            cold.verified_snapshot(&f.doc, Some(&opening.initial_head), f.owner, "private")?;
        let pins = Pins {
            opening,
            initial: &initial,
            head: last.entry.checkpoint()?,
            ceiling: "private",
        };
        assert_eq!(recording.bytes, bytes);
        assert_eq!(recording.verify(pins, |_| false)?.len(), count);
        assert!(
            recording
                .verify(
                    Pins {
                        head: first.entry.checkpoint()?,
                        ..pins
                    },
                    |_| false
                )
                .is_err()
        );
        let mut bad = recording.clone();
        bad.chain.remove(1);
        assert!(bad.verify(pins, |_| false).is_err());
    }
    drop(cold);
    let db = Database::open(&path)?;
    let tx = db.begin_write()?;
    let key = format!("{}/changelog/{:016x}/merge-{}", f.doc, 1, saved.head);
    tx.open_table(RECORDS)?
        .remove(key.as_str())?
        .context("merge entry")?;
    tx.commit()?;
    drop(db);
    let damaged = DocumentLog::open_existing(&path)?;
    assert!(damaged.document_changelog(&f.doc, "private").is_err());
    assert!(
        damaged
            .verified_history(&f.doc, f.owner, "private", &build, |_| true)
            .is_err()
    );
    assert!(
        damaged
            .verified_merge(&f.doc, &saved.head, &auth, |_| true, replay)
            .is_err()
    );
    if evidence.is_some() {
        println!(
            "PASS native signed fork, Chromium choice, repeated editor verification and cold merge replay"
        );
        println!(
            "PASS session / merge / session signed chain, exact parent refs and gap rejection"
        );
    }
    Ok(())
}

#[test]
fn third_head_invalidates_a_review_before_admission() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (f, parents) = color_fork(&dir.path().join("race.redb"), false)?;
    let review = expected(&f.d.origin);
    let w = NoteWitness::merge(&f.key, &f.d, &parents, &review)?;
    let third = f.seal(&[f.d.origin.clone()], None, "a third edit")?;
    let lineage = f
        .log
        .verified_history(&f.doc, f.owner, "private", &graph("e"), |_| true)?;
    assert_eq!(lineage.heads.len(), 3);
    assert!(lineage.heads.contains(&third.head));
    let build = graph("e");
    let auth = MergeAuthority {
        owner: f.owner,
        ceiling: "private",
        build: &build,
    };
    let signer = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
    let change = MergeChange {
        signer: &signer,
        merged_at: 7,
        expected_head: None,
    };
    let Err(error) = f.log.save_verified_merge(
        &f.d,
        &parents,
        &review.pm,
        &w,
        &auth,
        change,
        |_| true,
        |_, _| Ok(review.clone()),
    ) else {
        anyhow::bail!("expected save_verified_merge to fail");
    };
    assert!(error.to_string().contains("parent set changed"));
    assert!(f.log.snapshot(&f.doc, &w.head(), "private").is_err());
    assert!(f.log.latest(&f.doc, "private").is_err());
    for head in [&parents[0], &parents[1], &third.head] {
        assert_eq!(
            &f.log
                .verified_snapshot(&f.doc, Some(head), f.owner, "private")?
                .0
                .head,
            head
        );
    }
    Ok(())
}

fn offline_review(local: &Fixture, peer: &Fixture, parents: &[String; 2]) -> Result<()> {
    use id_store::collab_graph::DocumentConflict;
    use id_store::collab_graph::witness::exchange::ForkSync;
    let build = graph("e");
    let auth = MergeAuthority {
        owner: local.owner,
        ceiling: "private",
        build: &build,
    };
    let doc = &local.doc;
    let session = local.session("disconnected", &local.d.origin);
    let left = local.log.batches(&session, "private")?;
    let right = peer.log.batches(&session, "private")?;
    assert_eq!((left.len(), right.len()), (1, 1));
    assert_eq!(left[0].0.author_sequence, right[0].0.author_sequence);
    assert_eq!(left[0].0.author, right[0].0.author);
    assert_ne!(left[0].0.operation, right[0].0.operation);
    // Ordinary live delivery must continue to reject the equivocation.
    let Err(live) = local
        .log
        .accept(&session, &right[0].1, |_| true, |_| Ok(()))
    else {
        anyhow::bail!("expected live accept to reject equivocation");
    };
    assert!(matches!(
        live.downcast_ref::<DocumentConflict>(),
        Some(DocumentConflict { rebase_at: None })
    ));
    let allow = |b: &id_store::collab_graph::Batch| b.authority == graph("c");
    let a = local.log.fork_proof(doc, &parents[0], &auth, allow)?;
    let b = peer.log.fork_proof(doc, &parents[1], &auth, allow)?;
    assert!(
        peer.log
            .fork_proof(doc, &parents[1], &auth, |_| false)
            .is_err()
    );
    let invalid = String::from_utf8(b.clone())?.replace("a green cat!", "a black cat!");
    assert_ne!(invalid.as_bytes(), b);
    for body in [&b[..b.len() - 1], invalid.as_bytes(), &[0; 1]] {
        assert!(
            local
                .log
                .sync_fork_proof(doc, body, &auth, allow, |_, _, _| Ok(pm("a green cat!")))
                .is_err()
        );
    }
    let denied = MergeAuthority {
        owner: [7; 32],
        ..auth
    };
    assert!(
        local
            .log
            .sync_fork_proof(doc, &b, &denied, allow, |_, _, _| Ok(pm("a green cat!")))
            .is_err()
    );
    assert!(
        local
            .log
            .sync_fork_proof(doc, &b, &auth, |_| false, |_, _, _| Ok(pm("a green cat!")))
            .is_err()
    );
    assert!(
        local
            .log
            .sync_fork_proof(doc, &b, &auth, allow, |_, _, _| Ok(pm("a green cat")))
            .is_err()
    );
    assert_eq!(local.log.latest(doc, "private")?.0.head, parents[0]);
    assert!(local.log.snapshot(doc, &parents[1], "private").is_err());

    let mut ordered = parents.to_vec();
    ordered.sort();
    for (host, incoming, mine, theirs, their_head, expected) in [
        (local, &b, &left, &right, &parents[1], "a green cat!"),
        (peer, &a, &right, &left, &parents[0], "a blue cat"),
    ] {
        for _ in 0..2 {
            let report =
                host.log
                    .sync_fork_proof(doc, incoming, &auth, allow, |d, base, ops| {
                        ensure!(base == &pm("a brown cat") && ops.len() == 1);
                        ensure!(
                            ops[0].operation == theirs[0].0.operation
                                && ops[0].frame == theirs[0].1.frame
                        );
                        if std::env::var_os("ID_GRAPH_FORK_REPLAY").is_some() {
                            return editor_fold(d, base, &ops[0]);
                        }
                        Ok(pm(expected))
                    })?;
            let ForkSync::Divergent { heads, collisions } = report else {
                anyhow::bail!("offline exchange silently selected a winner");
            };
            assert_eq!(heads, ordered);
            assert_eq!(collisions.len(), 1);
            assert_eq!(collisions[0].author, mine[0].0.author);
            assert_eq!(collisions[0].sequence, 0);
            assert_eq!(collisions[0].local, mine[0].0.operation);
            assert_eq!(collisions[0].received, theirs[0].0.operation);
            assert_eq!(host.log.batches(&session, "private")?, *mine);
            assert!(host.log.latest(doc, "private").is_err());
            assert_eq!(
                &host.log.fork_proof(doc, their_head, &auth, allow)?,
                incoming
            );
        }
    }
    Ok(())
}

fn editor_fold(
    d: &Descriptor,
    base: &Value,
    batch: &id_store::collab_graph::witness::divergence::MergeBatch,
) -> Result<Value> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("bun")
        .arg("../../web/src/test-fixtures/fold-graph-editor.ts")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(
        child.stdin.take().context("editor input")?,
        &json!({
            "mode":d.mode, "pm":base, "version":batch.base_version, "frame":batch.frame,
        }),
    )?;
    let result = child.wait_with_output()?;
    ensure!(result.status.success(), "editor refused proof");
    let value: Value = serde_json::from_slice(&result.stdout)?;
    Ok(value["pm"].clone())
}

// Real CLI crossover. The editor receives only the private projection.
#[test]
#[ignore = "requires ID_GRAPH_DOCUMENT_CLI and pinned web editor dependencies"]
fn native_document_review() -> Result<()> {
    use std::process::{Command, Stdio};

    let binary = std::env::var_os("ID_GRAPH_DOCUMENT_CLI").context("build id first")?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("collab.redb");
    let (f, heads) = color_fork(&path, true)?;
    let owner = hex::encode(f.owner);
    let doc = f.doc.clone();
    let base = f.d.origin.clone();
    drop(f);
    let read = |key: &str, build: &str, authority: &str, right: &str| {
        Command::new(&binary)
            .args(["graph", "--store"])
            .arg(dir.path())
            .args([
                "document-fork",
                &doc,
                &heads[0],
                right,
                "--note-owner",
                key,
                "--editor-build",
                build,
                "--authority",
                authority,
            ])
            .output()
    };
    for invalid in [
        read(&"0".repeat(64), &graph("e"), &graph("c"), &heads[1])?,
        read(&owner, &graph("a"), &graph("c"), &heads[1])?,
        read(&owner, &graph("e"), &graph("a"), &heads[1])?,
        read(&owner, &graph("e"), &graph("c"), &heads[0])?,
        read(&owner, &graph("e"), &graph("c"), &base)?,
    ] {
        ensure!(
            !invalid.status.success() && invalid.stdout.is_empty(),
            "invalid review"
        );
    }
    let source = read(&owner, &graph("e"), &graph("c"), &heads[1])?;
    ensure!(
        source.status.success(),
        "id failed: {}",
        String::from_utf8_lossy(&source.stderr)
    );
    let propose = |bytes: &[u8], choices: &[&str]| -> Result<Value> {
        use std::io::Write as _;
        let mut child = Command::new("bun")
            .arg("../../web/scripts/review-document-fork.ts")
            .args(choices)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .context("review input")?
            .write_all(bytes)?;
        let result = child.wait_with_output()?;
        ensure!(result.status.success(), "editor refused input");
        Ok(serde_json::from_slice(&result.stdout)?)
    };
    let preview = propose(&source.stdout, &[])?;
    assert_eq!(preview["base"], base);
    assert_eq!(preview["parents"], json!(heads));
    assert_eq!(preview["original"], pm("a brown cat"));
    assert_eq!(preview["left"], pm("a blue cat"));
    assert_eq!(preview["right"], pm("a green cat!"));
    assert_eq!(preview["conflicts"][0]["reason"], "overlap");
    assert!(preview["output"].is_null());
    let id = preview["conflicts"][0]["id"]
        .as_str()
        .context("conflict ID")?;
    let chosen = propose(&source.stdout, &["--left", id])?;
    assert_eq!(chosen["output"]["pm"], pm("a blue cat!"));
    assert_eq!(chosen["previewOnly"], true);
    assert_eq!(
        propose(&source.stdout, &["--right", id])?["output"]["pm"],
        pm("a green cat!")
    );
    assert!(propose(&source.stdout, &["--left", "stale"]).is_err());
    assert!(propose(&source.stdout, &["--left", id, "--right", id]).is_err());
    let mut changed: Value = serde_json::from_slice(&source.stdout)?;
    changed["left"]["pm"] = pm("different");
    assert!(propose(&serde_json::to_vec(&changed)?, &[]).is_err());
    let original = read(&owner, &graph("e"), &graph("c"), &heads[1])?;
    assert!(original.status.success());
    assert_eq!(source.stdout, original.stdout);
    let log = DocumentLog::open_existing(path)?;
    assert!(log.latest(&doc, "private").is_err());
    Ok(())
}

// The production command receives only the signed record on stdin. Test
// host pins are returned separately by the private Chromium-side fixture.
#[test]
#[ignore = "requires the built id CLI, pinned browser and private replay bundle"]
fn native_document_owner_confirmation() -> Result<()> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let binary = std::env::var("ID_GRAPH_DOCUMENT_CLI")?;
    let node = std::env::var("ID_GRAPH_DOCUMENT_NODE")?;
    let bundle = std::env::var("ID_GRAPH_DOCUMENT_BUNDLE")?;
    let bytes = std::fs::read(&bundle)?;
    let pin = format!("content/raw-blake3-256.{}", blake3::hash(&bytes));
    let dir = tempfile::tempdir()?;
    let catalog = dir.path().join("catalog.db");
    let namespace = Command::new(&node)
        .current_dir("../../../id-explorer")
        .args([
            "--input-type=module",
            "-e",
            r#"
            import {catalogDb} from "./test/catalog-db.mjs";
            import {NamespaceAuthority} from "./src/namespace-registry.mjs";
            const db = catalogDb(process.argv[1]);
            const row = await new NamespaceAuthority(db).primary("u-" + "a".repeat(64));
            process.stdout.write(row.genesis.id);
            db.close();
        "#,
        ])
        .arg(&catalog)
        .output()?;
    ensure!(namespace.status.success(), "catalog initialization");
    let path = dir.path().join("collab.redb");
    let (f, heads) = color_fork_at(&path, true, std::str::from_utf8(&namespace.stdout)?)?;
    let owner = hex::encode(f.owner);
    let projection = f.log.verified_divergence(
        &f.doc,
        [&heads[0], &heads[1]],
        f.owner,
        "private",
        &graph("e"),
        |_| true,
    )?;
    let host: Value = serde_json::from_str(&browser_at(&projection, Some(&catalog))?)?;
    let field = |name: &str| host["authority"][name].as_str().context("missing host pin");
    let decision = host["decision"].as_str().context("missing decision")?;
    let doc = f.doc.clone();
    let session = f.session("disconnected", &f.d.origin);
    let through = f.log.batches(&session, "private")?[0].0.through();
    let account = f.owner;
    let genesis = f.genesis.clone();
    drop(f);

    let run = |editor_pin: &str, grant: &str, input: &str, options: &[&str]| -> Result<_> {
        let mut child = Command::new(&binary)
            .current_dir(dir.path())
            .args([
                "graph",
                "--store",
                ".",
                "document-merge",
                &doc,
                &heads[0],
                &heads[1],
                "--note-owner",
                &owner,
                "--editor-build",
                &graph("e"),
                "--authority",
                &graph("c"),
                "--home",
                field("home")?,
                "--actor",
                field("actor")?,
                "--era",
                field("era")?,
                "--signer",
                field("signer")?,
                "--authorization",
                grant,
                "--catalog",
                host["record"]["id"].as_str().context("catalog id")?,
                "--node",
                &node,
                "--editor",
                &bundle,
                "--editor-pin",
                editor_pin,
            ])
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .context("stdin")?
            .write_all(input.as_bytes())?;
        Ok(child.wait_with_output()?)
    };
    let grant = field("authorization")?;
    let accept = |extra: &[&str]| -> Result<Value> {
        let output = run(&pin, grant, decision, extra)?;
        ensure!(
            output.status.success(),
            "document merge failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let refuse = |output: std::process::Output| {
        assert!(!output.status.success() && output.stdout.is_empty());
    };
    let key = dir.path().join(id_core::KEY_FILE);
    let history = |grant: &str| -> Result<std::process::Output> {
        Ok(Command::new(&binary)
            .current_dir(dir.path())
            .args([
                "graph",
                "--store",
                ".",
                "document-history",
                &doc,
                "--note-owner",
                &owner,
                "--editor-build",
                &graph("e"),
                "--authority",
                grant,
            ])
            .output()?)
    };
    let list = || -> Result<Value> {
        let output = history(&graph("c"))?;
        ensure!(
            output.status.success(),
            "document history failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = std::str::from_utf8(&output.stdout)?;
        ensure!(
            !text.contains(" cat") && !text.contains("disconnected"),
            "unexpected content"
        );
        Ok(serde_json::from_str(text)?)
    };
    refuse(history(&graph("d"))?);
    let prior = list()?;
    let mut sorted = heads.clone();
    sorted.sort();
    assert_eq!(prior["heads"], json!(sorted));
    assert_eq!(
        prior["revisions"].as_object().context("revisions")?.len(),
        3
    );
    let first = accept(&[])?;
    let receipt = &first["preview"]["result"]["receipt"];
    let pins = [&projection.base.head, &heads[0], &heads[1]];
    for (index, pin) in pins.iter().enumerate() {
        assert_eq!(
            prior["revisions"][*pin]["object"],
            receipt["objects"][index]
        );
        assert_eq!(
            prior["revisions"][*pin]["checkpointObject"],
            receipt["objects"][index]
        );
        assert!(prior["revisions"][*pin]["merge"].is_null());
    }
    let obsolete = first["review"].as_str().context("review")?;
    assert_eq!(first["preview"]["parents"], json!(heads));
    assert_eq!(first["preview"]["base"]["pm"], pm("a brown cat"));
    assert_eq!(first["preview"]["left"]["pm"], pm("a blue cat"));
    assert_eq!(first["preview"]["right"]["pm"], pm("a green cat!"));
    assert_eq!(first["preview"]["result"]["pm"], pm("a blue cat!"));
    refuse(run(&graph("0"), grant, decision, &[])?);
    refuse(run(&pin, &graph("0"), decision, &[])?);
    refuse(run(
        &pin,
        grant,
        &decision.replace(field("signer")?, &"0".repeat(64)),
        &[],
    )?);
    refuse(run(&pin, grant, decision, &["--review", obsolete])?);
    assert!(!key.exists());
    {
        // Advance the signed changelog while leaving the document pins alone.
        let log = DocumentLog::open_existing(&path)?;
        assert!(log.latest(&doc, "private").is_err());
        let signer = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
        log.close_session(
            &session,
            &signer,
            SessionClose {
                participants: &[account],
                opened_at: 1,
                closed_at: 2,
                ceiling: "private",
                expected_head: None,
                expected_through: Some(&through),
            },
            |_, _, _| true,
        )?;
    }
    let updated = accept(&[])?;
    let review = updated["review"].as_str().context("fresh review")?;
    assert_ne!(review, obsolete);
    std::fs::write(&key, [8_u8; 32])?;
    refuse(run(&pin, grant, decision, &["--review", review])?);
    std::fs::write(&key, [9_u8; 32])?;
    refuse(run(&pin, grant, decision, &["--review", obsolete])?);
    let committed = accept(&["--review", review])?;
    assert_eq!(committed["parents"], json!(heads));
    assert_eq!(committed["result"], first["preview"]["result"]);
    let head = committed["head"].as_str().context("merge head")?;
    refuse(run(&pin, grant, decision, &["--review", review])?);
    std::fs::remove_file(&key)?;
    let after = list()?;
    assert_eq!(after["heads"], json!([head]));
    let merged = &after["revisions"][head];
    assert_eq!(merged["parents"], json!(heads));
    assert_eq!(merged["object"], receipt["target"]);
    assert_ne!(merged["object"], merged["checkpointObject"]);
    assert_eq!(merged["merge"]["receipt"], *receipt);
    assert_eq!(merged["merge"]["changelog"]["sequence"], 1);
    for pin in pins {
        assert_eq!(prior["revisions"][pin], after["revisions"][pin]);
    }
    println!("PASS verified document history, both signed heads and matching Explorer object IDs");
    let replay = accept(&["--verify", head])?;
    assert_eq!(replay["verified"], head);
    assert_eq!(replay["result"], committed["result"]);
    refuse(run(&pin, grant, decision, &["--verify", &heads[0]])?);
    assert!(!key.exists());
    let log = DocumentLog::open_existing(&path)?;
    assert_eq!(log.latest(&doc, "private")?.0.head, head);
    for original in &heads {
        log.verified_snapshot(&doc, Some(original), account, "private")?;
    }
    let chain = log.document_changelog(&doc, "private")?;
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[1].signed().kind(), ChangeKind::Merge);

    // A second fork from the merged tip can have identical bytes on both
    // sides. Both notes must still match Explorer's independent revision IDs.
    let f = Fixture {
        d: log.descriptor(&doc, "private")?,
        log,
        key: SigningKey::from_bytes(&[9; 32]),
        owner: account,
        genesis,
        doc: doc.clone(),
    };
    let edit = |name| f.insert(&f.session(name, head), head, 0, 1, "X", "Xa blue cat!");
    let (left, _) = edit("after-left")?;
    let (right, _) = edit("after-right")?;
    let path = f.log.verified_divergence(
        &doc,
        [&left.head, &right.head],
        account,
        "private",
        &graph("e"),
        |batch| batch.authority == graph("c"),
    )?;
    assert_eq!(path.base.head, head);
    drop(f);
    let mut child = Command::new(&node)
        .args([
            "--input-type=module",
            "-e",
            r#"
            import {documentFork} from "../../web/dist/graph-fork-fixture.mjs";
            import {readFileSync} from "node:fs";
            const fork = documentFork("owner", JSON.parse(readFileSync(0, "utf8")));
            process.stdout.write(JSON.stringify([fork.base.id, fork.left.id, fork.right.id]));
        "#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().context("new fork")?, &path)?;
    let output = child.wait_with_output()?;
    ensure!(output.status.success(), "catalog checkpoint projection");
    let ids: [String; 3] = serde_json::from_slice(&output.stdout)?;
    let next = list()?;
    let revisions = &next["revisions"];
    assert_eq!(revisions[head], *merged);
    assert_eq!(revisions[head]["checkpointObject"], ids[0]);
    assert_eq!(revisions[&left.head]["object"], ids[1]);
    assert_eq!(revisions[&right.head]["object"], ids[2]);
    assert_ne!(ids[1], ids[2]);
    assert_eq!(left.snapshot, right.snapshot);
    println!("PASS merged base and distinct Explorer identities for equal-content children");
    println!(
        "PASS owner-only CLI confirmation, stale review rejection, signed history and cold replay"
    );
    Ok(())
}

#[test]
fn history_withholds_incomplete_or_unauthorized_branches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("heads.redb");
    let (f, heads) = color_fork(&path, false)?;
    let valid = graph("e");
    let auth = |batch: &id_store::collab_graph::Batch| batch.authority == graph("c");
    let lineage = f
        .log
        .verified_history(&f.doc, f.owner, "private", &valid, auth)?;
    assert_eq!(lineage.heads, heads.iter().cloned().collect());
    assert_eq!(lineage.revisions.len(), 3);
    assert!(
        f.log
            .verified_history(&f.doc, [0; 32], "private", &valid, auth)
            .is_err()
    );
    assert!(
        f.log
            .verified_history(&f.doc, f.owner, "private", &graph("d"), auth)
            .is_err()
    );
    assert!(
        f.log
            .verified_history(&f.doc, f.owner, "public", &valid, auth)
            .is_err()
    );
    assert!(
        f.log
            .verified_history(&f.doc, f.owner, "private", &valid, |_| false)
            .is_err()
    );
    drop(f.log);

    // Both tips remain authentic. Neither may disappear behind a trimmed
    // mutable index or an omitted witness, even on a cold open.
    for hide in [true, false] {
        let db = Database::open(&path)?;
        let tx = db.begin_write()?;
        {
            let mut rows = tx.open_table(RECORDS)?;
            let key = format!("{}/heads", f.doc);
            let pins = serde_json::to_vec(if hide { &heads[..1] } else { &heads[..] })?;
            rows.insert(key.as_str(), pins.as_slice())?;
            if !hide {
                let missing = format!("{}/admitted/{}", f.doc, heads[1]);
                rows.remove(missing.as_str())?
                    .context("missing admission")?;
            }
        }
        tx.commit()?;
        drop(db);
        let cold = DocumentLog::open_existing(&path)?;
        assert!(
            cold.verified_history(&f.doc, f.owner, "private", &valid, auth)
                .is_err()
        );
    }
    let f = Fixture::new(&dir.path().join("unsigned.redb"))?;
    f.log.checkpoint(
        &f.doc,
        &"f".repeat(64),
        std::slice::from_ref(&f.d.origin),
        None,
        &pm("unsigned"),
    )?;
    assert!(
        f.log
            .verified_history(&f.doc, f.owner, "private", &valid, auth)
            .is_err()
    );
    Ok(())
}

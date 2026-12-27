//! Signed graph forks under one namespace owner's private policy (#32509).
use anyhow::{Context as _, Result, ensure};
use id_store::collab_graph::{Descriptor, DocumentLog, Session, Snapshot, Through, witness::NoteWitness};
use id_store::collab_graph::witness::{
    divergence::Divergence, merge::{Choice, MergeAuthority, MergeReceipt, Resolution, ReviewedMerge},
};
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
    owner: [u8; 32],
    doc: String,
    d: Descriptor,
}

impl Fixture {
    fn new(path: &std::path::Path) -> Result<Self> {
        Self::with_text(path, "abc")
    }

    fn with_text(path: &std::path::Path, text: &str) -> Result<Self> {
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[9; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64), "namespace", &graph("d"), "rich", &graph("e"), "private",
        )?;
        let (d, w) = NoteWitness::create(&key, &template, &pm(text), [1; 32])?;
        log.save_verified(&d, &[], None, &pm(text), &w, owner, |_, _, _| Ok(()))?;
        Ok(Self { log, key, owner, doc: d.id()?, d })
    }

    fn session(&self, id: &str, parent: &str) -> Session {
        Session {
            doc: self.doc.clone(), session: id.into(), host: hex::encode(self.owner),
            initial_head: parent.into(), initial_version: 0,
        }
    }

    fn seal(&self, parents: &[String], through: Option<Through>, text: &str) -> Result<Snapshot> {
        let w = NoteWitness::revise(&self.key, &self.d, parents.to_vec(), through.clone(), &pm(text))?;
        self.log.save_verified(
            &self.d, parents, through, &pm(text), &w, self.owner, |_, _, _| Ok(()),
        )
    }

    fn insert(
        &self, session: &Session, parent: &str, base: u64, pos: usize, ch: &str, expected: &str,
    ) -> Result<(Snapshot, Vec<u8>)> {
        let step = json!({"stepType":"replace","from":pos,"to":pos,
            "slice":{"content":[{"type":"text","text":ch}]}});
        let frame = rmp_serde::to_vec(&(1_u8, base, [step.clone()], 7_u8))?;
        let signed = self.log.sign(session, &self.key, &graph("c"), &frame)?;
        let batch = self.log.accept(session, &signed, |b| b.authority == graph("c"), |steps| {
            ensure!(steps == [step], "step mismatch");
            Ok(())
        })?;
        Ok((self.seal(&[parent.into()], Some(batch.through()), expected)?, frame))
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
    let Fixture { log, owner, doc, .. } = f;
    drop(log);
    let log = DocumentLog::open_existing(&path)?;
    assert!(log.latest(&doc, "private").is_err());
    let parents = [left.head.as_str(), right.head.as_str()];
    let proposal = log.verified_divergence(&doc, parents, owner, "private", &graph("e"),
        |b| b.authority == graph("c"))?;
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
    assert_eq!(proposal.right.batches[0].operation, right.through.as_ref().context("tip")?.operation);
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
    assert!(log.verified_divergence(&doc, parents, owner, "private", &graph("e"),
        |b| b.session != "original" || b.sequence != 0).is_err());
    assert!(log.latest(&doc, "private").is_err());
    drop(log);

    // Mutate the original operation before the chosen base. Authenticating
    // only the projected suffix would mistake this for a healthy history.
    let db = Database::open(&path)?;
    let tx = db.begin_write()?;
    {
        let position = format!("{doc}/session/{}/0", blake3::hash(open.session.as_bytes()));
        let mut rows = tx.open_table(RECORDS)?;
        let mut bytes = rows.get(position.as_str())?.context("base op")?.value().to_vec();
        *bytes.last_mut().context("frame")? ^= 1;
        rows.insert(position.as_str(), bytes.as_slice())?;
    }
    tx.commit()?;
    drop(db);
    let cold = DocumentLog::open_existing(&path)?;
    assert!(cold.verified_divergence(&doc, parents, owner, "private", &graph("e"),
        |_| true).is_err());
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
    let refuse = |left: &Snapshot, right: &Snapshot| {
        f.log.verified_divergence(&f.doc, [&left.head, &right.head], f.owner, "private",
            &graph("e"), |_| true).unwrap_err().to_string()
    };
    assert!(refuse(&a, &b).contains("missing signed step history"));
    assert!(refuse(&a, &repeated).contains("repeated branch operation"));
    assert!(refuse(&ab, &ba).contains("one closest common checkpoint"));
    let raw = f.log.checkpoint(&f.doc, &"b".repeat(64), &a.parents, None, &pm("raw"))?;
    assert!(refuse(&a, &raw).contains("no verified note witness"));
    Ok(())
}

fn color_fork(path: &std::path::Path) -> Result<(Fixture, [String; 2])> {
    let f = Fixture::with_text(path, "a brown cat")?;
    let replace = |from: usize, to: usize, text: &str| json!({
        "stepType":"replace","from":from,"to":to,"slice":{"content":[{"type":"text","text":text}]}
    });
    let side = |name: &str, steps: Vec<Value>, text: &str| -> Result<String> {
        let session = f.session(name, &f.d.origin);
        let frame = rmp_serde::to_vec(&(1_u8, 0_u8, &steps, 7_u8))?;
        let signed = f.log.sign(&session, &f.key, &graph("c"), &frame)?;
        let b = f.log.accept(&session, &signed, |_| true, |decoded| {
            ensure!(decoded == steps, "color steps");
            Ok(())
        })?;
        Ok(f.seal(&[f.d.origin.clone()], Some(b.through()), text)?.head)
    };
    let left = side("blue", vec![replace(3, 8, "blue")], "a blue cat")?;
    let right = side("green", vec![replace(3, 8, "green"), replace(12, 12, "!")], "a green cat!")?;
    Ok((f, [left, right]))
}

fn expected(base: &str) -> ReviewedMerge {
    ReviewedMerge {
        receipt: MergeReceipt {
            base: base.into(), objects: [graph("1"), graph("2"), graph("3")],
            resolutions: vec![Resolution { conflict: graph("4"), choice: Choice::Left }],
            proof: graph("5"), target: graph("6"), catalog: graph("7"),
        },
        pm: pm("a blue cat!"),
    }
}

// The optional Fleet run sends only synthetic projections and public
// receipts across the browser boundary. Never serialize a signing key.
fn browser(projection: &Divergence) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("projection.json");
    let output = dir.path().join("decision.json");
    std::fs::write(&input, serde_json::to_vec(projection)?)?;
    let status = std::process::Command::new("node")
        .current_dir("../../../id-explorer").arg("test/fork-view-browser.mjs")
        .env("ID_GRAPH_DOCUMENT_FORK", "1").env("ID_GRAPH_DOCUMENT_INPUT", input)
        .env("ID_GRAPH_DOCUMENT_OUTPUT", &output).status()?;
    ensure!(status.success(), "browser merge failed");
    Ok(std::fs::read_to_string(output)?)
}

fn editor(projection: &Divergence, catalog: &str, evidence: &str) -> Result<ReviewedMerge> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("node").arg("../../web/dist/graph-fork-replay.mjs")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    serde_json::to_writer(child.stdin.take().context("editor input")?,
        &json!({ "projection":projection, "catalog":catalog, "evidence":evidence }))?;
    let result = child.wait_with_output()?;
    ensure!(result.status.success(), "editor rejected receipt");
    Ok(serde_json::from_slice(&result.stdout)?)
}

#[test]
fn resolved_color_preserves_punctuation_and_both_parents_through_cold_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("review.redb");
    let (f, parents) = color_fork(&path)?;
    let build = graph("e");
    let auth = MergeAuthority { owner: f.owner, ceiling: "private", build: &build };
    let pins = [parents[0].as_str(), parents[1].as_str()];
    let fork = f.log.verified_divergence(&f.doc, pins, f.owner, "private", &build, |_| true)?;
    assert_eq!(fork.base.head, f.d.origin);
    let evidence = std::env::var_os("ID_GRAPH_FORK_REPLAY").map(|_| browser(&fork)).transpose()?;
    let replay = |path: &Divergence, catalog: &str| -> Result<ReviewedMerge> {
        if let Some(json) = &evidence {
            return editor(path, catalog, json);
        }
        ensure!(catalog == graph("7") && path.base.head == f.d.origin, "unrecognized receipt");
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
    let w = NoteWitness::merge(&f.key, &f.d, &parents, &review)?;
    assert!(w.validate(&f.d, &review.pm, &[parents[1].clone(), parents[0].clone()], None, f.owner).is_err());
    let mut tampered = serde_json::to_value(&w)?;
    tampered["merge"]["resolutions"][0]["choice"] = json!("right");
    let altered: NoteWitness = serde_json::from_value(tampered)?;
    assert!(altered.validate(&f.d, &review.pm, &parents, None, f.owner).is_err());
    assert!(f.log.save_verified(&f.d, &parents, None, &review.pm, &w, f.owner,
        |_, _, _| Ok(())).is_err());
    assert!(f.log.save_verified_merge(&f.d, &parents, &review.pm, &w, &auth,
        |_| false, replay).is_err());
    for incorrect in [false, true] {
        let mut wrong = review.clone();
        if incorrect {
            wrong.pm = pm("a blue cat");
        } else {
            wrong.receipt.proof = graph("f");
        }
        assert!(f.log.save_verified_merge(&f.d, &parents, &review.pm, &w, &auth,
            |_| true, |_, _| Ok(wrong)).is_err());
        assert!(f.log.latest(&f.doc, "private").is_err());
        assert!(f.log.snapshot(&f.doc, &w.head(), "private").is_err());
    }
    let save = || f.log.save_verified_merge(&f.d, &parents, &review.pm, &w, &auth,
        |op| op.authority == graph("c"), replay);
    let saved = save()?;
    assert_eq!(saved.parents.as_slice(), &parents);
    assert_eq!(saved, save()?);
    assert_eq!(f.log.latest(&f.doc, "private")?.0, saved);
    assert!(f.log.save_verified_merge(&f.d, &parents, &review.pm, &w, &auth,
        |_| true, |_, _| anyhow::bail!("grant withdrawn")).is_err());
    let next = f.seal(&[saved.head.clone()], None, "later")?;
    assert!(save().is_err());
    assert_eq!(f.log.latest(&f.doc, "private")?.0, next);
    drop(f.log);
    let cold = DocumentLog::open_existing(path)?;
    let result = cold.verified_merge(&f.doc, &saved.head, &auth, |_| true, replay)?;
    assert_eq!(result, review);
    assert!(cold.verified_merge(&f.doc, &next.head, &auth, |_| true, replay).is_err());
    assert!(cold.verified_merge(&f.doc, &saved.head, &auth, |_| false, replay).is_err());
    assert_eq!(cold.verified_snapshot(&f.doc, Some(&saved.head), f.owner, "private")?.0, saved);
    if evidence.is_some() {
        println!("PASS native signed fork, Chromium choice, repeated editor verification and cold merge replay");
    }
    Ok(())
}

#[test]
fn third_head_invalidates_a_review_before_admission() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (f, parents) = color_fork(&dir.path().join("race.redb"))?;
    let review = expected(&f.d.origin);
    let w = NoteWitness::merge(&f.key, &f.d, &parents, &review)?;
    let third = f.seal(&[f.d.origin.clone()], None, "a third edit")?;
    let build = graph("e");
    let auth = MergeAuthority { owner: f.owner, ceiling: "private", build: &build };
    let error = f.log.save_verified_merge(&f.d, &parents, &review.pm, &w, &auth, |_| true,
        |_, _| Ok(review.clone())).unwrap_err();
    assert!(error.to_string().contains("parent set changed"));
    assert!(f.log.snapshot(&f.doc, &w.head(), "private").is_err());
    assert!(f.log.latest(&f.doc, "private").is_err());
    for head in [&parents[0], &parents[1], &third.head] {
        assert_eq!(&f.log.verified_snapshot(&f.doc, Some(head), f.owner, "private")?.0.head, head);
    }
    Ok(())
}

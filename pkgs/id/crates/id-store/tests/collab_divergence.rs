//! Signed graph forks under one namespace owner's private policy (#32509).
use anyhow::{Context as _, Result, ensure};
use id_store::collab_graph::{Descriptor, DocumentLog, Session, Snapshot, Through, witness::NoteWitness};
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
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[9; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64), "namespace", &graph("d"), "rich", &graph("e"), "private",
        )?;
        let (d, w) = NoteWitness::create(&key, &template, &pm("abc"), [1; 32])?;
        log.save_verified(&d, &[], None, &pm("abc"), &w, owner, |_, _, _| Ok(()))?;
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

//! Owner-local fork evidence in a caller-authorized graph collection.
//! Only a signed property scoped to the pinned binding can establish a
//! parent. Ordinary graph links, similar bytes and names have no authority.
mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use id_cli::cli::graph::{ForkAction, ForkArgs};
use id_core::hex::hex_encode;
use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{
    Objects, canonical, cid, digest, file, link, names, names::Binding, property, validate,
};

use super::GraphStore;

const RECORD: &str = "id.fork.local/v1";
const DECISION: &str = "id.fork.selection/v1";
const LIMIT: u64 = 1 << 20;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "expected a regular file"
    );
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "fork input exceeds bound");
    Ok(bytes)
}

fn content(store: &GraphStore, id: &str) -> Result<Vec<u8>> {
    let obj = store.get(id)?;
    let size = obj["size"].as_u64().context("expected a file descriptor")?;
    ensure!(size <= LIMIT, "revision exceeds 1 MiB");
    let mut bytes = Vec::new();
    store.write_content(
        obj["hash"].as_str().context("missing file digest")?,
        size,
        &mut bytes,
    )?;
    Ok(bytes)
}

fn as_text<'a>(format: &str, bytes: &'a [u8]) -> Option<&'a str> {
    let value = std::str::from_utf8(bytes).ok()?;
    if value.contains('\0') {
        return None;
    }
    match format {
        "text" => Some(value),
        "json" if parse_json_without_duplicate_keys(value).is_ok() => Some(value),
        _ => None,
    }
}

fn bytes<const N: usize>(s: &str) -> Result<[u8; N]> {
    ensure!(
        s.len() == N * 2 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "expected lowercase hex"
    );
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(out)
}

// This is the native owner's attestation, never a simulated home-server receipt.
fn signed(key: &SigningKey, schema: &str, event: &Value) -> Result<Value> {
    let target = event["target"].as_str().context("missing target")?;
    let mut message = format!("{schema}\n").into_bytes();
    message.extend(canonical(event)?);
    let signature = hex_encode(&key.sign(&message).to_bytes());
    let value = canonical(&json!({"event":event, "signature":signature}))?;
    property(target, schema, &Value::String(String::from_utf8(value)?))
}

fn verified(obj: &Value, schema: &str, anchor: &Binding) -> Result<Value> {
    let raw = obj["value"].as_str().context("missing fork evidence")?;
    let proof = parse_json_without_duplicate_keys(raw)?;
    let event = &proof["event"];
    ensure!(
        obj["key"] == schema
            && obj["kind"] == "property"
            && proof.as_object().is_some_and(|p| p.len() == 2)
            && event["binding"] == anchor.id
            && event["owner"] == anchor.owner
            && obj["subject"] == event["target"]
            && canonical(&proof)? == raw.as_bytes(),
        "wrong evidence scope"
    );
    let key = VerifyingKey::from_bytes(&bytes(&anchor.owner)?)
        .map_err(|_| anyhow::anyhow!("bad owner"))?;
    let signature = Signature::from_bytes(&bytes(
        proof["signature"].as_str().context("no signature")?,
    )?);
    let mut message = format!("{schema}\n").into_bytes();
    message.extend(canonical(event)?);
    key.verify_strict(&message, &signature)
        .map_err(|_| anyhow::anyhow!("bad fork signature"))?;
    Ok(event.clone())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    binding: String,
    owner: String,
    at: i64,
    operation: String,
    target: String,
    base: String,
    parents: Vec<String>,
    inputs: Vec<String>,
    public: bool,
    nominated: bool,
    review: Option<String>,
    resolutions: Option<String>,
}

struct Catalog {
    version: i64,
    anchor: Binding,
    bindings: Vec<Binding>,
    revisions: BTreeMap<String, (String, Revision)>,
    related: Vec<Value>,
}

impl Catalog {
    fn load(store: &GraphStore, binding: &str) -> Result<Self> {
        let version = store
            .db
            .query_row("PRAGMA data_version", [], |row| row.get(0))?;
        let anchor = names::verify(&store.get(binding)?)?;
        let mut revisions = BTreeMap::new();
        let mut bindings = Vec::new();
        let mut related = Vec::new();
        let mut candidates = 0;
        let name = names::key(&anchor.owner, &anchor.path)?;
        for (id, obj) in store.snapshot()? {
            if obj["kind"] == "link" && obj["relation"] == "related" {
                related.push(obj);
            } else if obj["key"] == RECORD {
                candidates += 1;
                ensure!(candidates <= 4096, "too many local fork assertions");
                // Strangers may add arbitrary descriptors. Ignore their claims.
                let Ok(event) = verified(&obj, RECORD, &anchor) else {
                    continue;
                };
                let revision: Revision = serde_json::from_value(event)?;
                ensure!(
                    revisions
                        .insert(revision.target.clone(), (id, revision))
                        .is_none(),
                    "ambiguous signed revision"
                );
            } else if obj["key"] == name
                && let Ok(row) = names::verify(&obj)
                && row.owner == anchor.owner
                && row.path == anchor.path
            {
                bindings.push(row);
            }
        }
        bindings.sort_by_key(|row| (row.generation, row.id.clone()));
        let index = Self {
            version,
            anchor,
            bindings,
            revisions,
            related,
        };
        index.validate()?;
        Ok(index)
    }

    fn revision(&self, target: &str) -> Result<&(String, Revision)> {
        self.revisions
            .get(target)
            .context("missing verified revision in this signed namespace")
    }

    fn ancestors(&self, target: &str) -> Result<BTreeSet<String>> {
        let mut ancestors = BTreeSet::new();
        let mut todo = self.revision(target)?.1.parents.clone();
        while let Some(id) = todo.pop() {
            ensure!(id != target, "cyclic fork evidence");
            if ancestors.insert(id.clone()) {
                todo.extend(self.revision(&id)?.1.parents.iter().cloned());
            }
        }
        Ok(ancestors)
    }

    fn inputs(&self, base: &str, parents: &[String], public: bool) -> Result<Vec<String>> {
        let mut ids = vec![base];
        if let [left, right] = parents {
            ensure!(
                left != right
                    && self.ancestors(left)?.contains(base)
                    && self.ancestors(right)?.contains(base),
                "expected two descendants of the exact base"
            );
            ids.extend([left.as_str(), right.as_str()]);
        } else {
            ensure!(
                parents.len() == 1 && parents[0] == base,
                "missing fork parent"
            );
        }
        ids.into_iter()
            .map(|id| {
                let (proof, revision) = self.revision(id)?;
                ensure!(
                    !public || revision.public,
                    "cannot promote restricted history"
                );
                Ok(proof.clone())
            })
            .collect()
    }

    fn validate(&self) -> Result<()> {
        for (_, rev) in self.revisions.values() {
            ensure!(!rev.nominated || rev.public, "private nomination");
            if rev.operation == "start" {
                ensure!(
                    rev.target == self.anchor.target
                        && rev.base == rev.target
                        && rev.parents.is_empty()
                        && rev.inputs == [self.anchor.id.clone()]
                        && !rev.nominated,
                    "bad fork root"
                );
            } else {
                ensure!(
                    match rev.operation.as_str() {
                        "fork" | "update" => rev.parents.len() == 1,
                        "merge" =>
                            rev.parents.len() == 2
                                && rev.review.is_some()
                                && rev.resolutions.is_some(),
                        _ => false,
                    },
                    "unknown fork operation"
                );
                ensure!(
                    rev.target != rev.base
                        && !rev.parents.contains(&rev.target)
                        && rev.inputs == self.inputs(&rev.base, &rev.parents, rev.public)?,
                    "broken parent proof"
                );
            }
        }
        Ok(())
    }

    fn inspect(&self, store: &GraphStore, target: &str) -> Result<Value> {
        let (id, revision) = self.revision(target)?;
        let current = store.names(
            &self.anchor.owner,
            Some(&self.anchor.path),
            None,
            None,
            None,
        )?;
        let older: Vec<_> = self
            .bindings
            .iter()
            .filter(|row| !current.iter().any(|head| head.id == row.id))
            .collect();
        let children: Vec<_> = self
            .revisions
            .values()
            .filter(|(_, r)| r.parents.iter().any(|p| p == target))
            .map(|(proof, r)| {
                json!({"target":r.target, "proof":proof, "nominated":r.nominated,
                "operation":r.operation, "public":r.public})
            })
            .collect();
        let related: Vec<_> = self
            .related
            .iter()
            .filter(|e| e["from"] == target || e["to"] == target)
            .collect();
        Ok(
            json!({"revision":revision,"proof":id,"evidence":store.get(id)?,
            "integrity":store.get(target)?, "children":children, "unverifiedRelated":related,
            "currentBindings":current,"olderBindings":older,"custody":"unknown"}),
        )
    }

    fn compare(&self, store: &GraphStore, left: &str, right: &str) -> Result<Value> {
        let (Some((a, _)), Some((b, _))) = (self.revisions.get(left), self.revisions.get(right))
        else {
            digest(left)?;
            digest(right)?;
            return Ok(json!({
                "left":left, "right":right, "comparison":"unknown", "edits":null, "similarity":null
            }));
        };
        let first = store.get(left)?;
        let second = store.get(right)?;
        let (x, y) = (content(store, left)?, content(store, right)?);
        let mut report = json!({"left":left,"right":right,"leftProof":a,"rightProof":b,
            "leftHash":first["hash"],"rightHash":second["hash"],
            "comparison":"binary-or-unknown","similarity":null});
        if first["format"] == second["format"]
            && let Some(format) = first["format"].as_str()
            && let (Some(x), Some(y)) = (as_text(format, &x), as_text(format, &y))
            && let Ok((changes, similarity)) = text::compare(x, y)
        {
            report["comparison"] = json!("line-edits");
            report["edits"] = changes;
            report["similarity"] = json!(similarity);
        }
        Ok(report)
    }
}

fn active(store: &GraphStore, binding: &Binding) -> Result<()> {
    let heads = store.names(&binding.owner, Some(&binding.path), None, None, None)?;
    ensure!(
        heads.len() == 1 && heads[0].id == binding.id,
        "binding changed or conflicted, choose the current signed head"
    );
    Ok(())
}

fn ranked(
    store: &GraphStore,
    anchor: &Binding,
    path: &Path,
    expected: &str,
    policy: &str,
) -> Result<(String, Value)> {
    let data = read(path, 8 << 20)?;
    ensure!(cid(&data) == expected, "ranking snapshot changed");
    let snapshot = parse_json_without_duplicate_keys(std::str::from_utf8(&data)?)?;
    let winner = &snapshot["winner"];
    let trace = &snapshot["trace"];
    digest(policy)?;
    digest(
        trace["weights"]
            .as_str()
            .context("missing ranking weights")?,
    )?;
    let binding =
        names::verify(&store.get(winner["binding"].as_str().context("no winning binding")?)?)?;
    ensure!(
        binding.owner == anchor.owner
            && binding.path.starts_with(&format!("{}/", anchor.path))
            && winner["target"] == binding.target
            && trace["winner"] == binding.id
            && trace["target"] == binding.target
            && trace["policy"] == policy
            && trace["explicit"] == false
            && trace["schema"] == "id.namespace.ranking/v1"
            && trace["via"] == "ranked"
            && snapshot["ranked"].get(0) == Some(winner),
        "untrusted or mismatched winner"
    );
    active(store, &binding)?;
    Ok((
        binding.target,
        json!({"snapshot":expected,"policy":policy,"weights":trace["weights"],
        "winner":binding.id,"via":"float-ranked"}),
    ))
}

impl Catalog {
    fn choose(
        &self,
        store: &mut GraphStore,
        signer: &SigningKey,
        at: i64,
        parent: &str,
        child: &str,
        reason: &str,
        rule: Value,
    ) -> Result<Value> {
        ensure!(
            !reason.trim().is_empty()
                && reason.len() <= 512
                && !reason.chars().any(char::is_control),
            "a bounded selection reason is required"
        );
        let (proof, revision) = self.revision(child)?;
        ensure!(
            revision.parents.iter().any(|p| p == parent)
                && (rule["via"] == "pin-exact" || revision.nominated),
            "ineligible fork child"
        );
        content(store, child)?;
        let event = json!({"binding":self.anchor.id,"owner":self.anchor.owner,"target":child,
            "parent":parent,"proof":proof,"at":at,"reason":reason,"rule":rule});
        let obj = signed(signer, DECISION, &event)?;
        let id = validate(&obj)?;
        store.merge_at(
            &Objects::from([(id.clone(), obj)]),
            BTreeMap::new(),
            Some(self.version),
        )?;
        Ok(json!({"choice":id,"selection":event}))
    }

    fn publish(
        &self,
        store: &mut GraphStore,
        signer: &SigningKey,
        revision: Revision,
        target: Value,
        data: Option<&[u8]>,
    ) -> Result<Value> {
        ensure!(
            !self.revisions.contains_key(&revision.target),
            "revision already exists"
        );
        ensure!(
            !revision.nominated || revision.public,
            "nomination requires explicit public intent"
        );
        ensure!(validate(&target)? == revision.target, "wrong target");
        let evidence = signed(signer, RECORD, &serde_json::to_value(&revision)?)?;
        let proof = validate(&evidence)?;
        let mut writes =
            Objects::from([(proof.clone(), evidence), (revision.target.clone(), target)]);
        for parent in &revision.parents {
            let edge = link(&revision.target, "id.fork.parent/v1", parent, &proof, false)?;
            writes.insert(validate(&edge)?, edge);
        }
        if revision.operation == "merge" {
            let edge = link(
                &revision.target,
                "id.fork.base/v1",
                &revision.base,
                &proof,
                false,
            )?;
            writes.insert(validate(&edge)?, edge);
        }
        let mut staged = BTreeMap::new();
        if let Some(payload) = data {
            let (hash, tmp) = store.stage(
                &mut Cursor::new(payload),
                payload.len() as u64,
                Some(&cid(payload)),
            )?;
            staged.insert(hash, tmp.into_temp_path());
        }
        store.merge_at(&writes, staged, Some(self.version))?;
        Ok(json!({"target":revision.target,"proof":proof,"revision":revision}))
    }
}

#[derive(Serialize)]
struct Parents<'a> {
    schema: &'static str,
    base: &'a str,
    left: &'a str,
    right: &'a str,
}

fn merged_source(base: &str, left: &str, right: &str) -> Result<String> {
    let schema = "id.fork.parents/v1";
    let raw = serde_json::to_vec(&Parents {
        schema,
        base,
        left,
        right,
    })?;
    validate(&file(&cid(&raw), raw.len() as u64, schema, &[], "record")?)
}

fn regular_edit(
    store: &mut GraphStore,
    index: &Catalog,
    signer: &SigningKey,
    at: i64,
    action: ForkAction,
) -> Result<Value> {
    let anchor = &index.anchor;
    let mut revision = Revision {
        binding: anchor.id.clone(),
        owner: anchor.owner.clone(),
        at,
        operation: "start".to_owned(),
        base: anchor.target.clone(),
        parents: Vec::new(),
        inputs: vec![anchor.id.clone()],
        target: anchor.target.clone(),
        public: false,
        nominated: false,
        review: None,
        resolutions: None,
    };
    ensure!(
        anchor.owner == hex_encode(&signer.verifying_key().to_bytes()),
        "only the signing owner of this binding can write to its local fork scope"
    );
    active(store, anchor)?;
    let update = matches!(action, ForkAction::Update(_));
    let (payload, source) = match action {
        ForkAction::Start { public } => {
            content(store, &anchor.target)?;
            revision.public = public;
            let descriptor = store.get(&anchor.target)?;
            return index.publish(store, signer, revision, descriptor, None);
        }
        ForkAction::Create(edit) | ForkAction::Update(edit) => {
            revision.operation = if update { "update" } else { "fork" }.to_owned();
            revision.public = edit.intent.public;
            revision.nominated = edit.intent.nominate;
            revision.base.clone_from(&edit.parent);
            revision.parents.push(edit.parent.clone());
            revision.inputs = index.inputs(&revision.base, &revision.parents, revision.public)?;
            content(store, &edit.parent)?;
            let payload = read(&edit.source, LIMIT)?;
            let source = cid(&canonical(&json!({"schema":"id.fork.input/v1",
                "binding":anchor.id,"operation":revision.operation,"parent":edit.parent}))?);
            (payload, source)
        }
        ForkAction::Merge {
            base,
            left,
            right,
            review,
            resolutions,
            intent,
        } => {
            revision.operation = "merge".to_owned();
            revision.public = intent.public;
            revision.nominated = intent.nominate;
            revision.base.clone_from(&base);
            revision.parents = vec![left.clone(), right.clone()];
            revision.inputs = index.inputs(&base, &revision.parents, intent.public)?;
            let original = store.get(&base)?;
            let format = original["format"]
                .as_str()
                .context("unknown merge format")?;
            ensure!(
                store.get(&left)?["format"] == format && store.get(&right)?["format"] == format,
                "incompatible merge formats"
            );
            let [a, b, c] = [
                content(store, &base)?,
                content(store, &left)?,
                content(store, &right)?,
            ];
            let merge = text::merge(
                [&base, &left, &right],
                [
                    as_text(format, &a).context("binary or unsupported base")?,
                    as_text(format, &b).context("binary or unsupported left side")?,
                    as_text(format, &c).context("binary or unsupported right side")?,
                ],
            )?;
            let report = json!({"schema":"id.fork.review/v1","binding":anchor.id,
                "inputs":revision.inputs, "public":intent.public,"nominated":intent.nominate,
                "merge":merge.report});
            let expected = cid(&canonical(&report)?);
            let Some(confirm) = review else {
                return Ok(json!({"review":expected,"preview":report}));
            };
            ensure!(
                confirm == expected,
                "review changed, preview this merge again"
            );
            let answers = resolutions
                .map(|p| super::cli::request(&p))
                .transpose()?
                .unwrap_or(json!([]));
            revision.review = Some(expected);
            revision.resolutions = Some(cid(&canonical(&answers)?));
            let text = merge.resolve(answers)?;
            (text.into_bytes(), merged_source(&base, &left, &right)?)
        }
        ForkAction::Pin {
            parent,
            child,
            reason,
        } => {
            return index.choose(
                store,
                signer,
                at,
                &parent,
                &child,
                &reason,
                json!({"via":"pin-exact"}),
            );
        }
        ForkAction::Follow {
            parent,
            ranking,
            expect,
            policy,
            reason,
        } => {
            let (child, rule) = ranked(store, anchor, &ranking, &expect, &policy)?;
            return index.choose(store, signer, at, &parent, &child, &reason, rule);
        }
        _ => bail!("expected a local fork edit"),
    };
    ensure!(
        payload.len() as u64 <= LIMIT,
        "edited revision exceeds 1 MiB"
    );
    let base = store.get(&revision.base)?;
    let format = base["format"].as_str().context("expected file format")?;
    ensure!(
        format == "bytes" || as_text(format, &payload).is_some(),
        "invalid text, JSON, or unsupported structured document"
    );
    let label = base["label"].as_str().context("expected file label")?;
    let target = file(
        &cid(&payload),
        payload.len() as u64,
        label,
        &[source],
        format,
    )?;
    revision.target = validate(&target)?;
    index.publish(store, signer, revision, target, Some(&payload))
}

pub(super) async fn run(store: &mut GraphStore, args: ForkArgs) -> Result<Value> {
    let index = Catalog::load(store, &args.binding)?;
    match args.action {
        ForkAction::Compare { left, right } => index.compare(store, &left, &right),
        ForkAction::Inspect { target } => index.inspect(store, &target),
        ForkAction::Replay { choice } => {
            let obj = store.get(&choice)?;
            let event = verified(&obj, DECISION, &index.anchor)?;
            let child = event["target"]
                .as_str()
                .context("invalid selection target")?;
            ensure!(
                event["proof"] == index.revision(child)?.0,
                "child evidence changed"
            );
            content(store, child)?;
            Ok(json!({"choice":choice, "selection":event}))
        }
        action => {
            let key = id_store::store::load_or_create_keypair(id_core::KEY_FILE).await?;
            let secret = zeroize::Zeroizing::new(key.to_bytes());
            let signer = SigningKey::from_bytes(&secret);
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
            regular_edit(
                store,
                &index,
                &signer,
                i64::try_from(now.as_millis())?,
                action,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_cli::cli::graph::{ForkEdit, ForkIntent};

    #[test]
    fn test_fork_binary_forgery_and_stale_write() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let path = dir.path().join("binary");
        std::fs::write(&path, [0, 0xff])?;
        let root = db.add(&path, "binary", &[], "bytes")?;
        let owner = SigningKey::from_bytes(&[3; 32]);
        let anchor = db.bind_name(&owner, "art", &root, &[], 123)?;
        let start = Catalog::load(&db, &anchor.id)?;
        regular_edit(
            &mut db,
            &start,
            &owner,
            124,
            ForkAction::Start { public: false },
        )?;
        std::fs::write(&path, [1, 0xf1])?;
        let edit = || {
            ForkAction::Create(ForkEdit {
                parent: root.clone(),
                source: path.clone(),
                intent: ForkIntent::default(),
            })
        };
        let scoped = Catalog::load(&db, &anchor.id)?;
        let mut other = GraphStore::open(dir.path(), 0)?;
        other.insert(link(&root, "related", &root, "untrusted", false)?)?;
        assert!(regular_edit(&mut db, &scoped, &owner, 125, edit()).is_err());
        let scoped = Catalog::load(&db, &anchor.id)?;
        let child = regular_edit(&mut db, &scoped, &owner, 126, edit())?;
        let target = child["target"].as_str().context("child")?;
        let proof = db.get(child["proof"].as_str().context("proof")?)?;
        let event = verified(&proof, RECORD, &anchor)?;
        let outsider = SigningKey::from_bytes(&[4; 32]);
        let forged = signed(&outsider, RECORD, &event)?;
        assert!(verified(&forged, RECORD, &anchor).is_err());
        db.insert(forged)?;
        let current = Catalog::load(&db, &anchor.id)?;
        let compared = current.compare(&db, &root, target)?;
        assert_eq!(compared["comparison"], "binary-or-unknown");
        assert!(compared.get("edits").is_none());
        assert_eq!(compared.get("similarity"), Some(&Value::Null));
        let same_binary = current.compare(&db, &root, &root)?;
        assert_eq!(same_binary.get("similarity"), Some(&Value::Null));
        assert!(same_binary.get("edits").is_none());
        assert_eq!(current.revisions.len(), 2);
        let shown = current.inspect(&db, &root)?;
        assert_eq!(shown["children"].as_array().map(Vec::len), Some(1));
        assert_eq!(shown["unverifiedRelated"].as_array().map(Vec::len), Some(1));
        Ok(())
    }
}

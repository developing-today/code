//! Store application: putting a verified ingest somewhere durable
//! (slice 2 of #13787 — the CLI/store application the first slice named
//! as its remainder).
//!
//! The first slice stopped at verification: [`crate::repo::ingest_car`]
//! proves a CAR is the repo its DID document vouches for, and
//! [`crate::manifest::ProvenanceManifest`] records what was proven. This
//! module takes the next step — it *applies* a verified ingest into a
//! record store:
//!
//! - the store is an injected boundary ([`RecordStore`]), the same
//!   pattern this crate uses for its transport ([`crate::resolve::Fetcher`]),
//!   so the leaf crate still depends on no other `id-*` crate and every
//!   application path is testable offline;
//! - records are stored **verbatim**: the exact DAG-CBOR block bytes that
//!   were hash-verified during ingest, plus their decoded [`Value`].
//!   Unknown lexicons stay opaque — application never interprets a
//!   collection's contents (issue open question 2, recommended option);
//! - what is written is driven by [`ProvenanceManifest::diff`] against
//!   the previous ingest's manifest: additions and CID changes are put,
//!   and records that vanished upstream are **deleted from the store** —
//!   the deletion-honouring policy the manifest module documents — never
//!   silently retained;
//! - `rev` monotonicity is enforced by the ingest step against the
//!   previous manifest's `rev`, so re-applying (or rolling back) an
//!   ingest is rejected before the store is touched.
//!
//! Ordering contract: [`apply_ingest`] mutates the store first and only
//! then returns the new manifest. A caller that persists manifests (the
//! file store in [`crate::store_file`] does) must persist the returned
//! manifest *after* a successful apply and discard it on error, so a
//! failed apply never advances the recorded `rev` past what the store
//! actually holds.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::car::CarArchive;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};
use crate::manifest::{ProvenanceManifest, ProvenanceRecord};
use crate::repo;
use crate::resolve::ResolvedIdentity;

/// One record as a store holds it: its repo coordinates, the CID the
/// verified ingest filed it under, the exact verified block bytes, and
/// the decoded DAG-CBOR value (the same bytes, decoded — decoding is
/// total for blocks that passed ingest).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredRecord {
    /// The record's collection (e.g. `app.bsky.feed.post`).
    pub collection: String,
    /// The record's rkey within the collection.
    pub rkey: String,
    /// The record block's CID.
    pub cid: Cid,
    /// The exact DAG-CBOR block bytes from the verified CAR.
    pub bytes: Vec<u8>,
    /// The decoded record value.
    pub value: Value,
}

/// The store boundary an ingest is applied into. Implementations key
/// records by `(did, collection, rkey)`; a DID's records are one repo's
/// mirror, and different DIDs never share a key.
pub trait RecordStore {
    /// Store `record` under `did`, replacing any record with the same
    /// collection/rkey (a CID change is a replace).
    ///
    /// # Errors
    /// Returns [`Error::Store`] on a backend failure.
    fn put_record(&mut self, did: &str, record: &StoredRecord) -> Result<()>;

    /// Remove the record named by `(did, collection, rkey)`. Removing a
    /// record the store does not hold is not an error: deletion marks
    /// are applied for records a partial earlier apply may never have
    /// written.
    ///
    /// # Errors
    /// Returns [`Error::Store`] on a backend failure.
    fn delete_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<()>;

    /// The record stored under `(did, collection, rkey)`, if any.
    ///
    /// # Errors
    /// Returns [`Error::Store`] on a backend failure.
    fn get_record(&self, did: &str, collection: &str, rkey: &str) -> Result<Option<StoredRecord>>;

    /// Every record stored for `did`, sorted by (collection, rkey).
    ///
    /// # Errors
    /// Returns [`Error::Store`] on a backend failure.
    fn list_records(&self, did: &str) -> Result<Vec<StoredRecord>>;
}

/// What one [`apply_ingest`] did to the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    /// Records written (additions and CID changes).
    pub put: usize,
    /// Records removed because they vanished upstream (deletion marks).
    pub deleted: usize,
    /// Live records whose CID did not change and were not rewritten.
    pub unchanged: usize,
    /// The diff that was applied, in the order it was applied (sorted by
    /// (collection, rkey), deletion marks included).
    pub changes: Vec<ProvenanceRecord>,
}

/// The outcome of a successful apply: the manifest to persist as the
/// new previous-manifest, and the report of what changed.
#[derive(Debug, Clone)]
pub struct ApplyOutcome {
    /// Provenance of the ingest that was applied.
    pub manifest: ProvenanceManifest,
    /// What the apply wrote and removed.
    pub report: ApplyReport,
}

/// Verify `car_bytes` as `identity`'s repo and apply it into `store`.
///
/// `previous` is the manifest of the last ingest applied for this DID
/// (or `None` for a first ingest): it supplies the `rev` the new commit
/// must strictly follow and the record set the new manifest is diffed
/// against. On any error — verification failure, `rev` regression, or a
/// store failure partway — the error identifies the failed step; the
/// store may hold a prefix of the changes in the last case, which is
/// safe to retry because re-applying the same CAR against the *old*
/// manifest replays the full diff (puts are replaces, deletes are
/// idempotent).
///
/// # Errors
/// Returns the ingest error for an unverifiable CAR, [`Error::Store`]
/// if `previous` names a different DID or the store fails.
pub fn apply_ingest(
    store: &mut dyn RecordStore,
    identity: &ResolvedIdentity,
    car_bytes: &[u8],
    previous: Option<&ProvenanceManifest>,
) -> Result<ApplyOutcome> {
    apply_ingest_with_inventory(store, identity, car_bytes, previous, None, &[])
}

/// File stores keep current CID inventory distinct from verified provenance.
/// Only `previous` supplies the revision floor; `inventory` supplies the diff.
pub(crate) fn apply_ingest_with_inventory(
    store: &mut dyn RecordStore,
    identity: &ResolvedIdentity,
    car_bytes: &[u8],
    previous: Option<&ProvenanceManifest>,
    inventory: Option<&[ProvenanceRecord]>,
    repair: &[(String, String)],
) -> Result<ApplyOutcome> {
    if let Some(prev) = previous {
        if prev.did != identity.did {
            return Err(Error::Store(format!(
                "previous manifest is for {}, not {}",
                prev.did, identity.did
            )));
        }
    }
    let prev_rev = previous.map(|m| m.rev.as_str());
    let verified = repo::ingest_car(car_bytes, &identity.did, &identity.repo_key, prev_rev)?;
    let manifest = ProvenanceManifest::from_ingest(identity, &verified);
    let mut changes = if let Some(records) = inventory {
        // This temporary diff baseline is never persisted as provenance.
        let mut baseline = manifest.clone();
        baseline.records = records.to_vec();
        baseline.diff(&manifest)
    } else {
        match previous {
            Some(prev) => prev.diff(&manifest),
            None => manifest.records.clone(),
        }
    };

    // Damaged files require a verified put even when metadata says their CID
    // is unchanged. Keep the original baseline CIDs for deletion reports.
    for record in &manifest.records {
        if repair
            .iter()
            .any(|(collection, rkey)| collection == &record.collection && rkey == &record.rkey)
            && !changes
                .iter()
                .any(|change| change.collection == record.collection && change.rkey == record.rkey)
        {
            changes.push(record.clone());
        }
    }
    changes.sort_by(|a, b| (&a.collection, &a.rkey).cmp(&(&b.collection, &b.rkey)));

    // The CAR was fully verified by ingest_car; re-reading it here only
    // recovers the block bytes behind the verified CIDs.
    let car = CarArchive::read(car_bytes)?;
    let mut put = 0usize;
    let mut deleted = 0usize;
    for change in &changes {
        if change.deleted {
            store.delete_record(&identity.did, &change.collection, &change.rkey)?;
            deleted += 1;
            continue;
        }
        let bytes = car.block(&change.cid).ok_or_else(|| {
            Error::Missing(format!(
                "record block {} for {}/{} absent from CAR",
                change.cid, change.collection, change.rkey
            ))
        })?;
        let value = Value::decode_exact(bytes).map_err(|e| {
            Error::Store(format!(
                "record block {} for {}/{} does not decode: {e}",
                change.cid, change.collection, change.rkey
            ))
        })?;
        store.put_record(
            &identity.did,
            &StoredRecord {
                collection: change.collection.clone(),
                rkey: change.rkey.clone(),
                cid: change.cid,
                bytes: bytes.to_vec(),
                value,
            },
        )?;
        put += 1;
    }
    let live = manifest.records.iter().filter(|r| !r.deleted).count();
    Ok(ApplyOutcome {
        manifest,
        report: ApplyReport {
            put,
            deleted,
            unchanged: live - put,
            changes,
        },
    })
}

/// Render a DAG-CBOR [`Value`] as JSON for display (the `show` side of
/// the CLI surface). The mapping follows the atproto JSON conventions:
/// CID links become `{"$link": "<cid>"}`, byte strings become
/// `{"$bytes": "<base64>"}`, and floats that JSON cannot represent
/// (NaN, infinities — never present in hashed atproto structures)
/// become `null`.
#[must_use]
pub fn value_to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => Json::Number((*n).into()),
        Value::Float(f) => serde_json::Number::from_f64(*f).map_or(Json::Null, Json::Number),
        Value::Bytes(bytes) => {
            serde_json::json!({ "$bytes": data_encoding::BASE64.encode(bytes) })
        }
        Value::Text(text) => Json::String(text.clone()),
        Value::Array(items) => Json::Array(items.iter().map(value_to_json).collect()),
        Value::Map(entries) => Json::Object(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect(),
        ),
        Value::Link(cid) => serde_json::json!({ "$link": cid.to_string() }),
    }
}

/// An in-memory [`RecordStore`]: the reference implementation of the
/// store contract, and the store offline tests and embedders without a
/// persistence need apply into.
#[derive(Debug, Default)]
pub struct MemoryRecordStore {
    records: BTreeMap<(String, String, String), StoredRecord>,
}

impl MemoryRecordStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl RecordStore for MemoryRecordStore {
    fn put_record(&mut self, did: &str, record: &StoredRecord) -> Result<()> {
        self.records.insert(
            (
                did.to_string(),
                record.collection.clone(),
                record.rkey.clone(),
            ),
            record.clone(),
        );
        Ok(())
    }

    fn delete_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<()> {
        self.records
            .remove(&(did.to_string(), collection.to_string(), rkey.to_string()));
        Ok(())
    }

    fn get_record(&self, did: &str, collection: &str, rkey: &str) -> Result<Option<StoredRecord>> {
        Ok(self
            .records
            .get(&(did.to_string(), collection.to_string(), rkey.to_string()))
            .cloned())
    }

    fn list_records(&self, did: &str) -> Result<Vec<StoredRecord>> {
        Ok(self
            .records
            .iter()
            .filter(|((d, _, _), _)| d == did)
            .map(|(_, record)| record.clone())
            .collect())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ecdsa::signature::hazmat::PrehashSigner;
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::car::CarArchive;
    use crate::did::{AtprotoKey, DidDocument};
    use crate::mst::key_depth;

    const DID: &str = "did:plc:applysubject";
    const REV1: &str = "3jzfcijpj2z2a";
    const REV2: &str = "3jzfcijpj2z2b";

    fn identity(key: AtprotoKey) -> ResolvedIdentity {
        ResolvedIdentity {
            did: DID.to_string(),
            document: DidDocument {
                id: DID.to_string(),
                also_known_as: vec!["at://alice.example.com".to_string()],
                verification_methods: Vec::new(),
                services: Vec::new(),
            },
            repo_key: key,
            pds_endpoint: "https://pds.example.com".to_string(),
        }
    }

    /// Build a signed repo CAR holding `texts` as `app.bsky.feed.post`
    /// records at MST layer 0 (the repo.rs fixture pattern, parameterised
    /// by rev and record set so two successive ingests can be built).
    fn build_car(
        sk: &p256::ecdsa::SigningKey,
        rev: &str,
        texts: &[&str],
    ) -> (Vec<u8>, BTreeMap<String, Cid>) {
        let mut keys = Vec::new();
        let mut i = 0u32;
        while keys.len() < texts.len() {
            let candidate = format!("app.bsky.feed.post/rec{i}");
            if key_depth(&candidate) == 0 {
                keys.push(candidate);
            }
            i += 1;
        }
        keys.sort();

        let mut blocks: Vec<(Cid, Vec<u8>)> = Vec::new();
        let mut records = BTreeMap::new();
        for (key, text) in keys.iter().zip(texts) {
            let record = Value::Map(vec![
                (
                    "$type".to_string(),
                    Value::Text("app.bsky.feed.post".to_string()),
                ),
                ("text".to_string(), Value::Text((*text).to_string())),
            ]);
            let record_bytes = record.encode_canonical().unwrap();
            let record_cid = Cid::for_bytes(&record_bytes);
            blocks.push((record_cid, record_bytes));
            records.insert(key.clone(), record_cid);
        }

        let mut prev = String::new();
        let mut entries = Vec::new();
        for key in &keys {
            let mut prefix = 0usize;
            while prefix < prev.len()
                && prefix < key.len()
                && prev.as_bytes()[prefix] == key.as_bytes()[prefix]
            {
                prefix += 1;
            }
            entries.push(Value::Map(vec![
                ("p".to_string(), Value::Int(prefix as i64)),
                (
                    "k".to_string(),
                    Value::Bytes(key.as_bytes()[prefix..].to_vec()),
                ),
                ("v".to_string(), Value::Link(records[key])),
                ("t".to_string(), Value::Null),
            ]));
            prev = key.clone();
        }
        let node = Value::Map(vec![
            ("l".to_string(), Value::Null),
            ("e".to_string(), Value::Array(entries)),
        ]);
        let node_bytes = node.encode_canonical().unwrap();
        let node_cid = Cid::for_bytes(&node_bytes);
        blocks.push((node_cid, node_bytes));

        let unsigned = Value::Map(vec![
            ("data".to_string(), Value::Link(node_cid)),
            ("did".to_string(), Value::Text(DID.to_string())),
            ("prev".to_string(), Value::Null),
            ("rev".to_string(), Value::Text(rev.to_string())),
            ("version".to_string(), Value::Int(3)),
        ]);
        let digest: [u8; 32] = Sha256::digest(unsigned.encode_canonical().unwrap()).into();
        let raw_sig: p256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
        // atproto requires low-S signatures; normalise the fixture's.
        let sig = raw_sig.normalize_s();
        let commit = Value::Map(vec![
            ("data".to_string(), Value::Link(node_cid)),
            ("did".to_string(), Value::Text(DID.to_string())),
            ("prev".to_string(), Value::Null),
            ("rev".to_string(), Value::Text(rev.to_string())),
            ("sig".to_string(), Value::Bytes(sig.to_bytes().to_vec())),
            ("version".to_string(), Value::Int(3)),
        ]);
        let commit_bytes = commit.encode_canonical().unwrap();
        let commit_cid = Cid::for_bytes(&commit_bytes);
        blocks.push((commit_cid, commit_bytes));

        (CarArchive::write(&[commit_cid], &blocks).unwrap(), records)
    }

    fn key_and_signer() -> (AtprotoKey, p256::ecdsa::SigningKey) {
        let sk = p256::ecdsa::SigningKey::from_slice(&[11u8; 32]).unwrap();
        let compressed = sk.verifying_key().to_sec1_point(true);
        let mut key_bytes = [0u8; 33];
        key_bytes.copy_from_slice(compressed.as_bytes());
        (AtprotoKey::P256(key_bytes), sk)
    }

    /// Oracle: a first apply puts every record, verbatim — the bytes in
    /// the store hash to the manifest CID and decode to the record that
    /// was signed into the repo.
    #[test]
    fn first_apply_puts_every_record_verbatim() {
        let (key, sk) = key_and_signer();
        let id = identity(key);
        let (car, records) = build_car(&sk, REV1, &["one", "two", "three"]);
        let mut store = MemoryRecordStore::new();
        let outcome = apply_ingest(&mut store, &id, &car, None).unwrap();
        assert_eq!(outcome.report.put, 3);
        assert_eq!(outcome.report.deleted, 0);
        assert_eq!(outcome.report.unchanged, 0);
        assert_eq!(outcome.manifest.rev, REV1);

        let stored = store.list_records(DID).unwrap();
        assert_eq!(stored.len(), 3);
        for record in &stored {
            let key = format!("{}/{}", record.collection, record.rkey);
            assert_eq!(records[&key], record.cid);
            assert_eq!(Cid::for_bytes(&record.bytes), record.cid);
        }
        let texts: Vec<&str> = stored
            .iter()
            .map(|r| r.value.get("text").unwrap().as_text().unwrap())
            .collect();
        assert_eq!(texts, vec!["one", "two", "three"]);
    }

    /// Oracle: a second apply at a following rev writes only the diff —
    /// the changed record is replaced, the vanished record is deleted
    /// from the store (not merely marked), the untouched record is not
    /// rewritten — and re-applying either CAR against the new manifest
    /// is a rev regression that leaves the store untouched.
    #[test]
    fn second_apply_puts_changes_and_deletes_vanished() {
        let (key, sk) = key_and_signer();
        let id = identity(key);
        let (car1, _) = build_car(&sk, REV1, &["one", "two", "three"]);
        // Same key search order: rec set is the first three layer-0 keys;
        // the second repo keeps key 1, changes key 2's text, drops key 3.
        let (car2, _) = build_car(&sk, REV2, &["one", "two-changed"]);
        let mut store = MemoryRecordStore::new();
        let first = apply_ingest(&mut store, &id, &car1, None).unwrap();
        let second = apply_ingest(&mut store, &id, &car2, Some(&first.manifest)).unwrap();
        assert_eq!(second.report.put, 1);
        assert_eq!(second.report.deleted, 1);
        assert_eq!(second.report.unchanged, 1);
        assert!(second.report.changes.iter().any(|c| c.deleted));

        let stored = store.list_records(DID).unwrap();
        assert_eq!(stored.len(), 2);
        let texts: Vec<&str> = stored
            .iter()
            .map(|r| r.value.get("text").unwrap().as_text().unwrap())
            .collect();
        assert_eq!(texts, vec!["one", "two-changed"]);

        // Rev regression: neither CAR may be applied over REV2's manifest.
        for car in [&car1, &car2] {
            assert!(matches!(
                apply_ingest(&mut store, &id, car, Some(&second.manifest)),
                Err(Error::RevRegression { .. })
            ));
        }
        assert_eq!(store.list_records(DID).unwrap().len(), 2);
    }

    /// Oracle: a previous manifest for another DID is refused before any
    /// verification or store write.
    #[test]
    fn apply_refuses_a_previous_manifest_for_another_did() {
        let (key, sk) = key_and_signer();
        let id = identity(key);
        let (car, _) = build_car(&sk, REV1, &["one"]);
        let mut foreign =
            ProvenanceManifest::from_ingest(&id, &repo::ingest_car(&car, DID, &key, None).unwrap());
        foreign.did = "did:plc:someoneelse".to_string();
        let mut store = MemoryRecordStore::new();
        assert!(matches!(
            apply_ingest(&mut store, &id, &car, Some(&foreign)),
            Err(Error::Store(_))
        ));
        assert!(store.list_records(DID).unwrap().is_empty());
    }

    /// Oracle: the JSON rendering follows the atproto conventions for
    /// links and byte strings and passes ordinary values through.
    #[test]
    fn value_to_json_uses_atproto_conventions() {
        let cid = Cid::for_bytes(b"target");
        let value = Value::Map(vec![
            ("text".to_string(), Value::Text("hi".to_string())),
            ("n".to_string(), Value::Int(-3)),
            ("blob".to_string(), Value::Bytes(vec![1, 2, 3])),
            ("ref".to_string(), Value::Link(cid)),
        ]);
        let json = value_to_json(&value);
        assert_eq!(json["text"], "hi");
        assert_eq!(json["n"], -3);
        assert_eq!(json["blob"]["$bytes"], "AQID");
        assert_eq!(json["ref"]["$link"], cid.to_string());
    }
}

//! The file-backed record store: where an applied ingest lives on
//! disk (slice 2 of #13787).
//!
//! Layout under the store root, one directory per DID:
//!
//! ```text
//! <root>/<did>/manifest.json            the last applied ingest's provenance manifest
//! <root>/<did>/inventory.json           current mirror CIDs, not verified provenance
//! <root>/<did>/follow-progress.json     live-follow progress (rev + resume cursors), not verified provenance
//! <root>/<did>/<collection>/<rkey>.cbor the record's exact CID-checked DAG-CBOR bytes
//! <root>/<did>/blobs/<cid>              a fetched blob's exact bytes, named by its CID
//! ```
//!
//! `manifest.json` records the last verified snapshot. `inventory.json`
//! records current mirror coordinates and expected CIDs, including CID-checked
//! live mutations that are NOT commit-signature/MST verified. Legacy stores
//! without inventory fall back to the snapshot manifest. Full CAR application
//! verifies revision against the snapshot, but diffs against current inventory.
//! JSON publication uses temporary write + rename; record and JSON changes
//! are not a multi-file transaction. Interrupted/failed applies may need retry.
//! Listings recompute record CIDs and report missing/corrupted files.
//!
//! Path components are sanitised (`:` and friends become `_`): DIDs,
//! collections and rkeys are all drawn from alphabets where the
//! sanitisation is injective for valid values (a DID's `:` separators
//! are structural and identical for every DID of a method), and the
//! inventory — not the directory listing — is the authoritative current
//! record set. The signed manifest is historical provenance, not a claim
//! that live-derived records were part of that verified snapshot.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::apply::{ApplyOutcome, RecordStore, StoredRecord, apply_ingest_with_inventory};
use crate::blobs::BlobStore;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};
use crate::live::LiveFollowProgress;
use crate::manifest::{ProvenanceManifest, ProvenanceRecord};
use crate::resolve::ResolvedIdentity;

/// Current CID-checked mirror coordinates, not signed snapshot provenance.
#[derive(Debug, Serialize, Deserialize)]
struct CurrentInventory {
    did: String,
    records: Vec<ProvenanceRecord>,
}

/// A [`RecordStore`] persisted as plain files under one root directory.
#[derive(Debug, Clone)]
pub struct FileRecordStore {
    root: PathBuf,
}

impl FileRecordStore {
    /// Open the store at `root`, creating the directory if needed.
    ///
    /// # Errors
    /// Returns [`Error::Store`] if the root cannot be created.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(|e| {
            Error::Store(format!("cannot create store root {}: {e}", root.display()))
        })?;
        Ok(Self { root })
    }

    /// The store root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn did_dir(&self, did: &str) -> PathBuf {
        self.root.join(sanitise(did))
    }

    fn manifest_path(&self, did: &str) -> PathBuf {
        self.did_dir(did).join("manifest.json")
    }

    fn load_inventory(&self, did: &str) -> Result<CurrentInventory> {
        let path = self.did_dir(did).join("inventory.json");
        if !path.exists() {
            // Backwards compatibility: untouched snapshot-only stores have no
            // mutable inventory. Never derive expected CIDs from record files.
            return Ok(CurrentInventory {
                did: did.to_string(),
                records: self.load_manifest(did)?.map_or_else(Vec::new, |m| {
                    m.records.into_iter().filter(|r| !r.deleted).collect()
                }),
            });
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read inventory {}: {e}", path.display())))?;
        let inventory: CurrentInventory = serde_json::from_slice(&bytes)
            .map_err(|e| Error::Store(format!("invalid inventory {}: {e}", path.display())))?;
        if inventory.did != did {
            return Err(Error::Store(format!(
                "inventory is for {}, not {did}",
                inventory.did
            )));
        }
        if inventory.records.iter().any(|r| r.deleted)
            || inventory.records.windows(2).any(|pair| {
                (&pair[0].collection, &pair[0].rkey) >= (&pair[1].collection, &pair[1].rkey)
            })
        {
            return Err(Error::Store(
                "inventory must contain sorted unique live records".into(),
            ));
        }
        Ok(inventory)
    }

    fn save_inventory(&self, inventory: &CurrentInventory) -> Result<()> {
        let dir = self.did_dir(&inventory.did);
        fs::create_dir_all(&dir)
            .map_err(|e| Error::Store(format!("cannot create {}: {e}", dir.display())))?;
        let path = dir.join("inventory.json");
        let tmp = dir.join("inventory.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(inventory)?)
            .map_err(|e| Error::Store(format!("cannot write {}: {e}", tmp.display())))?;
        fs::rename(&tmp, &path)
            .map_err(|e| Error::Store(format!("cannot publish {}: {e}", path.display())))?;
        Ok(())
    }

    fn record_path(&self, did: &str, collection: &str, rkey: &str) -> PathBuf {
        self.did_dir(did)
            .join(sanitise(collection))
            .join(format!("{}.cbor", sanitise(rkey)))
    }

    fn blob_path(&self, did: &str, cid: &Cid) -> PathBuf {
        // A CID's string form is base32/base58 alphanumerics — already
        // a safe single path component, and self-describing on disk.
        self.did_dir(did).join("blobs").join(cid.to_string())
    }

    /// The manifest of the last ingest applied for `did`, if any.
    ///
    /// # Errors
    /// Returns [`Error::Store`] if a manifest file exists but cannot be
    /// read or parsed.
    pub fn load_manifest(&self, did: &str) -> Result<Option<ProvenanceManifest>> {
        let path = self.manifest_path(did);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read manifest {}: {e}", path.display())))?;
        let manifest: ProvenanceManifest = serde_json::from_slice(&bytes).map_err(|e| {
            Error::Store(format!(
                "manifest {} is not valid JSON: {e}",
                path.display()
            ))
        })?;
        if manifest.did != did {
            return Err(Error::Store(format!(
                "manifest {} is for {}, not {did}",
                path.display(),
                manifest.did
            )));
        }
        Ok(Some(manifest))
    }

    /// Persist `manifest` as the last-applied ingest for its DID,
    /// atomically (temporary file + rename in the same directory).
    ///
    /// # Errors
    /// Returns [`Error::Store`] on any filesystem failure.
    pub fn save_manifest(&self, manifest: &ProvenanceManifest) -> Result<()> {
        let dir = self.did_dir(&manifest.did);
        fs::create_dir_all(&dir).map_err(|e| {
            Error::Store(format!(
                "cannot create DID directory {}: {e}",
                dir.display()
            ))
        })?;
        let json = serde_json::to_string_pretty(manifest)?;
        let tmp = dir.join("manifest.json.tmp");
        fs::write(&tmp, json)
            .map_err(|e| Error::Store(format!("cannot write {}: {e}", tmp.display())))?;
        let path = self.manifest_path(&manifest.did);
        fs::rename(&tmp, &path).map_err(|e| {
            Error::Store(format!(
                "cannot rename {} over {}: {e}",
                tmp.display(),
                path.display()
            ))
        })?;
        Ok(())
    }

    fn follow_progress_path(&self, did: &str) -> PathBuf {
        self.did_dir(did).join("follow-progress.json")
    }

    /// The live-follow progress persisted for `did`, if any: the
    /// ordering boundary earlier `follow` invocations checkpointed,
    /// kept separately from the verified snapshot manifest.
    ///
    /// # Errors
    /// Returns [`Error::Store`] if a progress file exists but cannot
    /// be read or parsed, or names another DID — a corrupt checkpoint
    /// fails closed rather than silently reseeding the follow.
    pub fn load_follow_progress(&self, did: &str) -> Result<Option<LiveFollowProgress>> {
        let path = self.follow_progress_path(did);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read {}: {e}", path.display())))?;
        let progress: LiveFollowProgress = serde_json::from_slice(&bytes).map_err(|e| {
            Error::Store(format!(
                "follow progress {} is not valid JSON: {e}",
                path.display()
            ))
        })?;
        if progress.did != did {
            return Err(Error::Store(format!(
                "follow progress {} is for {}, not {did}",
                path.display(),
                progress.did
            )));
        }
        Ok(Some(progress))
    }

    /// Persist live-follow `progress`, atomically (temporary file +
    /// rename in the same directory). Callers checkpoint only after
    /// the event's store mutations have succeeded, so the persisted
    /// boundary never runs ahead of applied data.
    ///
    /// # Errors
    /// Returns [`Error::Store`] on any filesystem failure.
    pub fn save_follow_progress(&self, progress: &LiveFollowProgress) -> Result<()> {
        let dir = self.did_dir(&progress.did);
        fs::create_dir_all(&dir).map_err(|e| {
            Error::Store(format!(
                "cannot create DID directory {}: {e}",
                dir.display()
            ))
        })?;
        let json = serde_json::to_string_pretty(progress)?;
        let tmp = dir.join("follow-progress.json.tmp");
        fs::write(&tmp, json)
            .map_err(|e| Error::Store(format!("cannot write {}: {e}", tmp.display())))?;
        let path = self.follow_progress_path(&progress.did);
        fs::rename(&tmp, &path).map_err(|e| {
            Error::Store(format!(
                "cannot rename {} over {}: {e}",
                tmp.display(),
                path.display()
            ))
        })?;
        Ok(())
    }

    /// Verify and apply a repo CAR for `identity` into this store,
    /// diffing against current inventory and persisting the inventory and
    /// verified manifest on success. This is the slice-2 pipeline in one call:
    /// resolve (done by the caller) → verify → apply → persist.
    ///
    /// # Errors
    /// Returns the ingest error for an unverifiable CAR or `rev`
    /// regression, and [`Error::Store`] for persistence failures. On
    /// error the stored manifest is unchanged, so the same CAR can be
    /// retried once the failure is fixed.
    pub fn apply_car(
        &mut self,
        identity: &ResolvedIdentity,
        car_bytes: &[u8],
    ) -> Result<ApplyOutcome> {
        let previous = self.load_manifest(&identity.did)?;
        let inventory = self.load_inventory(&identity.did)?;
        let mut repair = Vec::new();
        // A failed earlier mutation may have changed a file without publishing
        // inventory. Never skip a CAR put merely because metadata says its CID
        // is unchanged: force restoration when bytes are missing or mismatched.
        for record in &inventory.records {
            let path = self.record_path(&identity.did, &record.collection, &record.rkey);
            let actual = match fs::read(&path) {
                Ok(bytes) => Some(Cid::for_bytes(&bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(Error::Store(format!("cannot read {}: {e}", path.display()))),
            };
            if actual != Some(record.cid) {
                repair.push((record.collection.clone(), record.rkey.clone()));
            }
        }
        // Full snapshots publish inventory once, not once per record. Live
        // mutations still publish immediately through RecordStore below.
        let outcome = apply_ingest_with_inventory(
            &mut FileMutationBatch(self),
            identity,
            car_bytes,
            previous.as_ref(),
            Some(&inventory.records),
            &repair,
        )?;
        self.save_inventory(&CurrentInventory {
            did: identity.did.clone(),
            records: outcome.manifest.records.clone(),
        })?;
        self.save_manifest(&outcome.manifest)?;
        Ok(outcome)
    }

    fn write_record_file(&self, did: &str, record: &StoredRecord) -> Result<()> {
        let path = self.record_path(did, &record.collection, &record.rkey);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                Error::Store(format!(
                    "cannot create record directory {}: {e}",
                    parent.display()
                ))
            })?;
        }
        fs::write(&path, &record.bytes)
            .map_err(|e| Error::Store(format!("cannot write record {}: {e}", path.display())))
    }

    fn delete_record_file(&self, did: &str, collection: &str, rkey: &str) -> Result<()> {
        let path = self.record_path(did, collection, rkey);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::Store(format!(
                "cannot delete record {}: {e}",
                path.display()
            ))),
        }
    }
}

/// A verified CAR batch writes files without repeatedly rewriting the whole
/// inventory. The owner publishes the complete inventory once on success.
struct FileMutationBatch<'a>(&'a mut FileRecordStore);

impl RecordStore for FileMutationBatch<'_> {
    fn put_record(&mut self, did: &str, record: &StoredRecord) -> Result<()> {
        self.0.write_record_file(did, record)
    }

    fn delete_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<()> {
        self.0.delete_record_file(did, collection, rkey)
    }

    fn get_record(&self, did: &str, collection: &str, rkey: &str) -> Result<Option<StoredRecord>> {
        self.0.get_record(did, collection, rkey)
    }

    fn list_records(&self, did: &str) -> Result<Vec<StoredRecord>> {
        self.0.list_records(did)
    }
}

impl RecordStore for FileRecordStore {
    fn put_record(&mut self, did: &str, record: &StoredRecord) -> Result<()> {
        if Cid::for_bytes(&record.bytes) != record.cid {
            return Err(Error::Store(
                "record bytes do not match supplied CID".into(),
            ));
        }
        let mut inventory = self.load_inventory(did)?;
        inventory
            .records
            .retain(|r| r.collection != record.collection || r.rkey != record.rkey);
        inventory.records.push(ProvenanceRecord {
            collection: record.collection.clone(),
            rkey: record.rkey.clone(),
            cid: record.cid,
            deleted: false,
        });
        inventory
            .records
            .sort_by(|a, b| (&a.collection, &a.rkey).cmp(&(&b.collection, &b.rkey)));
        self.write_record_file(did, record)?;
        self.save_inventory(&inventory)
    }

    fn delete_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<()> {
        let mut inventory = self.load_inventory(did)?;
        inventory
            .records
            .retain(|r| r.collection != collection || r.rkey != rkey);
        self.delete_record_file(did, collection, rkey)?;
        self.save_inventory(&inventory)
    }

    fn get_record(&self, did: &str, collection: &str, rkey: &str) -> Result<Option<StoredRecord>> {
        let path = self.record_path(did, collection, rkey);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Store(format!("cannot read record {}: {e}", path.display())))?;
        let cid = Cid::for_bytes(&bytes);
        let value = Value::decode_exact(&bytes)
            .map_err(|e| Error::Store(format!("record {} does not decode: {e}", path.display())))?;
        Ok(Some(StoredRecord {
            collection: collection.to_string(),
            rkey: rkey.to_string(),
            cid,
            bytes,
            value,
        }))
    }

    fn list_records(&self, did: &str) -> Result<Vec<StoredRecord>> {
        // Current mirror CIDs are authoritative for listing; the signed
        // manifest remains unchanged historical provenance after live ops.
        let inventory = self.load_inventory(did)?;
        let mut records = Vec::new();
        for record in &inventory.records {
            if record.deleted {
                continue;
            }
            let stored = self
                .get_record(did, &record.collection, &record.rkey)?
                .ok_or_else(|| {
                    Error::Store(format!(
                        "inventory lists {}/{} but its record file is missing",
                        record.collection, record.rkey
                    ))
                })?;
            if stored.cid != record.cid {
                return Err(Error::Store(format!(
                    "record file for {}/{} hashes to {}, inventory says {}",
                    record.collection, record.rkey, stored.cid, record.cid
                )));
            }
            records.push(stored);
        }
        Ok(records)
    }
}

impl BlobStore for FileRecordStore {
    fn put_blob(&mut self, did: &str, cid: &Cid, bytes: &[u8]) -> Result<()> {
        // The CID is the content address: refuse bytes that do not
        // hash to it under its own codec (raw 0x55 for blob CIDs per
        // the AT Protocol blob spec), so the blob directory can never
        // hold a blob under a name its bytes do not earn.
        if !cid.verify_bytes(bytes) {
            let actual = Cid::for_bytes_as(cid.codec(), bytes);
            return Err(Error::Blob(format!(
                "refusing to store bytes hashing to {actual} under blob {cid}"
            )));
        }
        let path = self.blob_path(did, cid);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                Error::Blob(format!(
                    "cannot create blob directory {}: {e}",
                    parent.display()
                ))
            })?;
        }
        fs::write(&path, bytes)
            .map_err(|e| Error::Blob(format!("cannot write blob {}: {e}", path.display())))?;
        Ok(())
    }

    fn get_blob(&self, did: &str, cid: &Cid) -> Result<Option<Vec<u8>>> {
        let path = self.blob_path(did, cid);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)
            .map_err(|e| Error::Blob(format!("cannot read blob {}: {e}", path.display())))?;
        if !cid.verify_bytes(&bytes) {
            return Err(Error::Blob(format!(
                "blob file {} does not hash to {cid}",
                path.display()
            )));
        }
        Ok(Some(bytes))
    }
}

/// Map a DID / collection / rkey to a single safe path component:
/// `[A-Za-z0-9._-]` pass through, everything else becomes `_`.
fn sanitise(component: &str) -> String {
    component
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn sanitise_maps_dids_and_keeps_collections() {
        assert_eq!(sanitise("did:plc:abc123"), "did_plc_abc123");
        assert_eq!(sanitise("app.bsky.feed.post"), "app.bsky.feed.post");
        assert_eq!(sanitise("a/b\\c"), "a_b_c");
    }

    /// Oracle: manifest save/load round-trips through a fresh store
    /// handle (the restart case), a manifest for another DID is
    /// refused, and a missing manifest is `None`, not an error.
    #[test]
    fn manifest_roundtrips_and_binds_to_its_did() {
        let dir = tempfile_dir("manifest");
        let store = FileRecordStore::open(&dir).unwrap();
        assert!(store.load_manifest("did:plc:subject").unwrap().is_none());

        let manifest = ProvenanceManifest {
            did: "did:plc:subject".to_string(),
            handle: Some("alice.example.com".to_string()),
            pds_endpoint: "https://pds.example.com".to_string(),
            repo_key: "did:key:ztest".to_string(),
            commit_cid: Cid::for_bytes(b"commit"),
            data_cid: Cid::for_bytes(b"data"),
            rev: "3jzfcijpj2z2a".to_string(),
            records: Vec::new(),
        };
        store.save_manifest(&manifest).unwrap();

        let reopened = FileRecordStore::open(&dir).unwrap();
        assert_eq!(
            reopened.load_manifest("did:plc:subject").unwrap(),
            Some(manifest)
        );
        assert!(
            reopened.load_manifest("did:plc:other").unwrap().is_none(),
            "another DID has no manifest in this store"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Oracle: record put/get/delete through the file store returns the
    /// exact bytes written, and get after delete is `None`.
    #[test]
    fn record_files_roundtrip() {
        let dir = tempfile_dir("records");
        let mut store = FileRecordStore::open(&dir).unwrap();
        let value = Value::Map(vec![("text".to_string(), Value::Text("hi".to_string()))]);
        let bytes = value.encode_canonical().unwrap();
        let record = StoredRecord {
            collection: "app.bsky.feed.post".to_string(),
            rkey: "3jzfcijpj2z2a".to_string(),
            cid: Cid::for_bytes(&bytes),
            bytes,
            value,
        };
        store.put_record("did:plc:subject", &record).unwrap();
        let back = store
            .get_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap()
            .unwrap();
        assert_eq!(back, record);
        store
            .delete_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap();
        assert!(
            store
                .get_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
                .unwrap()
                .is_none()
        );
        // Deleting again is not an error (idempotent deletion marks).
        store
            .delete_record("did:plc:subject", "app.bsky.feed.post", "3jzfcijpj2z2a")
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Oracle: expected CIDs come from persisted metadata, never from the
    /// bytes being checked; malformed/wrong-DID inventories fail closed.
    #[test]
    fn inventory_rejects_tampering_and_foreign_metadata() {
        let dir = tempfile_dir("inventory-tamper");
        let did = "did:plc:subject";
        let mut store = FileRecordStore::open(&dir).unwrap();
        let value = Value::Text("original".into());
        let bytes = value.encode_canonical().unwrap();
        let mut record = StoredRecord {
            collection: "app.bsky.feed.post".into(),
            rkey: "a".into(),
            cid: Cid::for_bytes(&bytes),
            bytes,
            value,
        };
        store.put_record(did, &record).unwrap();
        let inventory_path = store.did_dir(did).join("inventory.json");
        let good = fs::read(&inventory_path).unwrap();
        record.cid = Cid::for_bytes(b"forged");
        assert!(store.put_record(did, &record).is_err());
        assert_eq!(fs::read(&inventory_path).unwrap(), good);
        assert_eq!(store.list_records(did).unwrap().len(), 1);
        let path = store.record_path(did, &record.collection, &record.rkey);
        fs::write(
            &path,
            Value::Text("swapped".into()).encode_canonical().unwrap(),
        )
        .unwrap();
        assert!(
            store
                .list_records(did)
                .unwrap_err()
                .to_string()
                .contains("hashes to")
        );
        fs::remove_file(&path).unwrap();
        assert!(
            store
                .list_records(did)
                .unwrap_err()
                .to_string()
                .contains("missing")
        );
        fs::write(&inventory_path, b"not JSON").unwrap();
        assert!(store.list_records(did).is_err());
        let mut foreign: CurrentInventory = serde_json::from_slice(&good).unwrap();
        foreign.did = "did:plc:other".into();
        fs::write(&inventory_path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        assert!(
            store
                .list_records(did)
                .unwrap_err()
                .to_string()
                .contains("not did:plc:subject")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Oracle: the AT Protocol blob specification — blob CIDs are raw
    /// (0x55), so the file blob store round-trips bytes under a raw CID
    /// (verified under the raw codec, not dag-cbor), and still refuses
    /// bytes that do not hash to the CID they are filed under.
    #[test]
    fn file_blob_store_roundtrips_raw_cid_blobs_and_rejects_wrong_bytes() {
        let dir = tempfile_dir("blobs");
        let mut store = FileRecordStore::open(&dir).unwrap();
        let bytes = b"raw blob bytes".to_vec();
        let cid = Cid::for_blob_bytes(&bytes);
        store.put_blob("did:plc:subject", &cid, &bytes).unwrap();
        assert_eq!(
            store.get_blob("did:plc:subject", &cid).unwrap(),
            Some(bytes.clone())
        );
        // Wrong bytes under the same CID are refused at write time.
        assert!(
            store
                .put_blob("did:plc:subject", &cid, b"forged bytes")
                .is_err()
        );
        // The dag-cbor CID over the same bytes is a different address:
        // nothing is stored under it.
        let repo_cid = Cid::for_bytes(&bytes);
        assert_ne!(repo_cid, cid);
        assert_eq!(store.get_blob("did:plc:subject", &repo_cid).unwrap(), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Oracle (#22077): follow progress save/load round-trips through
    /// a fresh store handle (the restart case), a missing checkpoint
    /// is `None`, and a corrupt or foreign-DID checkpoint fails closed
    /// instead of silently reseeding the follow.
    #[test]
    fn follow_progress_roundtrips_and_fails_closed() {
        let dir = tempfile_dir("follow-progress");
        let store = FileRecordStore::open(&dir).unwrap();
        assert!(
            store
                .load_follow_progress("did:plc:subject")
                .unwrap()
                .is_none()
        );

        let progress = LiveFollowProgress {
            did: "did:plc:subject".to_string(),
            last_rev: Some("3jzfcijpj2z2c".to_string()),
            last_seq: None,
            last_time_us: Some(2_001),
        };
        store.save_follow_progress(&progress).unwrap();

        let reopened = FileRecordStore::open(&dir).unwrap();
        assert_eq!(
            reopened.load_follow_progress("did:plc:subject").unwrap(),
            Some(progress)
        );
        assert!(
            reopened
                .load_follow_progress("did:plc:other")
                .unwrap()
                .is_none(),
            "another DID has no checkpoint in this store"
        );

        let path = reopened.follow_progress_path("did:plc:subject");
        fs::write(&path, b"not JSON").unwrap();
        assert!(reopened.load_follow_progress("did:plc:subject").is_err());
        let foreign = LiveFollowProgress {
            did: "did:plc:other".to_string(),
            last_rev: None,
            last_seq: None,
            last_time_us: None,
        };
        fs::write(&path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        assert!(
            reopened
                .load_follow_progress("did:plc:subject")
                .unwrap_err()
                .to_string()
                .contains("not did:plc:subject")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "id-import-atproto-store-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }
}

//! Provenance manifests: what an ingest vouches for, and how deletions
//! are honoured.
//!
//! A manifest records the provenance of one verified ingest — DID,
//! handle, PDS, repo key, commit and `rev`, and every record's CID — so
//! downstream id code can cite where a foreign record came from and what
//! verified it. atproto repos are tombstone-free: a record deleted at
//! the source simply vanishes from the next repo state. Mirrors are
//! expected to honour deletions, so [`ProvenanceManifest::diff`] never
//! silently drops a vanished record: it emits a **deletion mark** (the
//! record's last known CID with `deleted: true`), which is the
//! deliberate retention decision the issue requires — a consumer applies
//! the mark by removing its copy, and the mark itself stays in the
//! manifest history as the evidence that the record existed and was
//! deleted upstream.

use serde::{Deserialize, Serialize};

use crate::cid::Cid;
use crate::repo::VerifiedRepo;
use crate::resolve::ResolvedIdentity;

/// One record's provenance within a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceRecord {
    /// The record's collection (e.g. `app.bsky.feed.post`).
    pub collection: String,
    /// The record's rkey.
    pub rkey: String,
    /// The record block's CID (for a deletion mark: the last known CID).
    pub cid: Cid,
    /// True when this entry is a deletion mark rather than a live record.
    pub deleted: bool,
}

/// The provenance of one verified repo ingest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceManifest {
    /// The account's DID.
    pub did: String,
    /// The handle the DID document claims, when the caller resolved one.
    pub handle: Option<String>,
    /// The PDS the repo was fetched from.
    pub pds_endpoint: String,
    /// The repo signing key, as a `did:key` string.
    pub repo_key: String,
    /// CID of the verified commit block.
    pub commit_cid: Cid,
    /// CID of the MST root the commit points at.
    pub data_cid: Cid,
    /// The commit revision.
    pub rev: String,
    /// Every record in the repo at this revision, sorted by
    /// (collection, rkey).
    pub records: Vec<ProvenanceRecord>,
}

impl ProvenanceManifest {
    /// Build the manifest for a verified ingest of a resolved identity.
    #[must_use]
    pub fn from_ingest(identity: &ResolvedIdentity, repo: &VerifiedRepo) -> Self {
        let mut records: Vec<ProvenanceRecord> = repo
            .records
            .iter()
            .map(|(key, cid)| {
                let (collection, rkey) = match key.split_once('/') {
                    Some((collection, rkey)) => (collection.to_string(), rkey.to_string()),
                    None => (key.clone(), String::new()),
                };
                ProvenanceRecord {
                    collection,
                    rkey,
                    cid: *cid,
                    deleted: false,
                }
            })
            .collect();
        records.sort_by(|a, b| (&a.collection, &a.rkey).cmp(&(&b.collection, &b.rkey)));
        Self {
            did: identity.did.clone(),
            handle: identity.document.handles().into_iter().next(),
            pds_endpoint: identity.pds_endpoint.clone(),
            repo_key: identity.repo_key.did_key(),
            commit_cid: repo.commit_cid,
            data_cid: repo.commit.data,
            rev: repo.commit.rev.clone(),
            records,
        }
    }

    /// The changes that carry this manifest to `next` (assumed to be a
    /// later ingest of the same DID): additions and CID changes as live
    /// entries, and vanished records as deletion marks carrying their
    /// last known CID. Sorted by (collection, rkey); unchanged records
    /// do not appear.
    #[must_use]
    pub fn diff(&self, next: &Self) -> Vec<ProvenanceRecord> {
        let mut changes: Vec<ProvenanceRecord> = Vec::new();
        for record in &next.records {
            match self
                .records
                .iter()
                .find(|r| r.collection == record.collection && r.rkey == record.rkey)
            {
                Some(existing)
                    if existing.deleted == record.deleted && existing.cid == record.cid => {}
                _ => changes.push(record.clone()),
            }
        }
        for record in &self.records {
            if record.deleted {
                continue;
            }
            let mentioned_in_next = next
                .records
                .iter()
                .any(|r| r.collection == record.collection && r.rkey == record.rkey);
            if !mentioned_in_next {
                changes.push(ProvenanceRecord {
                    collection: record.collection.clone(),
                    rkey: record.rkey.clone(),
                    cid: record.cid,
                    deleted: true,
                });
            }
        }
        changes.sort_by(|a, b| (&a.collection, &a.rkey).cmp(&(&b.collection, &b.rkey)));
        changes
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn record(collection: &str, rkey: &str, seed: &[u8], deleted: bool) -> ProvenanceRecord {
        ProvenanceRecord {
            collection: collection.to_string(),
            rkey: rkey.to_string(),
            cid: Cid::for_bytes(seed),
            deleted,
        }
    }

    fn manifest(records: Vec<ProvenanceRecord>) -> ProvenanceManifest {
        ProvenanceManifest {
            did: "did:plc:subject".to_string(),
            handle: Some("alice.example.com".to_string()),
            pds_endpoint: "https://pds.example.com".to_string(),
            repo_key: "did:key:ztest".to_string(),
            commit_cid: Cid::for_bytes(b"commit"),
            data_cid: Cid::for_bytes(b"data"),
            rev: "3jzfcijpj2z2a".to_string(),
            records,
        }
    }

    /// Oracle: diff reports an addition, a CID change, and — critically —
    /// a vanished record as a deletion mark with its last known CID,
    /// never as silence.
    #[test]
    fn diff_marks_deletions_and_changes() {
        let prev = manifest(vec![
            record("app.bsky.feed.post", "a", b"a1", false),
            record("app.bsky.feed.post", "b", b"b1", false),
            record("app.bsky.feed.post", "c", b"c1", false),
        ]);
        let next = manifest(vec![
            record("app.bsky.feed.post", "a", b"a1", false), // unchanged
            record("app.bsky.feed.post", "b", b"b2", false), // changed
            record("app.bsky.feed.post", "d", b"d1", false), // added
        ]);
        let changes = prev.diff(&next);
        assert_eq!(changes.len(), 3);
        let by_rkey = |r: &str| changes.iter().find(|c| c.rkey == r).unwrap();
        assert!(!by_rkey("b").deleted);
        assert_eq!(by_rkey("b").cid, Cid::for_bytes(b"b2"));
        assert!(!by_rkey("d").deleted);
        assert!(
            by_rkey("c").deleted,
            "vanished record must be a deletion mark"
        );
        assert_eq!(
            by_rkey("c").cid,
            Cid::for_bytes(b"c1"),
            "mark keeps the last known CID"
        );
    }

    /// Oracle: identical manifests diff to nothing, and a manifest
    /// round-trips through JSON (the form it is stored/shared in).
    #[test]
    fn diff_of_identical_manifests_is_empty_and_json_roundtrips() {
        let m = manifest(vec![record("app.bsky.feed.post", "a", b"a1", false)]);
        assert!(m.diff(&m.clone()).is_empty());
        let json = serde_json::to_string(&m).unwrap();
        let back: ProvenanceManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn diff_emits_resurrection_after_deletion_mark_even_with_same_cid() {
        let prev = manifest(vec![record("app.bsky.feed.post", "a", b"a1", true)]);
        let next = manifest(vec![record("app.bsky.feed.post", "a", b"a1", false)]);
        let changes = prev.diff(&next);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].deleted);
        assert_eq!(changes[0].cid, Cid::for_bytes(b"a1"));
    }

    #[test]
    fn diff_does_not_duplicate_explicit_deletion_mark_in_next() {
        let prev = manifest(vec![record("app.bsky.feed.post", "a", b"a1", false)]);
        let next = manifest(vec![record("app.bsky.feed.post", "a", b"a1", true)]);
        let changes = prev.diff(&next);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].deleted);
        assert_eq!(changes[0].cid, Cid::for_bytes(b"a1"));
    }

    #[test]
    fn diff_does_not_reemit_unchanged_deletion_mark() {
        let prev = manifest(vec![record("app.bsky.feed.post", "a", b"a1", true)]);
        let next = manifest(vec![record("app.bsky.feed.post", "a", b"a1", true)]);
        assert!(prev.diff(&next).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    fn sample_manifest() -> ProvenanceManifest {
        ProvenanceManifest {
            did: "did:plc:subject".to_string(),
            handle: Some("alice.example.com".to_string()),
            pds_endpoint: "https://pds.example.com".to_string(),
            repo_key: "did:key:zExample".to_string(),
            commit_cid: Cid::for_bytes(b"commit"),
            data_cid: Cid::for_bytes(b"data"),
            rev: "3k2a1".to_string(),
            records: vec![ProvenanceRecord {
                collection: "app.bsky.feed.post".to_string(),
                rkey: "1".to_string(),
                cid: Cid::for_bytes(b"post-1"),
                deleted: false,
            }],
        }
    }

    #[test]
    fn provenance_record_rejects_unknown_fields() {
        let rec = sample_manifest().records.remove(0);
        let mut val = serde_json::to_value(&rec).unwrap();
        let roundtrip: ProvenanceRecord = serde_json::from_value(val.clone()).unwrap();
        assert_eq!(roundtrip, rec);

        val.as_object_mut()
            .unwrap()
            .insert("extra_claim".to_string(), serde_json::json!(true));
        let err = serde_json::from_value::<ProvenanceRecord>(val).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn provenance_manifest_rejects_unknown_top_level_and_nested_fields() {
        let m = sample_manifest();
        let mut val = serde_json::to_value(&m).unwrap();
        let roundtrip: ProvenanceManifest = serde_json::from_value(val.clone()).unwrap();
        assert_eq!(roundtrip, m);

        let mut with_top = val.clone();
        with_top.as_object_mut().unwrap().insert(
            "unverified_authority".to_string(),
            serde_json::json!("root"),
        );
        let err_top = serde_json::from_value::<ProvenanceManifest>(with_top).unwrap_err();
        assert!(
            err_top.to_string().contains("unknown field"),
            "unexpected error: {err_top}"
        );

        val["records"][0]
            .as_object_mut()
            .unwrap()
            .insert("extra".to_string(), serde_json::json!(1));
        let err_nested = serde_json::from_value::<ProvenanceManifest>(val).unwrap_err();
        assert!(
            err_nested.to_string().contains("unknown field"),
            "unexpected error: {err_nested}"
        );
    }
}

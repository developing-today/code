//! Verifiable repo ingest: CAR → verified records.
//!
//! [`ingest_car`] is the slice's core claim — "reads bsky natively"
//! means the bytes are checked, not trusted. For a repo CAR fetched from
//! an account's PDS it verifies, in order:
//!
//! 1. every CAR block's sha-256 matches the CID it is filed under;
//! 2. the root block is a commit whose `did` is the expected DID;
//! 3. the commit signature (over the DAG-CBOR of the commit with `sig`
//!    removed) verifies against the repo signing key taken from the
//!    verified DID document;
//! 4. when a previous `rev` is supplied, the new `rev` strictly follows
//!    it (monotonicity);
//! 5. the MST rooted at the commit's `data` CID walks clean (structure,
//!    layers, ordering — see [`crate::mst`]) and every record block it
//!    names is present in the CAR (and therefore hash-verified by 1).

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::car::CarArchive;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::did::AtprotoKey;
use crate::error::{Error, Result};
use crate::mst;

/// A parsed repo commit object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// The repo's DID.
    pub did: String,
    /// Commit format version (3 in the current repo spec).
    pub version: i64,
    /// CID of the MST root node.
    pub data: Cid,
    /// The commit revision string (a TID; strictly increasing per repo).
    pub rev: String,
    /// CID of the previous commit, if the PDS supplied one.
    pub prev: Option<Cid>,
    /// The commit signature (raw `r || s`).
    pub sig: Vec<u8>,
}

impl Commit {
    /// Parse a commit from its DAG-CBOR value.
    ///
    /// # Errors
    /// Returns [`Error::Commit`] on missing or mistyped fields.
    pub fn from_value(value: &Value) -> Result<Self> {
        let field = |name: &str| {
            value
                .get(name)
                .ok_or_else(|| Error::Commit(format!("commit has no `{name}`")))
        };
        let did = field("did")?
            .as_text()
            .map_err(|e| Error::Commit(format!("bad commit `did`: {e}")))?
            .to_string();
        let version = field("version")?
            .as_int()
            .map_err(|e| Error::Commit(format!("bad commit `version`: {e}")))?;
        let data = field("data")?
            .as_link()
            .map_err(|e| Error::Commit(format!("bad commit `data`: {e}")))?;
        let rev = field("rev")?
            .as_text()
            .map_err(|e| Error::Commit(format!("bad commit `rev`: {e}")))?
            .to_string();
        let prev = match value.get("prev") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_link()
                    .map_err(|e| Error::Commit(format!("bad commit `prev`: {e}")))?,
            ),
        };
        let sig = field("sig")?
            .as_bytes()
            .map_err(|e| Error::Commit(format!("bad commit `sig`: {e}")))?
            .to_vec();
        Ok(Self {
            did,
            version,
            data,
            rev,
            prev,
            sig,
        })
    }

    /// The DAG-CBOR bytes the commit signature covers: the commit object
    /// with `sig` removed, canonically encoded.
    pub(crate) fn signing_bytes(&self, value: &Value) -> Result<Vec<u8>> {
        let entries = value.as_map()?;
        let unsigned = Value::Map(
            entries
                .iter()
                .filter(|(k, _)| k != "sig")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        Ok(unsigned.encode_canonical()?)
    }
}

/// A repo whose CAR passed every ingest check.
#[derive(Debug, Clone)]
pub struct VerifiedRepo {
    /// CID of the commit block (the CAR root).
    pub commit_cid: Cid,
    /// The parsed, signature-verified commit.
    pub commit: Commit,
    /// All records: `collection/rkey` → record block CID.
    pub records: BTreeMap<String, Cid>,
}

/// Ingest and verify a repo CAR for `expected_did`, with the repo
/// signing key from the account's verified DID document. `prev_rev`, when
/// the caller has ingested this repo before, is the revision it last
/// accepted; the new commit must strictly follow it.
///
/// # Errors
/// Returns an error identifying the first failed check (see the module
/// documentation for the check list).
pub fn ingest_car(
    car_bytes: &[u8],
    expected_did: &str,
    repo_key: &AtprotoKey,
    prev_rev: Option<&str>,
) -> Result<VerifiedRepo> {
    let car = CarArchive::read(car_bytes)?;

    // 1. Every block hashes to the CID it is filed under. Repository
    // blocks are dag-cbor by definition: `Cid::for_bytes` computes the
    // dag-cbor CID, and codec-aware equality means a raw blob CID can
    // never match a block here even when the digest coincides.
    for (cid, block) in &car.blocks {
        if Cid::for_bytes(block) != *cid {
            return Err(Error::Car(format!(
                "CAR block filed under {cid} does not hash to it"
            )));
        }
    }
    let block_map = car.block_map();

    // 2. The root is the commit, and it names the expected DID.
    let commit_cid = *car
        .roots
        .first()
        .ok_or_else(|| Error::Commit("CAR has no root commit".to_string()))?;
    let commit_bytes = block_map
        .get(&commit_cid)
        .ok_or_else(|| Error::Commit(format!("commit block {commit_cid} missing from CAR")))?;
    let commit_value = Value::decode_exact(commit_bytes)
        .map_err(|e| Error::Commit(format!("commit block is not valid DAG-CBOR: {e}")))?;
    let commit = Commit::from_value(&commit_value)?;
    if commit.did != expected_did {
        return Err(Error::Commit(format!(
            "commit is for {}, not the expected {expected_did}",
            commit.did
        )));
    }
    if commit.version != 3 {
        return Err(Error::Commit(format!(
            "unsupported repo commit version {} (expected 3)",
            commit.version
        )));
    }

    // 3. The commit signature verifies against the DID document's key.
    let signing_bytes = commit.signing_bytes(&commit_value)?;
    let digest: [u8; 32] = Sha256::digest(&signing_bytes).into();
    repo_key.verify(&digest, &commit.sig)?;

    // 4. rev monotonicity against the caller's last accepted revision.
    if let Some(prev) = prev_rev {
        if commit.rev.as_str() <= prev {
            return Err(Error::RevRegression {
                prev: prev.to_string(),
                new: commit.rev.clone(),
            });
        }
    }

    // 5. The MST walks clean and every record block is present.
    let records = mst::collect_records(&|cid| block_map.get(&cid).copied(), commit.data)?;
    for (key, record_cid) in &records {
        if !block_map.contains_key(record_cid) {
            return Err(Error::Missing(format!(
                "record block {record_cid} for {key} absent from CAR"
            )));
        }
    }

    Ok(VerifiedRepo {
        commit_cid,
        commit,
        records,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ecdsa::signature::hazmat::PrehashSigner;

    use super::*;
    use crate::mst::key_depth;

    const DID: &str = "did:plc:ingestsubject";
    const REV: &str = "3jzfcijpj2z2a";

    struct Fixture {
        car_bytes: Vec<u8>,
        key: AtprotoKey,
        records: BTreeMap<String, Cid>,
        sk: p256::ecdsa::SigningKey,
    }

    /// Build a complete, valid repo CAR: records at MST layer 0 in a
    /// single node (keys chosen by search so they share layer 0), a
    /// commit signed by the repo key.
    fn fixture() -> Fixture {
        let sk = p256::ecdsa::SigningKey::from_slice(&[11u8; 32]).unwrap();
        let compressed = sk.verifying_key().to_sec1_point(true);
        let mut key_bytes = [0u8; 33];
        key_bytes.copy_from_slice(compressed.as_bytes());
        let key = AtprotoKey::P256(key_bytes);

        // Three record keys, all at MST layer 0.
        let mut keys = Vec::new();
        let mut i = 0u32;
        while keys.len() < 3 {
            let candidate = format!("app.bsky.feed.post/rec{i}");
            if key_depth(&candidate) == 0 {
                keys.push(candidate);
            }
            i += 1;
        }
        keys.sort();

        let mut blocks: Vec<(Cid, Vec<u8>)> = Vec::new();
        let mut records = BTreeMap::new();
        for key in &keys {
            let record = Value::Map(vec![
                (
                    "$type".to_string(),
                    Value::Text("app.bsky.feed.post".to_string()),
                ),
                ("text".to_string(), Value::Text(format!("post for {key}"))),
            ]);
            let record_bytes = record.encode_canonical().unwrap();
            let record_cid = Cid::for_bytes(&record_bytes);
            blocks.push((record_cid, record_bytes));
            records.insert(key.clone(), record_cid);
        }

        // MST node with prefix compression.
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

        // Commit, signed over its unsigned canonical form.
        let unsigned = Value::Map(vec![
            ("data".to_string(), Value::Link(node_cid)),
            ("did".to_string(), Value::Text(DID.to_string())),
            ("prev".to_string(), Value::Null),
            ("rev".to_string(), Value::Text(REV.to_string())),
            ("version".to_string(), Value::Int(3)),
        ]);
        let digest: [u8; 32] = Sha256::digest(unsigned.encode_canonical().unwrap()).into();
        let sig: p256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
        let commit = Value::Map(vec![
            ("data".to_string(), Value::Link(node_cid)),
            ("did".to_string(), Value::Text(DID.to_string())),
            ("prev".to_string(), Value::Null),
            ("rev".to_string(), Value::Text(REV.to_string())),
            ("sig".to_string(), Value::Bytes(sig.to_bytes().to_vec())),
            ("version".to_string(), Value::Int(3)),
        ]);
        let commit_bytes = commit.encode_canonical().unwrap();
        let commit_cid = Cid::for_bytes(&commit_bytes);
        blocks.push((commit_cid, commit_bytes));

        let car_bytes = CarArchive::write(&[commit_cid], &blocks).unwrap();
        Fixture {
            car_bytes,
            key,
            records,
            sk,
        }
    }

    /// Oracle: a repo CAR built to spec verifies end to end and yields
    /// exactly the records that were put in.
    #[test]
    fn ingest_verifies_a_well_formed_repo() {
        let fx = fixture();
        let repo = ingest_car(&fx.car_bytes, DID, &fx.key, None).unwrap();
        assert_eq!(repo.records, fx.records);
        assert_eq!(repo.commit.rev, REV);
        assert_eq!(repo.commit.did, DID);
        // A following rev is accepted when it strictly increases.
        let repo2 = ingest_car(&fx.car_bytes, DID, &fx.key, Some("3jzfcijpj2z29")).unwrap();
        assert_eq!(repo2.records.len(), 3);
        let _ = fx.sk;
    }

    /// Oracle: a CAR whose record block was swapped after hashing (bytes
    /// no longer match the CID they are filed under) is rejected at the
    /// hash check.
    #[test]
    fn ingest_rejects_a_block_that_does_not_hash_to_its_cid() {
        let fx = fixture();
        let mut car = CarArchive::read(&fx.car_bytes).unwrap();
        // Corrupt one record block's bytes, keep its CID.
        let record_cid = *fx.records.values().next().unwrap();
        for (cid, block) in &mut car.blocks {
            if *cid == record_cid {
                block.push(0xff);
            }
        }
        let bytes = CarArchive::write(&car.roots, &car.blocks).unwrap();
        assert!(matches!(
            ingest_car(&bytes, DID, &fx.key, None),
            Err(Error::Car(_))
        ));
    }

    /// Oracle: the same CAR presented as another account's repo, or
    /// checked against the wrong key, or with a non-increasing rev, is
    /// rejected by the respective check.
    #[test]
    fn ingest_rejects_wrong_did_wrong_key_and_rev_regression() {
        let fx = fixture();
        assert!(matches!(
            ingest_car(&fx.car_bytes, "did:plc:someoneelse", &fx.key, None),
            Err(Error::Commit(_))
        ));
        let other_sk = p256::ecdsa::SigningKey::from_slice(&[12u8; 32]).unwrap();
        let compressed = other_sk.verifying_key().to_sec1_point(true);
        let mut kb = [0u8; 33];
        kb.copy_from_slice(compressed.as_bytes());
        assert!(matches!(
            ingest_car(&fx.car_bytes, DID, &AtprotoKey::P256(kb), None),
            Err(Error::Signature(_))
        ));
        assert!(matches!(
            ingest_car(&fx.car_bytes, DID, &fx.key, Some(REV)),
            Err(Error::RevRegression { .. })
        ));
    }
}

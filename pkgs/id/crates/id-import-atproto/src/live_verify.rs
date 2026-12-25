//! Verified live follow: commit signatures and MST paths for firehose
//! commits (IDEA-0283, #22341).
//!
//! [`crate::live`] is a light path: it binds each op's record bytes to
//! the op's CID and nothing more. This module adds the stronger check a
//! relay firehose frame makes possible, because a `#commit` frame carries
//! the signed commit block and the MST nodes the commit changed in its
//! `blocks` CAR slice. [`verify_firehose_commit`] checks, in order:
//!
//! 1. every block of the slice hashes to the CID it is filed under;
//! 2. the commit block the frame names is in the slice, is a version 3
//!    commit, and names the frame's `repo` DID and `rev`;
//! 3. the commit signature (over the commit with `sig` removed) verifies
//!    against the repo signing key the caller resolved from the
//!    account's verified DID document;
//! 4. each op agrees with the signed tree: looking up `collection/rkey`
//!    from the commit's `data` root ([`crate::mst::lookup`]) finds the
//!    op's CID for a create or update, and proves the key absent for a
//!    delete. Every node on each path must be in the slice; a missing
//!    node is an incomplete proof and fails the frame rather than being
//!    read as "absent".
//!
//! An op that passes is therefore bound to a commit the account signed,
//! and its record bytes (checked against the op's CID when applied) are
//! bound to that tree.
//!
//! **What this does not prove.** The checks show that every op the relay
//! delivered is true of the signed commit. They do not show that the op
//! list is complete: a relay could leave an op out. Proving completeness
//! needs the previous tree root (`prevData`, from the sync 1.1 firehose)
//! and an inversion of the ops against it, which is not built here. A
//! periodic full CAR ingest still anchors the mirror, and its `rev`
//! monotonicity check still refuses to roll back past what the follow
//! accepted. Jetstream events carry no signature or blocks, so they can
//! only take the light path.

use sha2::{Digest, Sha256};

use crate::apply::RecordStore;
use crate::car::CarArchive;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::did::AtprotoKey;
use crate::error::{Error, Result};
use crate::live::{LiveEvent, LiveEventKind, LiveFollow, LiveOpAction, LiveReport};
use crate::mst;
use crate::repo::Commit;

/// The commit a firehose frame was verified against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedCommit {
    /// CID of the commit block.
    pub commit_cid: Cid,
    /// The parsed, signature-verified commit.
    pub commit: Commit,
    /// How many ops were checked against the commit's tree.
    pub ops_checked: usize,
}

/// Verify one `subscribeRepos` `#commit` frame against the repo signing
/// key `repo_key`, returning the parsed event with the commit it was
/// checked against. See the module documentation for the checks.
///
/// # Errors
/// Returns [`Error::Live`] for a frame that is not a complete commit
/// event (another event type, `tooBig`, or no DID or `rev`),
/// [`Error::Car`] for a block that does not hash to its CID,
/// [`Error::Commit`] for a missing, malformed or mismatched commit,
/// [`Error::Signature`] when the signature does not verify, and
/// [`Error::Mst`] when an op disagrees with the signed tree or the slice
/// lacks a node its proof needs.
pub fn verify_firehose_commit(
    frame: &[u8],
    repo_key: &AtprotoKey,
) -> Result<(LiveEvent, VerifiedCommit)> {
    let event = crate::live::parse_firehose_frame(frame)?;
    if event.kind != LiveEventKind::Commit {
        return Err(Error::Live(
            "only #commit frames carry a signed commit to verify".to_owned(),
        ));
    }
    if event.too_big {
        return Err(Error::Live(
            "a tooBig commit carries no complete proof; fall back to a full CAR ingest".to_owned(),
        ));
    }
    let did = event
        .did
        .as_deref()
        .ok_or_else(|| Error::Live("commit frame names no repo DID".to_owned()))?;
    let rev = event
        .rev
        .as_deref()
        .ok_or_else(|| Error::Live("commit frame names no rev".to_owned()))?;
    let commit_cid = event
        .commit
        .ok_or_else(|| Error::Commit("commit frame names no commit CID".to_owned()))?;

    // The frame's blocks slice, read again from the body: the parsed
    // event keeps only each op's record bytes.
    let (_, header_len) = Value::decode(frame)?;
    let body = Value::decode_exact(&frame[header_len..]).map_err(|e| {
        Error::Live(format!(
            "commit frame body has invalid or trailing bytes: {e}"
        ))
    })?;
    let blocks = match body.get("blocks") {
        Some(value) => value
            .as_bytes()
            .map_err(|e| Error::Live(format!("commit event has bad `blocks`: {e}")))?,
        None => &[],
    };
    if blocks.is_empty() {
        return Err(Error::Commit(
            "commit frame carries no blocks to verify against".to_owned(),
        ));
    }
    let car = CarArchive::read(blocks)?;
    if !car.roots.contains(&commit_cid) {
        return Err(Error::Commit(format!(
            "CAR header roots do not include commit block {commit_cid}"
        )));
    }

    // 1. Every block hashes to the CID it is filed under.
    for (cid, block) in &car.blocks {
        if Cid::for_bytes(block) != *cid {
            return Err(Error::Car(format!(
                "frame block filed under {cid} does not hash to it"
            )));
        }
    }
    let block_map = car.block_map();

    // 2. The named commit block is present and matches the frame.
    let commit_bytes = block_map
        .get(&commit_cid)
        .ok_or_else(|| Error::Commit(format!("commit block {commit_cid} missing from frame")))?;
    let commit_value = Value::decode_exact(commit_bytes)
        .map_err(|e| Error::Commit(format!("commit block is not valid DAG-CBOR: {e}")))?;
    let commit = Commit::from_value(&commit_value)?;
    if commit.did != did {
        return Err(Error::Commit(format!(
            "commit is for {}, but the frame names {did}",
            commit.did
        )));
    }
    if commit.rev != rev {
        return Err(Error::Commit(format!(
            "commit rev is {}, but the frame names {rev}",
            commit.rev
        )));
    }
    if commit.version != 3 {
        return Err(Error::Commit(format!(
            "unsupported repo commit version {} (expected 3)",
            commit.version
        )));
    }

    // 3. The signature verifies against the account's key.
    let signing_bytes = commit.signing_bytes(&commit_value)?;
    let digest: [u8; 32] = Sha256::digest(&signing_bytes).into();
    repo_key.verify(&digest, &commit.sig)?;

    // 4. Every op agrees with the signed tree.
    let get_block = |cid: Cid| block_map.get(&cid).copied();
    for op in &event.ops {
        if op.collection.is_empty()
            || op.rkey.is_empty()
            || op.collection.contains('/')
            || op.rkey.contains('/')
        {
            return Err(Error::Live(format!(
                "commit op has malformed collection/rkey ({:?}, {:?})",
                op.collection, op.rkey
            )));
        }
        let key = format!("{}/{}", op.collection, op.rkey);
        let found = mst::lookup(&get_block, commit.data, &key)?;
        match op.action {
            LiveOpAction::Create | LiveOpAction::Update => {
                if op.cid.is_none() || found != op.cid {
                    return Err(Error::Mst(format!(
                        "op for {key} names {}, but the signed tree holds {}",
                        describe(op.cid),
                        describe(found)
                    )));
                }
            }
            LiveOpAction::Delete => {
                if let Some(cid) = found {
                    return Err(Error::Mst(format!(
                        "op deletes {key}, but the signed tree still holds {cid}"
                    )));
                }
            }
        }
    }

    let ops_checked = event.ops.len();
    Ok((
        event,
        VerifiedCommit {
            commit_cid,
            commit,
            ops_checked,
        },
    ))
}

fn describe(cid: Option<Cid>) -> String {
    cid.map_or_else(|| "nothing".to_owned(), |cid| cid.to_string())
}

impl LiveFollow {
    /// Apply one firehose frame into `store`, verifying it first when it
    /// is a commit for the followed DID.
    ///
    /// Frames this follow would filter anyway (other event types, other
    /// DIDs) and `tooBig` commits go to [`LiveFollow::apply_event`]
    /// unverified, which filters or refuses them as it always does.
    /// Every other frame must pass [`verify_firehose_commit`] against
    /// `repo_key` before any op is applied; a frame that fails changes
    /// neither the store nor the follow's progress.
    ///
    /// # Errors
    /// Returns the verification error for a commit that fails, and
    /// otherwise whatever [`LiveFollow::apply_event`] returns.
    pub fn apply_verified_frame(
        &mut self,
        store: &mut dyn RecordStore,
        frame: &[u8],
        repo_key: &AtprotoKey,
    ) -> Result<LiveReport> {
        let event = crate::live::parse_firehose_frame(frame)?;
        if event.kind != LiveEventKind::Commit
            || event.did.as_deref() != Some(self.did.as_str())
            || event.too_big
        {
            return self.apply_event(store, &event);
        }
        let (verified, _) = verify_firehose_commit(frame, repo_key)?;
        self.apply_event(store, &verified)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use ecdsa::signature::hazmat::PrehashSigner;

    use super::*;
    use crate::apply::MemoryRecordStore;
    use crate::mst::fixtures::Builder;

    const DID: &str = "did:plc:livefollowverified";
    const COLLECTION: &str = "app.bsky.feed.post";

    fn signing_key(seed: u8) -> (p256::ecdsa::SigningKey, AtprotoKey) {
        let sk = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
        let compressed = sk.verifying_key().to_sec1_point(true);
        let mut key_bytes = [0u8; 33];
        key_bytes.copy_from_slice(compressed.as_bytes());
        (sk, AtprotoKey::P256(key_bytes))
    }

    fn record(text: &str) -> Value {
        Value::Map(vec![
            ("$type".to_owned(), Value::Text(COLLECTION.to_string())),
            ("text".to_owned(), Value::Text(text.to_string())),
        ])
    }

    /// How a built frame departs from an honest one.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Lie {
        None,
        /// The op names a CID the tree does not hold for that key.
        WrongOpCid,
        /// A delete op for a key the tree still holds.
        DeleteStillPresent,
        /// The MST root node is left out of the slice.
        DropRoot,
        /// Only the nodes on each op's path are sent (honest, minimal).
        PathOnly,
        /// The body's rev differs from the commit's.
        RevMismatch,
        /// The commit block is left out of the slice.
        DropCommit,
        /// A block's bytes no longer hash to its CID.
        CorruptBlock,
        /// The commit names another DID.
        OtherDid,
    }

    /// One account's repo: the records it holds and the key that signs.
    struct Repo {
        sk: p256::ecdsa::SigningKey,
        records: BTreeMap<String, Cid>,
        record_blocks: BTreeMap<Cid, Vec<u8>>,
    }

    impl Repo {
        fn new() -> Self {
            Self {
                sk: signing_key(21).0,
                records: BTreeMap::new(),
                record_blocks: BTreeMap::new(),
            }
        }

        /// Apply `ops` (action, rkey, text for creates/updates) to the
        /// repo, sign the new commit at `rev`, and build the firehose
        /// frame announcing it.
        fn commit(
            &mut self,
            rev: &str,
            seq: i64,
            ops: &[(&str, &str, Option<&str>)],
            lie: Lie,
        ) -> Vec<u8> {
            let mut op_values = Vec::new();
            let mut new_record_cids = Vec::new();
            for (action, rkey, text) in ops {
                let key = format!("{COLLECTION}/{rkey}");
                let cid_value = if let Some(text) = text {
                    let bytes = record(text).encode_canonical().unwrap();
                    let cid = Cid::for_bytes(&bytes);
                    self.record_blocks.insert(cid, bytes);
                    self.records.insert(key.clone(), cid);
                    new_record_cids.push(cid);
                    Value::Link(cid)
                } else {
                    if lie != Lie::DeleteStillPresent {
                        self.records.remove(&key);
                    }
                    Value::Null
                };
                let cid_value = if lie == Lie::WrongOpCid && text.is_some() {
                    Value::Link(Cid::for_bytes(b"some other record"))
                } else {
                    cid_value
                };
                op_values.push(Value::Map(vec![
                    ("action".to_owned(), Value::Text((*action).to_string())),
                    ("path".to_owned(), Value::Text(key)),
                    ("cid".to_owned(), cid_value),
                ]));
            }

            let mut builder = Builder::new();
            let entries: Vec<(String, Cid)> =
                self.records.iter().map(|(k, v)| (k.clone(), *v)).collect();
            let root = builder.build(&entries);

            let commit_did = if lie == Lie::OtherDid {
                "did:plc:someoneelse"
            } else {
                DID
            };
            let unsigned = Value::Map(vec![
                ("data".to_owned(), Value::Link(root)),
                ("did".to_owned(), Value::Text(commit_did.to_string())),
                ("prev".to_owned(), Value::Null),
                ("rev".to_owned(), Value::Text(rev.to_string())),
                ("version".to_owned(), Value::Int(3)),
            ]);
            let digest: [u8; 32] = Sha256::digest(unsigned.encode_canonical().unwrap()).into();
            let raw_sig: p256::ecdsa::Signature = self.sk.sign_prehash(&digest).unwrap();
            let sig = raw_sig.normalize_s();
            let mut commit_entries = unsigned.as_map().unwrap().clone();
            commit_entries.push(("sig".to_owned(), Value::Bytes(sig.to_bytes().to_vec())));
            let commit_bytes = Value::Map(commit_entries).encode_canonical().unwrap();
            let commit_cid = Cid::for_bytes(&commit_bytes);

            // The slice: commit, new records, and MST nodes.
            let mut blocks: Vec<(Cid, Vec<u8>)> = Vec::new();
            if lie != Lie::DropCommit {
                blocks.push((commit_cid, commit_bytes));
            }
            for cid in &new_record_cids {
                blocks.push((*cid, self.record_blocks[cid].clone()));
            }
            let nodes: BTreeMap<Cid, Vec<u8>> = if lie == Lie::PathOnly {
                let touched = std::cell::RefCell::new(BTreeMap::new());
                let get = |c: Cid| {
                    let bytes = builder.blocks.get(&c);
                    if let Some(bytes) = bytes {
                        touched.borrow_mut().insert(c, bytes.clone());
                    }
                    bytes.map(Vec::as_slice)
                };
                for (_, rkey, _) in ops {
                    mst::lookup(&get, root, &format!("{COLLECTION}/{rkey}")).unwrap();
                }
                touched.into_inner()
            } else {
                builder.blocks.clone()
            };
            for (cid, bytes) in nodes {
                if lie == Lie::DropRoot && cid == root {
                    continue;
                }
                blocks.push((cid, bytes));
            }
            if lie == Lie::CorruptBlock {
                if let Some((_, bytes)) = blocks.last_mut() {
                    bytes.push(0);
                }
            }
            let car_bytes = CarArchive::write(&[commit_cid], &blocks).unwrap();

            let body_rev = if lie == Lie::RevMismatch {
                format!("{rev}z")
            } else {
                rev.to_string()
            };
            let body = Value::Map(vec![
                ("seq".to_owned(), Value::Int(seq)),
                ("rebase".to_owned(), Value::Bool(false)),
                ("tooBig".to_owned(), Value::Bool(false)),
                ("repo".to_owned(), Value::Text(DID.to_string())),
                ("commit".to_owned(), Value::Link(commit_cid)),
                ("rev".to_owned(), Value::Text(body_rev)),
                ("since".to_owned(), Value::Null),
                ("blocks".to_owned(), Value::Bytes(car_bytes)),
                ("ops".to_owned(), Value::Array(op_values)),
                (
                    "time".to_owned(),
                    Value::Text("2026-12-17T00:00:00.000Z".to_owned()),
                ),
            ]);
            frame(&body, "#commit")
        }
    }

    fn frame(body: &Value, kind: &str) -> Vec<u8> {
        let header = Value::Map(vec![
            ("op".to_owned(), Value::Int(1)),
            ("t".to_owned(), Value::Text(kind.to_string())),
        ]);
        let mut frame = header.encode_canonical().unwrap();
        frame.extend_from_slice(&body.encode_canonical().unwrap());
        frame
    }

    fn key() -> AtprotoKey {
        signing_key(21).1
    }

    /// A repo with a few records already, so trees have several layers.
    fn seeded() -> (Repo, Vec<u8>) {
        let mut repo = Repo::new();
        let ops: Vec<(String, String)> = (0..12)
            .map(|i| (format!("seed{i}"), format!("seed {i}")))
            .collect();
        let op_refs: Vec<(&str, &str, Option<&str>)> = ops
            .iter()
            .map(|(rkey, text)| ("create", rkey.as_str(), Some(text.as_str())))
            .collect();
        let frame = repo.commit("3kaaaaaaaaa01", 1, &op_refs, Lie::None);
        (repo, frame)
    }

    /// Oracle: an honest commit verifies, with every op checked, whether
    /// the slice carries the whole tree or only the nodes on each op's
    /// path, for creates, updates and deletes alike.
    #[test]
    fn honest_commits_verify_with_a_full_or_minimal_proof() {
        let (mut repo, first) = seeded();
        let (event, verified) = verify_firehose_commit(&first, &key()).unwrap();
        assert_eq!(verified.ops_checked, 12);
        assert_eq!(verified.commit.rev, "3kaaaaaaaaa01");
        assert_eq!(event.ops.len(), 12);

        let ops = [
            ("create", "fresh", Some("new post")),
            ("update", "seed3", Some("edited")),
            ("delete", "seed7", None),
        ];
        let second = repo.commit("3kaaaaaaaaa02", 2, &ops, Lie::PathOnly);
        let (_, verified) = verify_firehose_commit(&second, &key()).unwrap();
        assert_eq!(verified.ops_checked, 3);
        let third = repo.commit("3kaaaaaaaaa03", 3, &[("delete", "seed1", None)], Lie::None);
        verify_firehose_commit(&third, &key()).unwrap();
    }

    /// Oracle: the same honest frame checked against another account's
    /// key fails the signature check.
    #[test]
    fn a_commit_signed_by_another_key_is_refused() {
        let (_, first) = seeded();
        let (_, other) = signing_key(22);
        assert!(matches!(
            verify_firehose_commit(&first, &other),
            Err(Error::Signature(_))
        ));
    }

    /// Oracle: each kind of lie is refused by the check that covers it,
    /// and none of them reaches the signature-verified "ok".
    #[test]
    fn each_lie_is_refused_by_its_check() {
        let cases: [(Lie, fn(&Error) -> bool); 7] = [
            (Lie::WrongOpCid, |e| matches!(e, Error::Mst(_))),
            (
                Lie::DeleteStillPresent,
                |e| matches!(e, Error::Mst(m) if m.contains("still holds")),
            ),
            (
                Lie::DropRoot,
                |e| matches!(e, Error::Mst(m) if m.contains("missing from the proof")),
            ),
            (Lie::RevMismatch, |e| matches!(e, Error::Commit(_))),
            (Lie::DropCommit, |e| matches!(e, Error::Commit(_))),
            (Lie::CorruptBlock, |e| matches!(e, Error::Car(_))),
            (Lie::OtherDid, |e| matches!(e, Error::Commit(_))),
        ];
        for (lie, expected) in cases {
            let (mut repo, _) = seeded();
            let ops = [
                ("create", "fresh", Some("new post")),
                ("delete", "seed5", None),
            ];
            let frame = repo.commit("3kaaaaaaaaa02", 2, &ops, lie);
            let error = verify_firehose_commit(&frame, &key()).unwrap_err();
            assert!(expected(&error), "unexpected error {error}");
        }
    }

    /// Oracle: frames that carry nothing to verify are refused by the
    /// verifier — another event type, and a commit with no blocks.
    #[test]
    fn frames_without_a_proof_are_refused() {
        let identity = frame(
            &Value::Map(vec![("did".to_owned(), Value::Text(DID.to_string()))]),
            "#identity",
        );
        assert!(matches!(
            verify_firehose_commit(&identity, &key()),
            Err(Error::Live(_))
        ));
        let bare = frame(
            &Value::Map(vec![
                ("seq".to_owned(), Value::Int(1)),
                ("repo".to_owned(), Value::Text(DID.to_string())),
                ("commit".to_owned(), Value::Link(Cid::for_bytes(b"c"))),
                ("rev".to_owned(), Value::Text("3kaaaaaaaaa01".to_owned())),
                ("blocks".to_owned(), Value::Bytes(Vec::new())),
                ("ops".to_owned(), Value::Array(Vec::new())),
            ]),
            "#commit",
        );
        assert!(matches!(
            verify_firehose_commit(&bare, &key()),
            Err(Error::Commit(_))
        ));
    }

    /// Oracle: a verified follow applies honest commits into the store
    /// exactly as the repo holds them, and a forged commit changes
    /// neither the store nor the follow's progress.
    #[test]
    fn a_verified_follow_applies_honest_commits_and_nothing_forged() {
        let (mut repo, first) = seeded();
        let mut store = MemoryRecordStore::new();
        let mut follow = LiveFollow::new(DID, None, None);
        let report = follow
            .apply_verified_frame(&mut store, &first, &key())
            .unwrap();
        assert_eq!(report.put, 12);

        let second = repo.commit(
            "3kaaaaaaaaa02",
            2,
            &[
                ("update", "seed2", Some("edited")),
                ("delete", "seed4", None),
            ],
            Lie::PathOnly,
        );
        let report = follow
            .apply_verified_frame(&mut store, &second, &key())
            .unwrap();
        assert_eq!((report.put, report.deleted), (1, 1));

        let stored: BTreeMap<String, Cid> = store
            .list_records(DID)
            .unwrap()
            .into_iter()
            .map(|r| (format!("{}/{}", r.collection, r.rkey), r.cid))
            .collect();
        assert_eq!(stored, repo.records);

        let before = store.list_records(DID).unwrap();
        let progress = follow.progress();
        let forged = repo.commit(
            "3kaaaaaaaaa03",
            3,
            &[("create", "forged", Some("not signed for"))],
            Lie::WrongOpCid,
        );
        assert!(
            follow
                .apply_verified_frame(&mut store, &forged, &key())
                .is_err()
        );
        let (_, other) = signing_key(23);
        let honest = repo.commit("3kaaaaaaaaa04", 4, &[("delete", "seed0", None)], Lie::None);
        assert!(matches!(
            follow.apply_verified_frame(&mut store, &honest, &other),
            Err(Error::Signature(_))
        ));
        assert_eq!(store.list_records(DID).unwrap(), before);
        assert_eq!(follow.progress(), progress);
    }

    /// Oracle: frames the follow filters anyway pass through without a
    /// key check — another event type, or a commit for another DID.
    #[test]
    fn filtered_frames_need_no_proof() {
        let mut store = MemoryRecordStore::new();
        let mut follow = LiveFollow::new(DID, None, None);
        let identity = frame(
            &Value::Map(vec![("did".to_owned(), Value::Text(DID.to_string()))]),
            "#identity",
        );
        assert!(
            follow
                .apply_verified_frame(&mut store, &identity, &key())
                .unwrap()
                .filtered
        );
        let mut other_follow = LiveFollow::new("did:plc:notthisone", None, None);
        let (_, first) = seeded();
        assert!(
            other_follow
                .apply_verified_frame(&mut store, &first, &signing_key(99).1)
                .unwrap()
                .filtered
        );
    }

    #[test]
    fn trailing_bytes_after_commit_body_are_refused() {
        let (_, mut first) = seeded();
        first.push(0x00);
        assert!(matches!(
            verify_firehose_commit(&first, &key()),
            Err(Error::Live(_))
        ));
    }

    #[test]
    fn car_header_missing_commit_root_is_refused() {
        let (_, first) = seeded();
        let (_, header_len) = Value::decode(&first).unwrap();
        let body = Value::decode_exact(&first[header_len..]).unwrap();
        let blocks = body.get("blocks").unwrap().as_bytes().unwrap();
        let car = CarArchive::read(blocks).unwrap();
        let wrong_root = Cid::for_bytes(b"unrelated-root");
        let rewritten_car = CarArchive::write(&[wrong_root], &car.blocks).unwrap();

        let mut entries = body.as_map().unwrap().clone();
        for (k, v) in &mut entries {
            if k == "blocks" {
                *v = Value::Bytes(rewritten_car.clone());
            }
        }
        let bad_frame = frame(&Value::Map(entries), "#commit");
        assert!(matches!(
            verify_firehose_commit(&bad_frame, &key()),
            Err(Error::Commit(_))
        ));
    }
}

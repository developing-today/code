//! Property-based audit tests for `id_store::collab_graph::witness::exchange`.
//!
//! Covers bounded offline fork-proof export (`DocumentLog::fork_proof`),
//! idempotent divergent checkpoint exchange (`DocumentLog::sync_fork_proof`),
//! exact `AuthorCollision` reporting without mutating the live author log,
//! fail-closed rejection of tampered/truncated/noncanonical proofs, wrong
//! owner/build/doc/fold rejection, and `ForkSync`/`AuthorCollision` value invariants.
//!
//! Refs #32509.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anyhow::{Result, ensure};
use id_store::collab_graph::witness::exchange::{AuthorCollision, ForkSync};
use id_store::collab_graph::witness::merge::MergeAuthority;
use id_store::collab_graph::{
    Batch, Descriptor, DocumentLog, Session, Snapshot, Through, witness::NoteWitness,
};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use serde_json::{Value, json};

fn graph_id(ch: &str) -> String {
    format!("content/raw-blake3-256.{}", ch.repeat(64))
}

fn pm_doc(text: &str) -> Value {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
}

struct ExchangeReplica {
    log: DocumentLog,
    key: SigningKey,
    owner: [u8; 32],
    doc: String,
    descriptor: Descriptor,
}

impl ExchangeReplica {
    fn open_pair(dir: &std::path::Path, key_byte: u8, base_text: &str) -> Result<(Self, Self)> {
        let a = Self::open_one(&dir.join("local.redb"), key_byte, base_text)?;
        let b = Self::open_one(&dir.join("peer.redb"), key_byte, base_text)?;
        Ok((a, b))
    }

    fn open_one(path: &std::path::Path, key_byte: u8, base_text: &str) -> Result<Self> {
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64),
            "namespace",
            &graph_id("d"),
            "rich",
            &graph_id("e"),
            "private",
        )?;
        let (descriptor, witness) =
            NoteWitness::create(&key, &template, &pm_doc(base_text), [1; 32])?;
        log.save_verified(
            &descriptor,
            &[],
            None,
            &pm_doc(base_text),
            &witness,
            owner,
            |_, _, _| Ok(()),
        )?;
        Ok(Self {
            log,
            key,
            owner,
            doc: descriptor.id()?,
            descriptor,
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

    fn commit_offline_edit(
        &self,
        session: &Session,
        ch: &str,
        result_text: &str,
    ) -> Result<Snapshot> {
        let step = json!({"stepType":"replace","from":1,"to":1,
            "slice":{"content":[{"type":"text","text":ch}]}});
        let frame = rmp_serde::to_vec(&(1_u8, 0_u64, [step.clone()], 7_u8))?;
        let signed = self.log.sign(session, &self.key, &graph_id("c"), &frame)?;
        let batch = self.log.accept(
            session,
            &signed,
            |b| b.authority == graph_id("c"),
            |steps| {
                ensure!(steps == [step], "step mismatch");
                Ok(())
            },
        )?;
        let through: Through = batch.through();
        let witness = NoteWitness::revise(
            &self.key,
            &self.descriptor,
            vec![self.descriptor.origin.clone()],
            Some(through.clone()),
            &pm_doc(result_text),
        )?;
        self.log.save_verified(
            &self.descriptor,
            std::slice::from_ref(&self.descriptor.origin),
            Some(through),
            &pm_doc(result_text),
            &witness,
            self.owner,
            |_, _, _| Ok(()),
        )
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    /// Exchanging an offline fork proof between two divergent replicas reports
    /// `ForkSync::Divergent` with lexically sorted heads and an exact
    /// `AuthorCollision` at sequence 0, is idempotent on replay, and never
    /// overwrites the local live author log.
    #[test]
    fn fork_proof_export_and_sync_divergent_idempotence(
        key_byte in 1_u8..250_u8,
        left_ch in "[a-m]{1,4}",
        right_ch in "[n-z]{1,4}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (local, peer) = ExchangeReplica::open_pair(dir.path(), key_byte, "base").unwrap();
        let session = local.session("offline-sess", &local.descriptor.origin);
        let left_text = format!("{left_ch}base");
        let right_text = format!("{right_ch}base");

        let left_snap = local.commit_offline_edit(&session, &left_ch, &left_text).unwrap();
        let right_snap = peer.commit_offline_edit(&session, &right_ch, &right_text).unwrap();

        let build = graph_id("e");
        let auth = MergeAuthority {
            owner: local.owner,
            ceiling: "private",
            build: &build,
        };
        let allow = |b: &Batch| b.authority == graph_id("c");
        let peer_proof = peer.log.fork_proof(&peer.doc, &right_snap.head, &auth, allow).unwrap();

        let local_before = local.log.batches(&session, "private").unwrap();
        let peer_batches = peer.log.batches(&session, "private").unwrap();

        let mut expected_heads = vec![left_snap.head.clone(), right_snap.head.clone()];
        expected_heads.sort();

        for _ in 0..2 {
            let sync = local
                .log
                .sync_fork_proof(&local.doc, &peer_proof, &auth, allow, |_, _, _| {
                    Ok(pm_doc(&right_text))
                })
                .unwrap();
            match sync {
                ForkSync::Divergent { heads, collisions } => {
                    prop_assert_eq!(heads, expected_heads.clone());
                    prop_assert_eq!(collisions.len(), 1);
                    prop_assert_eq!(collisions[0].sequence, 0);
                    prop_assert_eq!(&collisions[0].local, &local_before[0].0.operation);
                    prop_assert_eq!(&collisions[0].received, &peer_batches[0].0.operation);
                }
                ForkSync::Single { .. } => {
                    prop_assert!(false, "expected Divergent ForkSync for conflicting offline heads");
                }
            }
            // Local live author log must remain untouched.
            prop_assert_eq!(local.log.batches(&session, "private").unwrap(), local_before.clone());
        }
    }

    /// Unauthorized export, wrong owner key, denied batch predicate, and
    /// mismatched fold output all fail closed without altering local `latest`.
    #[test]
    fn fork_proof_rejects_unauthorized_owner_predicate_or_fold_mismatch(
        key_byte in 1_u8..250_u8,
        left_ch in "[a-m]{1,3}",
        right_ch in "[n-z]{1,3}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (local, peer) = ExchangeReplica::open_pair(dir.path(), key_byte, "seed").unwrap();
        let session = local.session("offline-auth", &local.descriptor.origin);
        let left_text = format!("{left_ch}seed");
        let right_text = format!("{right_ch}seed");

        let left_snap = local.commit_offline_edit(&session, &left_ch, &left_text).unwrap();
        let right_snap = peer.commit_offline_edit(&session, &right_ch, &right_text).unwrap();

        let build = graph_id("e");
        let auth = MergeAuthority {
            owner: local.owner,
            ceiling: "private",
            build: &build,
        };
        let allow = |b: &Batch| b.authority == graph_id("c");

        // Export refused when authorized returns false.
        prop_assert!(peer.log.fork_proof(&peer.doc, &right_snap.head, &auth, |_| false).is_err());

        let peer_proof = peer.log.fork_proof(&peer.doc, &right_snap.head, &auth, allow).unwrap();

        // Wrong owner rejected.
        let wrong_owner = MergeAuthority {
            owner: [key_byte.wrapping_add(1); 32],
            ..auth
        };
        let fork_rejected_1 = local
            .log
            .sync_fork_proof(&local.doc, &peer_proof, &wrong_owner, allow, |_, _, _| {
                Ok(pm_doc(&right_text))
            })
            .is_err();
        prop_assert!(fork_rejected_1);

        // Denied predicate rejected.
        let fork_rejected_2 = local
            .log
            .sync_fork_proof(&local.doc, &peer_proof, &auth, |_| false, |_, _, _| {
                Ok(pm_doc(&right_text))
            })
            .is_err();
        prop_assert!(fork_rejected_2);

        // Mismatched fold output rejected.
        let fork_rejected_3 = local
            .log
            .sync_fork_proof(&local.doc, &peer_proof, &auth, allow, |_, _, _| {
                Ok(pm_doc("wrong-fold-output"))
            })
            .is_err();
        prop_assert!(fork_rejected_3);

        // Local head remains strictly on left_snap.
        prop_assert_eq!(local.log.latest(&local.doc, "private").unwrap().0.head, left_snap.head);
    }

    /// Truncated, whitespace-padded (noncanonical), or garbage proof payloads
    /// are rejected fail-closed by `sync_fork_proof`.
    #[test]
    fn sync_fork_proof_rejects_truncated_noncanonical_or_garbage_bytes(
        key_byte in 1_u8..250_u8,
        cut in 1_usize..16_usize,
        garbage in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (local, peer) = ExchangeReplica::open_pair(dir.path(), key_byte, "orig").unwrap();
        let session = local.session("offline-corrupt", &local.descriptor.origin);
        let _left = local.commit_offline_edit(&session, "a", "aorig").unwrap();
        let right = peer.commit_offline_edit(&session, "z", "zorig").unwrap();

        let build = graph_id("e");
        let auth = MergeAuthority {
            owner: local.owner,
            ceiling: "private",
            build: &build,
        };
        let allow = |b: &Batch| b.authority == graph_id("c");
        let proof = peer.log.fork_proof(&peer.doc, &right.head, &auth, allow).unwrap();

        // Truncated proof rejected.
        let trunc_len = proof.len().saturating_sub(cut);
        let fork_rejected_4 = local
            .log
            .sync_fork_proof(&local.doc, &proof[..trunc_len], &auth, allow, |_, _, _| {
                Ok(pm_doc("zorig"))
            })
            .is_err();
        prop_assert!(fork_rejected_4);

        // Trailing space breaks canonical JSON byte equality.
        let mut noncanonical = proof;
        noncanonical.push(b' ');
        let fork_rejected_5 = local
            .log
            .sync_fork_proof(&local.doc, &noncanonical, &auth, allow, |_, _, _| {
                Ok(pm_doc("zorig"))
            })
            .is_err();
        prop_assert!(fork_rejected_5);

        // Arbitrary garbage rejected.
        let fork_rejected_6 = local
            .log
            .sync_fork_proof(&local.doc, &garbage, &auth, allow, |_, _, _| {
                Ok(pm_doc("zorig"))
            })
            .is_err();
        prop_assert!(fork_rejected_6);
    }

    /// Supplying a foreign doc ID or mismatched editor build fails closed.
    #[test]
    fn sync_fork_proof_rejects_foreign_doc_or_wrong_editor_build(
        key_byte in 1_u8..250_u8,
        foreign_doc in "[a-f0-9]{8,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (local, peer) = ExchangeReplica::open_pair(dir.path(), key_byte, "orig").unwrap();
        let session = local.session("offline-scope", &local.descriptor.origin);
        let _left = local.commit_offline_edit(&session, "b", "borig").unwrap();
        let right = peer.commit_offline_edit(&session, "y", "yorig").unwrap();

        let build = graph_id("e");
        let auth = MergeAuthority {
            owner: local.owner,
            ceiling: "private",
            build: &build,
        };
        let allow = |b: &Batch| b.authority == graph_id("c");
        let proof = peer.log.fork_proof(&peer.doc, &right.head, &auth, allow).unwrap();

        if foreign_doc != local.doc {
            let fork_rejected_7 = local
                .log
                .sync_fork_proof(&foreign_doc, &proof, &auth, allow, |_, _, _| {
                    Ok(pm_doc("yorig"))
                })
                .is_err();
            prop_assert!(fork_rejected_7);
        }

        let wrong_build = graph_id("f");
        let bad_build_auth = MergeAuthority {
            build: &wrong_build,
            ..auth
        };
        let fork_rejected_8 = local
            .log
            .sync_fork_proof(&local.doc, &proof, &bad_build_auth, allow, |_, _, _| {
                Ok(pm_doc("yorig"))
            })
            .is_err();
        prop_assert!(fork_rejected_8);
    }

    /// `AuthorCollision` and `ForkSync` preserve value equality, clone fidelity,
    /// and panic-free `Debug` formatting across arbitrary identifiers and sequences.
    #[test]
    fn author_collision_and_fork_sync_value_invariants(
        author in "[a-f0-9]{8,64}",
        sequence in any::<u64>(),
        local_op in "[a-f0-9]{8,64}",
        received_op in "[a-f0-9]{8,64}",
        heads in prop::collection::vec("[a-f0-9]{8,64}", 1..=4),
    ) {
        let collision = AuthorCollision {
            author,
            sequence,
            local: local_op,
            received: received_op,
        };
        prop_assert_eq!(&collision.clone(), &collision);
        let collision_debug = format!("{collision:?}");
        prop_assert!(!collision_debug.is_empty());

        let single = ForkSync::Single {
            head: heads[0].clone(),
            collisions: vec![collision.clone()],
        };
        let divergent = ForkSync::Divergent {
            heads,
            collisions: vec![collision],
        };
        prop_assert_eq!(&single.clone(), &single);
        prop_assert_eq!(&divergent.clone(), &divergent);
        prop_assert_ne!(&single, &divergent);
    }
}

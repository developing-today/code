//! Property-based tests for `id_sync::registry`.
//!
//! Covers `SignedRegistryList` CBOR round-trips, determinism, `verify` / `verify_from`,
//! `Registry::resume`, `include` / `delist` / `retire_quietly` state transitions,
//! `MAX_POLICY_CHARS` / `MAX_REASON_CHARS` bounds, `Registry::import` mirroring
//! classification, and shape/provenance tamper rejections (Refs #10707, Refs #1068,
//! Refs #18855).

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{
    MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList, Tombstone,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;
const DAY: u64 = 24 * 60 * 60;

fn make_signed_world(
    seed: [u8; 32],
    name: &str,
    tag: &str,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, String> {
    let key = SigningKey::from_bytes(&seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: seed,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: if tag.is_empty() {
            Vec::new()
        } else {
            vec![tag.to_owned()]
        },
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).map_err(|e| format!("{e}"))
}

proptest! {
    /// Publishing a registry produces deterministic CBOR bytes that round-trip
    /// identically, verify under the registry key (and reject other keys), support
    /// binary-search lookups and `live_entries`, and resume cleanly.
    #[test]
    fn prop_publish_cbor_roundtrip_determinism_and_resume_invariants(
        reg_seed in any::<[u8; 32]>(),
        other_reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        delisted_world in any::<[u8; 32]>(),
        policy in "[a-z0-9 _.-]{1,40}",
        reason in "[a-z0-9 _.-]{0,40}",
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let other_pk = SigningKey::from_bytes(&other_reg_seed).verifying_key().to_bytes();
        prop_assume!(other_pk != reg_key.verifying_key().to_bytes());

        let w1 = make_signed_world(w1_seed, "alpha", "calm", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 2 * DAY);
        let w2 = make_signed_world(w2_seed, "beta", "busy", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 5 * DAY);
        prop_assert!(w1.is_ok() && w2.is_ok());

        if let (Ok(a1), Ok(a2)) = (w1, w2) {
            let id1 = a1.announcement.world_id;
            let id2 = a2.announcement.world_id;
            prop_assume!(id1 != id2 && delisted_world != id1 && delisted_world != id2);

            let reg_res = Registry::new(reg_key.clone(), policy);
            prop_assert!(reg_res.is_ok());
            if let Ok(mut reg) = reg_res {
                prop_assert!(reg.include(a1.clone(), BASE_NOW).is_ok());
                prop_assert!(reg.include(a2.clone(), BASE_NOW).is_ok());
                prop_assert!(reg.delist(delisted_world, &reason, BASE_NOW).is_ok());

                let pub1 = reg.publish(BASE_NOW);
                let pub2 = reg.publish(BASE_NOW);
                prop_assert!(pub1.is_ok() && pub2.is_ok());
                if let (Ok(list1), Ok(list2)) = (pub1, pub2) {
                    prop_assert_eq!(&list1, &list2);
                    prop_assert!(list1.verify().is_ok());
                    prop_assert!(list1.verify_from(&reg.registry_key()).is_ok());
                    prop_assert!(list1.verify_from(&other_pk).is_err());

                    prop_assert_eq!(list1.list.entries.len(), 2);
                    prop_assert_eq!(list1.list.tombstones.len(), 1);
                    prop_assert_eq!(list1.list.entry(&id1).map(|e| &e.announcement), Some(&a1));
                    prop_assert_eq!(list1.list.entry(&id2).map(|e| &e.announcement), Some(&a2));
                    prop_assert_eq!(list1.list.tombstone(&delisted_world).map(|t| t.reason.as_str()), Some(reason.as_str()));
                    prop_assert_eq!(list1.list.live_entries(BASE_NOW).count(), 2);
                    prop_assert_eq!(list1.list.live_entries(BASE_NOW + 3 * DAY).count(), 1);

                    let bytes = list1.to_bytes();
                    prop_assert!(bytes.is_ok());
                    if let Ok(raw) = bytes {
                        let decoded = SignedRegistryList::from_bytes(&raw);
                        prop_assert!(decoded.is_ok());
                        if let Ok(dec) = decoded {
                            prop_assert_eq!(&dec, &list1);
                            prop_assert!(dec.verify().is_ok());
                        }
                    }

                    // Resume with matching key reproduces identical list; wrong key fails.
                    let resumed = Registry::resume(reg_key, &list1);
                    prop_assert!(resumed.is_ok());
                    if let Ok(mut res_reg) = resumed {
                        if let Ok(repub) = res_reg.publish(BASE_NOW) {
                            prop_assert_eq!(&repub, &list1);
                        }
                    }
                    let wrong_resume = Registry::resume(SigningKey::from_bytes(&other_reg_seed), &list1);
                    prop_assert!(wrong_resume.is_err());
                }
            }
        }
    }

    /// `include` enforces `Visibility::Listed`, expiry, idempotency on exact replay,
    /// strict `seq` advancement, and `Registry::new` / `delist` cap policy/reason lengths.
    #[test]
    fn prop_include_idempotency_seq_monotonicity_and_caps(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        base_seq in 2u64..1000u64,
        extra_chars in 1usize..=16usize,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let too_long_policy = "p".repeat(MAX_POLICY_CHARS + extra_chars);
        prop_assert!(Registry::new(reg_key.clone(), too_long_policy).is_err());

        if let Ok(mut reg) = Registry::new(reg_key, "valid policy") {
            let too_long_reason = "r".repeat(MAX_REASON_CHARS + extra_chars);
            prop_assert!(reg.delist([9u8; 32], &too_long_reason, BASE_NOW).is_err());

            if let Ok(unlisted) = make_signed_world(
                world_seed,
                "quiet",
                "",
                base_seq,
                Visibility::Unlisted,
                BASE_NOW,
                BASE_NOW + DAY,
            ) {
                prop_assert!(reg.include(unlisted, BASE_NOW).is_err());
            }

            if let Ok(listed) = make_signed_world(
                world_seed,
                "open",
                "tag",
                base_seq,
                Visibility::Listed,
                BASE_NOW,
                BASE_NOW + DAY,
            ) {
                // Expired at expires_at -> rejected.
                prop_assert!(reg.include(listed.clone(), BASE_NOW + DAY).is_err());

                // First include succeeds; exact replay is idempotent with same registry_seq.
                let seq1 = reg.include(listed.clone(), BASE_NOW);
                prop_assert!(seq1.is_ok());
                let seq2 = reg.include(listed, BASE_NOW + 10);
                prop_assert_eq!(seq1.as_ref().ok(), seq2.as_ref().ok());

                // Older seq -> rejected.
                if let Ok(older) = make_signed_world(
                    world_seed,
                    "open-old",
                    "tag",
                    base_seq - 1,
                    Visibility::Listed,
                    BASE_NOW,
                    BASE_NOW + DAY,
                ) {
                    prop_assert!(reg.include(older, BASE_NOW).is_err());
                }

                // Strictly newer seq -> accepted and advances registry seq.
                if let Ok(newer) = make_signed_world(
                    world_seed,
                    "open-v2",
                    "tag",
                    base_seq + 1,
                    Visibility::Listed,
                    BASE_NOW,
                    BASE_NOW + DAY,
                ) {
                    let seq3 = reg.include(newer, BASE_NOW + 20);
                    prop_assert!(seq3.is_ok());
                    if let (Ok(s2), Ok(s3)) = (seq2, seq3) {
                        prop_assert!(s3 > s2);
                    }
                }
            }
        }
    }

    /// `delist` removes an entry and adds a tombstone, re-including removes the
    /// tombstone, and `retire_quietly` removes an entry without creating a tombstone
    /// or advancing `seq`.
    #[test]
    fn prop_delist_relist_and_retire_quietly_state_transitions(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        absent_id in any::<[u8; 32]>(),
        reason in "[a-z0-9 ]{1,30}",
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        if let (Ok(mut reg), Ok(ann)) = (
            Registry::new(reg_key, "policy"),
            make_signed_world(world_seed, "harbor", "calm", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 2 * DAY),
        ) {
            let wid = ann.announcement.world_id;
            prop_assume!(absent_id != wid);

            prop_assert!(!reg.retire_quietly(&absent_id));
            prop_assert!(reg.include(ann.clone(), BASE_NOW).is_ok());

            // Delist -> tombstone present, entry absent.
            prop_assert!(reg.delist(wid, &reason, BASE_NOW + 5).is_ok());
            if let Ok(published) = reg.publish(BASE_NOW + 5) {
                prop_assert!(published.list.entry(&wid).is_none());
                prop_assert!(published.list.tombstone(&wid).is_some());
            }

            // Re-include -> tombstone removed, entry restored.
            prop_assert!(reg.include(ann, BASE_NOW + 10).is_ok());
            let seq_before_retire = reg.publish(BASE_NOW + 10).map(|l| l.list.seq).ok();

            // Retire quietly -> entry removed, no tombstone, seq unchanged.
            prop_assert!(reg.retire_quietly(&wid));
            prop_assert!(!reg.retire_quietly(&wid));
            if let Ok(after_retire) = reg.publish(BASE_NOW + 10) {
                prop_assert!(after_retire.verify().is_ok());
                prop_assert!(after_retire.list.entry(&wid).is_none());
                prop_assert!(after_retire.list.tombstone(&wid).is_none());
                prop_assert_eq!(Some(after_retire.list.seq), seq_before_retire);
            }
        }
    }

    /// `Registry::import` routes source entries into `included`, `declined`,
    /// `delisted_here`, `expired`, and `kept_own`, reports `source_tombstones` without
    /// applying them, and preserves verbatim world-signed announcement bytes.
    #[test]
    fn prop_mirror_import_policy_expiry_tombstone_and_version_precedence(
        src_seed in any::<[u8; 32]>(),
        mir_seed in any::<[u8; 32]>(),
        w_accept_seed in any::<[u8; 32]>(),
        w_decline_seed in any::<[u8; 32]>(),
        w_delist_seed in any::<[u8; 32]>(),
        w_expire_seed in any::<[u8; 32]>(),
        src_tomb_id in any::<[u8; 32]>(),
    ) {
        let a_ok = make_signed_world(w_accept_seed, "keep", "allow", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 3 * DAY);
        let a_no = make_signed_world(w_decline_seed, "skip", "deny", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 3 * DAY);
        let a_del = make_signed_world(w_delist_seed, "ban", "allow", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 3 * DAY);
        let a_exp = make_signed_world(w_expire_seed, "old", "allow", 1, Visibility::Listed, BASE_NOW, BASE_NOW + 60);

        if let (Ok(ok_w), Ok(no_w), Ok(del_w), Ok(exp_w)) = (a_ok, a_no, a_del, a_exp) {
            let ids = [
                ok_w.announcement.world_id,
                no_w.announcement.world_id,
                del_w.announcement.world_id,
                exp_w.announcement.world_id,
                src_tomb_id,
            ];
            let unique_count = ids.iter().collect::<std::collections::BTreeSet<_>>().len();
            prop_assume!(unique_count == 5);

            if let (Ok(mut src), Ok(mut mir)) = (
                Registry::new(SigningKey::from_bytes(&src_seed), "source"),
                Registry::new(SigningKey::from_bytes(&mir_seed), "mirror"),
            ) {
                prop_assert!(src.include(ok_w.clone(), BASE_NOW).is_ok());
                prop_assert!(src.include(no_w.clone(), BASE_NOW).is_ok());
                prop_assert!(src.include(del_w.clone(), BASE_NOW).is_ok());
                prop_assert!(src.include(exp_w.clone(), BASE_NOW).is_ok());
                prop_assert!(src.delist(src_tomb_id, "source-delist", BASE_NOW).is_ok());

                prop_assert!(mir.delist(del_w.announcement.world_id, "mirror-delist", BASE_NOW).is_ok());

                if let Ok(src_list) = src.publish(BASE_NOW) {
                    let import_now = BASE_NOW + 120; // exp_w has expired
                    let rep = mir.import(&src_list, Some(&src.registry_key()), import_now, |a| {
                        a.announcement.tags.iter().any(|t| t == "allow")
                    });
                    prop_assert!(rep.is_ok());
                    if let Ok(report) = rep {
                        prop_assert_eq!(report.included, vec![ok_w.announcement.world_id]);
                        prop_assert_eq!(report.declined, vec![no_w.announcement.world_id]);
                        prop_assert_eq!(report.delisted_here, vec![del_w.announcement.world_id]);
                        prop_assert_eq!(report.expired, vec![exp_w.announcement.world_id]);
                        prop_assert_eq!(report.source_tombstones, vec![src_tomb_id]);
                    }

                    // Re-importing the same list keeps own announcement.
                    let rep2 = mir.import(&src_list, None, import_now + 1, |_| true);
                    if let Ok(report2) = rep2 {
                        prop_assert_eq!(report2.kept_own, vec![ok_w.announcement.world_id]);
                    }

                    if let Ok(mir_list) = mir.publish(import_now + 1) {
                        prop_assert!(mir_list.verify_from(&mir.registry_key()).is_ok());
                        prop_assert!(mir_list.list.tombstone(&src_tomb_id).is_none());
                        prop_assert_eq!(
                            mir_list.list.entry(&ok_w.announcement.world_id).map(|e| &e.announcement),
                            Some(&ok_w)
                        );
                    }
                }
            }
        }
    }

    /// `SignedRegistryList::verify` rejects signature bit-flips, policy tampering,
    /// out-of-order entries, listed+delisted collisions, and forged announcement edits
    /// even when the registry re-signs the list.
    #[test]
    fn prop_verify_rejects_tampered_list_signature_shape_and_forged_entry(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64usize,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let a1 = make_signed_world(w1_seed, "one", "", 1, Visibility::Listed, BASE_NOW, BASE_NOW + DAY);
        let a2 = make_signed_world(w2_seed, "two", "", 1, Visibility::Listed, BASE_NOW, BASE_NOW + DAY);

        if let (Ok(w1), Ok(w2), Ok(mut reg)) = (a1, a2, Registry::new(reg_key.clone(), "policy")) {
            prop_assume!(w1.announcement.world_id != w2.announcement.world_id);
            prop_assert!(reg.include(w1, BASE_NOW).is_ok());
            prop_assert!(reg.include(w2, BASE_NOW).is_ok());

            if let Ok(published) = reg.publish(BASE_NOW) {
                // 1. Signature bit-flip
                let mut bad_sig = published.clone();
                bad_sig.signature[flip_idx] ^= 0x01;
                prop_assert!(bad_sig.verify().is_err());

                // 2. Out-of-order entries (even if re-signed)
                let mut unordered = published.list.clone();
                unordered.entries.reverse();
                if let Ok(body) = unordered.encode_body() {
                    let signed = SignedRegistryList {
                        list: unordered,
                        signature: reg_key.sign(&body).to_bytes(),
                    };
                    prop_assert!(signed.verify().is_err());
                }

                // 3. World both listed and delisted (even if re-signed)
                let mut both = published.list.clone();
                let target_wid = both.entries[0].announcement.announcement.world_id;
                both.seq = both.seq.saturating_add(1);
                both.tombstones.push(Tombstone {
                    world_id: target_wid,
                    removed_at: BASE_NOW,
                    reason: String::new(),
                    registry_seq: both.seq,
                });
                if let Ok(body) = both.encode_body() {
                    let signed = SignedRegistryList {
                        list: both,
                        signature: reg_key.sign(&body).to_bytes(),
                    };
                    prop_assert!(signed.verify().is_err());
                }

                // 4. Forged announcement edit re-signed by registry key
                let mut forged = published.list;
                forged.entries[0].announcement.announcement.name = "forged-name".to_owned();
                if let Ok(body) = forged.encode_body() {
                    let signed = SignedRegistryList {
                        list: forged,
                        signature: reg_key.sign(&body).to_bytes(),
                    };
                    prop_assert!(signed.verify().is_err());
                }
            }
        }
    }
}

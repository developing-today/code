//! Property-based tests for `id_sync::artifact`.
//!
//! Covers disjoint `record_profile` first-byte classification, canonical
//! `is_friend_request_id` validation, `SignedArtifact` round-trips, tamper
//! detection, and `after`-frontier rules, known-kind boundary enforcement and
//! unknown-kind forward compatibility, `ArtifactLog` chain invariants
//! (deduplication, fork/gap/prev refusal, paging), and `check_home_declared`
//! `ParseMode` boundaries.

use ed25519_dalek::SigningKey;
use id_core::Refusal;
use id_sync::artifact::{
    ArtifactLog, Document, FriendRemove, HomeDeclared, HomeServer, Kind, MAX_AFTER,
    MAX_DOCUMENT_BYTES, MAX_FRIEND_REMOVE_REQUESTS, MAX_HOME_SERVERS, MAX_WORLD_ID_BYTES,
    ParseMode, ProfileError, RecordProfile, SignedArtifact, Stored, Tag, check_home_declared,
    is_friend_request_id, record_profile,
};
use iroh::SecretKey;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn author_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn endpoint_str(seed: [u8; 32]) -> String {
    SecretKey::from_bytes(&seed).public().to_string()
}

fn is_forbidden(err: &anyhow::Error) -> bool {
    matches!(err.downcast_ref::<Refusal>(), Some(Refusal::Forbidden(_)))
}

fn is_unauthenticated(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<Refusal>(),
        Some(Refusal::Unauthenticated(_))
    )
}

fn is_conflict(err: &anyhow::Error) -> bool {
    matches!(err.downcast_ref::<Refusal>(), Some(Refusal::Conflict(_)))
}

#[test]
fn record_profile_exhaustive_first_byte_disjointness() {
    assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
    for byte in 0_u8..=u8::MAX {
        let got = record_profile(&[byte]);
        match byte {
            b'{' => assert_eq!(got, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => assert_eq!(got, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => assert_eq!(got, Err(ProfileError::Unrecognized(other))),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn record_profile_ignores_trailing_bytes(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut buf = Vec::with_capacity(tail.len() + 1);
        buf.push(first);
        buf.extend_from_slice(&tail);
        prop_assert_eq!(record_profile(&buf), record_profile(&[first]));
    }

    #[test]
    fn friend_request_id_accepts_only_32_lowercase_hex(
        raw in any::<[u8; 16]>(),
        bad_len in prop::collection::vec(b'a'..=b'f', 0..64)
            .prop_filter("len != 32", |v| v.len() != 32),
        bad_pos in 0_usize..32_usize,
        bad_byte in (0x20_u8..=0x7e_u8)
            .prop_filter("not lower hex", |b| !b.is_ascii_digit() && !(b'a'..=b'f').contains(b)),
    ) {
        let canonical = hex_encode(&raw);
        prop_assert!(is_friend_request_id(&canonical));

        if canonical.bytes().any(|b| (b'a'..=b'f').contains(&b)) {
            prop_assert!(!is_friend_request_id(&canonical.to_ascii_uppercase()));
        }

        if let Ok(bad_len_str) = std::str::from_utf8(&bad_len) {
            prop_assert!(!is_friend_request_id(bad_len_str));
        }

        let mut mutated = canonical.into_bytes();
        mutated[bad_pos] = bad_byte;
        if let Ok(mutated_str) = std::str::from_utf8(&mutated) {
            prop_assert!(!is_friend_request_id(mutated_str));
        }
    }

    #[test]
    fn signed_artifact_roundtrip_tamper_and_after_frontier(
        seed in any::<[u8; 32]>(),
        seq in 1_u64..1000_u64,
        media_type in "[a-z]{1,12}/[a-z0-9.+-]{1,16}",
        text in "[a-zA-Z0-9 _-]{0,64}",
        after_raw in prop::collection::btree_set(any::<[u8; 32]>(), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let after: Vec<String> = after_raw.iter().map(|b| hex_encode(b)).collect();
        let doc = Document {
            media_type,
            content: serde_json::json!({ "text": text }),
        };
        let Ok((kind_name, body)) = Kind::Document(doc.clone()).encode() else {
            return Err(TestCaseError::fail("Kind::Document::encode failed"));
        };

        let Ok(artifact) = SignedArtifact::sign_after(
            &key,
            seq,
            "",
            kind_name,
            body.clone(),
            after.clone(),
        ) else {
            return Err(TestCaseError::fail("SignedArtifact::sign_after failed"));
        };

        prop_assert!(artifact.verify().is_ok());
        let Ok(parsed) = artifact.parsed() else {
            return Err(TestCaseError::fail("SignedArtifact::parsed failed"));
        };
        prop_assert_eq!(parsed, Some(Kind::Document(doc)));

        // seq == 0 is refused.
        prop_assert!(SignedArtifact::sign(&key, 0, "", kind_name, body.clone()).is_err());

        // Tampering with seq fails authenticity with Refusal::Unauthenticated.
        let mut tampered_seq = artifact.clone();
        tampered_seq.seq = seq + 1;
        let Err(err) = tampered_seq.verify() else {
            return Err(TestCaseError::fail("tampered seq should fail verify"));
        };
        prop_assert!(is_unauthenticated(&err));

        // Tampering with prev fails authenticity.
        let mut tampered_prev = artifact.clone();
        tampered_prev.prev = "00".to_owned();
        let Err(err) = tampered_prev.verify() else {
            return Err(TestCaseError::fail("tampered prev should fail verify"));
        };
        prop_assert!(is_unauthenticated(&err));

        // Duplicate entry in `after` is refused as Forbidden.
        if let Some(first) = after.first() {
            let dup = vec![first.clone(), first.clone()];
            let Err(err) = SignedArtifact::sign_after(&key, seq, "", kind_name, body.clone(), dup) else {
                return Err(TestCaseError::fail("duplicate after should fail"));
            };
            prop_assert!(is_forbidden(&err));
        }

        // More than MAX_AFTER entries in `after` is refused as Forbidden.
        let too_many: Vec<String> = (0..=MAX_AFTER)
            .map(|i| {
                let mut bytes = [0_u8; 32];
                bytes[..8].copy_from_slice(&i.to_le_bytes());
                hex_encode(&bytes)
            })
            .collect();
        let Err(err) = SignedArtifact::sign_after(&key, seq, "", kind_name, body, too_many) else {
            return Err(TestCaseError::fail("oversized after should fail"));
        };
        prop_assert!(is_forbidden(&err));
    }

    #[test]
    fn known_kind_boundaries_and_unknown_kind_forward_compat(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        subject_raw in any::<[u8; 32]>(),
        tag_name in "[a-z0-9_-]{1,32}",
        tag_val in prop::option::of("[a-zA-Z0-9 _-]{0,64}"),
        req_raw in prop::collection::btree_set(any::<[u8; 16]>(), 0..=MAX_FRIEND_REMOVE_REQUESTS),
        unknown_suffix in "[a-z0-9_]{1,12}",
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let author_a = author_hex(&key_a);
        let author_b = author_hex(&key_b);

        // Valid Tag round-trips.
        let tag = Tag {
            subject: hex_encode(&subject_raw),
            name: tag_name,
            value: tag_val,
        };
        let Ok((tag_kind, tag_body)) = Kind::Tag(tag.clone()).encode() else {
            return Err(TestCaseError::fail("Tag encode failed"));
        };
        let Ok(signed_tag) = SignedArtifact::sign(&key_a, 1, "", tag_kind, tag_body) else {
            return Err(TestCaseError::fail("Tag sign failed"));
        };
        let Ok(parsed_tag) = signed_tag.parsed() else {
            return Err(TestCaseError::fail("Tag parse failed"));
        };
        prop_assert_eq!(parsed_tag, Some(Kind::Tag(tag)));

        // Empty tag name is Forbidden.
        let bad_tag = Tag {
            subject: hex_encode(&subject_raw),
            name: String::new(),
            value: None,
        };
        let Ok((bad_tag_kind, bad_tag_body)) = Kind::Tag(bad_tag).encode() else {
            return Err(TestCaseError::fail("bad Tag encode failed"));
        };
        let Err(err) = SignedArtifact::sign(&key_a, 1, "", bad_tag_kind, bad_tag_body) else {
            return Err(TestCaseError::fail("empty tag name should fail"));
        };
        prop_assert!(is_forbidden(&err));

        // Oversized Document content (> MAX_DOCUMENT_BYTES) is Forbidden.
        let big_doc = Document {
            media_type: "text/plain".to_owned(),
            content: serde_json::Value::String("x".repeat(MAX_DOCUMENT_BYTES + 1)),
        };
        let Ok((doc_kind, doc_body)) = Kind::Document(big_doc).encode() else {
            return Err(TestCaseError::fail("big Document encode failed"));
        };
        let Err(err) = SignedArtifact::sign(&key_a, 1, "", doc_kind, doc_body) else {
            return Err(TestCaseError::fail("oversized doc should fail"));
        };
        prop_assert!(is_forbidden(&err));

        // FriendRemove invariants.
        let requests: Vec<String> = req_raw.iter().map(|r| hex_encode(r)).collect();
        if author_a != author_b {
            let fr = FriendRemove {
                a: author_a.clone(),
                b: author_b.clone(),
                requests: requests.clone(),
            };
            let Ok((fr_kind, fr_body)) = Kind::FriendRemove(fr.clone()).encode() else {
                return Err(TestCaseError::fail("FriendRemove encode failed"));
            };
            let Ok(signed_fr) = SignedArtifact::sign(&key_a, 1, "", fr_kind, fr_body) else {
                return Err(TestCaseError::fail("FriendRemove sign failed"));
            };
            let Ok(parsed_fr) = signed_fr.parsed() else {
                return Err(TestCaseError::fail("FriendRemove parse failed"));
            };
            prop_assert_eq!(parsed_fr, Some(Kind::FriendRemove(fr)));
        }

        // Self-friend removal is always Forbidden.
        let self_fr = FriendRemove {
            a: author_a.clone(),
            b: author_a,
            requests,
        };
        let Ok((self_fr_kind, self_fr_body)) = Kind::FriendRemove(self_fr).encode() else {
            return Err(TestCaseError::fail("self FriendRemove encode failed"));
        };
        let Err(err) = SignedArtifact::sign(&key_a, 1, "", self_fr_kind, self_fr_body) else {
            return Err(TestCaseError::fail("self FriendRemove should fail"));
        };
        prop_assert!(is_forbidden(&err));

        // Unknown kind stays envelope-only: signs, verifies, and parses to None.
        let unknown_kind = format!("x_future_{unknown_suffix}");
        let Ok(unknown_art) = SignedArtifact::sign(
            &key_a,
            1,
            "",
            &unknown_kind,
            serde_json::json!({ "opaque": 42 }),
        ) else {
            return Err(TestCaseError::fail("unknown kind sign failed"));
        };
        prop_assert!(unknown_art.verify().is_ok());
        let Ok(parsed_unknown) = unknown_art.parsed() else {
            return Err(TestCaseError::fail("unknown kind parse failed"));
        };
        prop_assert_eq!(parsed_unknown, None);
    }

    #[test]
    fn artifact_log_chain_invariants_and_paging(
        seed in any::<[u8; 32]>(),
        count in 1_usize..=8_usize,
        after_cursor in 0_u64..10_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = author_hex(&key);
        let mut log = ArtifactLog::default();
        let mut inserted = Vec::with_capacity(count);

        for idx in 0..count {
            let kind = Kind::Document(Document {
                media_type: "application/json".to_owned(),
                content: serde_json::json!({ "idx": idx }),
            });
            let Ok(art) = log.sign(&key, &kind) else {
                return Err(TestCaseError::fail("log.sign failed"));
            };
            let Ok(stored) = log.insert(art.clone()) else {
                return Err(TestCaseError::fail("log.insert failed"));
            };
            prop_assert_eq!(stored, Stored::New);
            inserted.push(art);
        }

        let Ok(expected_head) = u64::try_from(count) else {
            return Err(TestCaseError::fail("count to u64"));
        };
        prop_assert_eq!(log.head_seq(&author), expected_head);

        // Redelivery of any held artifact yields Stored::Duplicate.
        for art in &inserted {
            let Ok(dup) = log.insert(art.clone()) else {
                return Err(TestCaseError::fail("duplicate insert failed"));
            };
            prop_assert_eq!(dup, Stored::Duplicate);
        }

        // Conflicting artifact at seq 1 is refused as Refusal::Conflict and leaves log unchanged.
        let snapshot = log.clone();
        let Ok((doc_kind, conflict_body)) = Kind::Document(Document {
            media_type: "application/json".to_owned(),
            content: serde_json::json!({ "conflict": true }),
        }).encode() else {
            return Err(TestCaseError::fail("conflict encode failed"));
        };
        let Ok(conflict_art) = SignedArtifact::sign(&key, 1, "", doc_kind, conflict_body.clone()) else {
            return Err(TestCaseError::fail("conflict sign failed"));
        };
        let Err(err) = log.insert(conflict_art) else {
            return Err(TestCaseError::fail("conflict should be refused"));
        };
        prop_assert!(is_conflict(&err));
        prop_assert_eq!(&log, &snapshot);

        // Gap at head + 2 is refused as Refusal::Conflict.
        let Ok(gap_art) = SignedArtifact::sign(
            &key,
            expected_head + 2,
            &inserted[count - 1].hash,
            doc_kind,
            conflict_body.clone(),
        ) else {
            return Err(TestCaseError::fail("gap sign failed"));
        };
        let Err(err) = log.insert(gap_art) else {
            return Err(TestCaseError::fail("gap should be refused"));
        };
        prop_assert!(is_conflict(&err));
        prop_assert_eq!(&log, &snapshot);

        // Wrong prev at head + 1 is refused as Refusal::Conflict.
        let Ok(fork_art) = SignedArtifact::sign(
            &key,
            expected_head + 1,
            &hex_encode(&[0xab_u8; 32]),
            doc_kind,
            conflict_body,
        ) else {
            return Err(TestCaseError::fail("fork sign failed"));
        };
        let Err(err) = log.insert(fork_art) else {
            return Err(TestCaseError::fail("wrong prev should be refused"));
        };
        prop_assert!(is_conflict(&err));
        prop_assert_eq!(&log, &snapshot);

        // Paging from `after_cursor` yields exact ascending suffix.
        let mut cursor = after_cursor;
        let mut paged = Vec::new();
        loop {
            let batch = log.page(&author, cursor);
            if batch.is_empty() {
                break;
            }
            if let Some(last) = batch.last() {
                prop_assert!(last.seq > cursor);
                cursor = last.seq;
            }
            paged.extend(batch);
        }
        let expected_suffix: Vec<SignedArtifact> = inserted
            .into_iter()
            .filter(|a| a.seq > after_cursor)
            .collect();
        prop_assert_eq!(paged, expected_suffix);
    }

    #[test]
    fn check_home_declared_parse_mode_boundaries(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        extra_bytes in 1_usize..=16_usize,
    ) {
        let author_key = SigningKey::from_bytes(&author_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let author = author_hex(&author_key);
        let other = author_hex(&other_key);
        let ep = endpoint_str(ep_seed);

        // Over-bound world_id: Strict refuses, LegacyReceive and Replay accept.
        let over_bound = HomeDeclared {
            account: author.clone(),
            servers: vec![HomeServer {
                endpoint: ep.clone(),
                world_id: "w".repeat(MAX_WORLD_ID_BYTES + extra_bytes),
            }],
        };
        let Err(strict_err) = check_home_declared(&author, &over_bound, ParseMode::Strict) else {
            return Err(TestCaseError::fail("strict should refuse over-bound world_id"));
        };
        prop_assert!(is_forbidden(&strict_err));
        prop_assert!(check_home_declared(&author, &over_bound, ParseMode::LegacyReceive).is_ok());
        prop_assert!(check_home_declared(&author, &over_bound, ParseMode::Replay).is_ok());

        // Duplicate endpoint: Strict & LegacyReceive refuse, Replay accepts.
        let dup_ep = HomeDeclared {
            account: author.clone(),
            servers: vec![
                HomeServer {
                    endpoint: ep.clone(),
                    world_id: "w1".to_owned(),
                },
                HomeServer {
                    endpoint: ep.clone(),
                    world_id: "w2".to_owned(),
                },
            ],
        };
        prop_assert!(check_home_declared(&author, &dup_ep, ParseMode::Strict).is_err());
        prop_assert!(check_home_declared(&author, &dup_ep, ParseMode::LegacyReceive).is_err());
        prop_assert!(check_home_declared(&author, &dup_ep, ParseMode::Replay).is_ok());

        // Empty world_id: refused in all modes.
        let empty_world = HomeDeclared {
            account: author.clone(),
            servers: vec![HomeServer {
                endpoint: ep.clone(),
                world_id: String::new(),
            }],
        };
        prop_assert!(check_home_declared(&author, &empty_world, ParseMode::Strict).is_err());
        prop_assert!(check_home_declared(&author, &empty_world, ParseMode::LegacyReceive).is_err());
        prop_assert!(check_home_declared(&author, &empty_world, ParseMode::Replay).is_err());

        // Too many servers (> MAX_HOME_SERVERS): refused in all modes.
        let too_many = HomeDeclared {
            account: author.clone(),
            servers: (0..=MAX_HOME_SERVERS)
                .map(|i| {
                    let mut s = ep_seed;
                    s[0] = s[0].wrapping_add(u8::try_from(i).unwrap_or(0));
                    HomeServer {
                        endpoint: endpoint_str(s),
                        world_id: format!("w{i}"),
                    }
                })
                .collect(),
        };
        prop_assert!(check_home_declared(&author, &too_many, ParseMode::Strict).is_err());
        prop_assert!(check_home_declared(&author, &too_many, ParseMode::Replay).is_err());

        // Mismatched author vs account: refused in all modes.
        if author != other {
            let mismatch = HomeDeclared {
                account: other,
                servers: vec![HomeServer {
                    endpoint: ep,
                    world_id: "home".to_owned(),
                }],
            };
            prop_assert!(check_home_declared(&author, &mismatch, ParseMode::Strict).is_err());
            prop_assert!(check_home_declared(&author, &mismatch, ParseMode::Replay).is_err());
        }
    }
}

//! Property-based integration tests for `id_sync::artifact` (Crate Audit 1A).
//!
//! Covers signed-record profile dispatch, canonical friend-request ID checks,
//! deterministic `signed_bytes` framing, `SignedArtifact` sign/verify/parsed
//! round-trips and tamper refusals, `after` frontier limits, unknown-kind
//! forward compatibility, `FriendRemove` symmetry, and `check_home_declared`
//! `ParseMode` boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::Refusal;
use id_sync::artifact::{
    DOCUMENT, Document, FRIEND_REMOVE, FriendRemove, HOME_DECLARED, HomeDeclared, HomeServer, Kind,
    LEGACY_PROFILE, MAX_AFTER, MAX_DOCUMENT_BYTES, MAX_FRIEND_REMOVE_REQUESTS, MAX_HOME_SERVERS,
    MAX_WORLD_ID_BYTES, ParseMode, ProfileError, RecordProfile, SignedArtifact, TAG, Tag,
    check_home_declared, is_friend_request_id, record_profile, signed_bytes,
};
use proptest::prelude::*;
use serde_json::json;

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn author_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn hash_from_seed(seed: [u8; 32]) -> String {
    hex_encode(&seed)
}

fn req_id_from_seed(seed: [u8; 16]) -> String {
    hex_encode(&seed)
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

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `record_profile` cleanly partitions leading bytes between JSON (`{`),
    /// canonical CBOR maps (`0xa0..=0xbb`), empty input, and all other bytes
    /// (including leading whitespace), without coercion.
    #[test]
    fn record_profile_dispatches_disjoint_prefix_bytes(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
        prop_assert!(ProfileError::Empty.to_string().contains("empty"));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        match first {
            b'{' => prop_assert_eq!(record_profile(&buf), Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(record_profile(&buf), Ok(RecordProfile::SignedEnvelopeCbor)),
            other => {
                let err = record_profile(&buf).unwrap_err();
                prop_assert_eq!(err, ProfileError::Unrecognized(other));
                prop_assert!(err.to_string().contains(&format!("0x{other:02x}")), "expected the asserted condition to hold");
            }
        }
    }

    /// `is_friend_request_id` accepts exactly 32 lowercase hex characters and
    /// rejects uppercase, wrong length, or non-hex characters.
    #[test]
    fn friend_request_id_accepts_only_32_lowercase_hex(
        raw in any::<[u8; 16]>(),
        extra in "[a-f0-9]{1,8}",
    ) {
        let valid = req_id_from_seed(raw);
        prop_assert!(is_friend_request_id(&valid));

        // Uppercase hex must be rejected if any alpha char is present.
        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(!is_friend_request_id(&upper));
        }

        // Too short and too long are both rejected.
        prop_assert!(!is_friend_request_id(&valid[..31]));
        let too_long = format!("{valid}{extra}");
        prop_assert!(!is_friend_request_id(&too_long));

        // Non-hex character in position 0 is rejected.
        let mut bad = String::from("g");
        bad.push_str(&valid[1..]);
        prop_assert!(!is_friend_request_id(&bad));
    }

    /// `signed_bytes` is deterministic, classifies as `LegacyArtifactJson`,
    /// omits `"after"` when empty, and includes `"after"` when non-empty.
    #[test]
    fn signed_bytes_is_deterministic_and_omits_empty_after(
        seed in any::<[u8; 32]>(),
        seq in 1u64..10_000,
        after_seed in any::<[u8; 32]>(),
        text in "[a-zA-Z0-9 _-]{0,40}",
    ) {
        prop_assert_eq!(LEGACY_PROFILE, "id-artifact-serde-json/v1");
        let key = SigningKey::from_bytes(&seed);
        let author = author_hex(&key);
        let body = json!({ "b": text, "a": seq });

        let b1 = signed_bytes(&author, seq, "", "custom.test", &body, &[]).unwrap();
        let b2 = signed_bytes(&author, seq, "", "custom.test", &body, &[]).unwrap();
        prop_assert_eq!(&b1, &b2);
        prop_assert_eq!(record_profile(&b1), Ok(RecordProfile::LegacyArtifactJson));

        let s_empty = String::from_utf8(b1).unwrap();
        prop_assert!(!s_empty.contains("\"after\""));

        let after = vec![hash_from_seed(after_seed)];
        let b_after = signed_bytes(&author, seq, "", "custom.test", &body, &after).unwrap();
        let s_after = String::from_utf8(b_after).unwrap();
        prop_assert!(s_after.contains("\"after\""));
        prop_assert!(s_after.contains(&after[0]));
    }

    /// `Document` and `Tag` artifacts round-trip through `Kind::encode`,
    /// `SignedArtifact::sign`, `verify`, `parsed`, and `parsed_for_replay`,
    /// while any field tampering fails `verify` with `Refusal::Unauthenticated`.
    #[test]
    fn document_and_tag_round_trip_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        seq in 1u64..1000,
        media_type in "[a-z]{1,16}/[a-z0-9.+-]{1,24}",
        payload in "[a-zA-Z0-9 _-]{0,64}",
        tag_name in "[a-z0-9_-]{1,32}",
        tag_val in prop::option::of("[a-zA-Z0-9 _-]{0,64}"),
        subject_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);

        let doc = Document {
            media_type,
            content: json!({ "payload": payload }),
        };
        let (kind_name, body) = Kind::Document(doc.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, DOCUMENT);

        let artifact = SignedArtifact::sign(&key, seq, "", kind_name, body).unwrap();
        prop_assert!(artifact.verify().is_ok());
        prop_assert_eq!(artifact.parsed().unwrap(), Some(Kind::Document(doc.clone())));
        prop_assert_eq!(artifact.parsed_for_replay().unwrap(), Some(Kind::Document(doc)));

        // Tampering sequence number must fail verification as Unauthenticated.
        let mut bad_seq = artifact.clone();
        bad_seq.seq = seq.saturating_add(1);
        let err_seq = bad_seq.verify().unwrap_err();
        prop_assert!(is_unauthenticated(&err_seq));

        // Tampering hash must fail verification as Unauthenticated.
        let mut bad_hash = artifact.clone();
        bad_hash.hash = "0".repeat(64);
        if bad_hash.hash != artifact.hash {
            let err_hash = bad_hash.verify().unwrap_err();
            prop_assert!(is_unauthenticated(&err_hash));
        }

        // Tag round-trip.
        let tag = Tag {
            subject: hash_from_seed(subject_seed),
            name: tag_name,
            value: tag_val,
        };
        let (tag_kind, tag_body) = Kind::Tag(tag.clone()).encode().unwrap();
        prop_assert_eq!(tag_kind, TAG);
        let tag_art = SignedArtifact::sign(&key, seq, "", tag_kind, tag_body).unwrap();
        prop_assert!(tag_art.verify().is_ok());
        prop_assert_eq!(tag_art.parsed().unwrap(), Some(Kind::Tag(tag)));
    }

    /// `seq == 0`, duplicate `after` entries, malformed `after` hashes, and
    /// `after.len() > MAX_AFTER` are all refused; unknown kinds remain
    /// envelope-only (`parsed() == Ok(None)`).
    #[test]
    fn frontier_limits_seq_zero_and_unknown_kind_compatibility(
        seed in any::<[u8; 32]>(),
        dup_seed in any::<[u8; 32]>(),
        unknown_suffix in "[a-z0-9_]{1,16}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let unknown_kind = format!("future_{unknown_suffix}");

        // seq == 0 fails.
        prop_assert!(SignedArtifact::sign(&key, 0, "", &unknown_kind, json!({})).is_err(), "expected the asserted condition to hold");

        // Unknown kind succeeds at seq >= 1 and parses to None.
        let art = SignedArtifact::sign(&key, 1, "", &unknown_kind, json!({"x": 1})).unwrap();
        prop_assert!(art.verify().is_ok());
        prop_assert_eq!(art.parsed().unwrap(), None);
        prop_assert_eq!(art.parsed_for_replay().unwrap(), None);

        // Duplicate after hash fails with Refusal::Forbidden.
        let h = hash_from_seed(dup_seed);
        let dup_err = SignedArtifact::sign_after(
            &key,
            1,
            "",
            &unknown_kind,
            json!({}),
            vec![h.clone(), h],
        )
        .unwrap_err();
        prop_assert!(is_forbidden(&dup_err));

        // Malformed after hash fails with Refusal::Forbidden.
        let bad_after_err = SignedArtifact::sign_after(
            &key,
            1,
            "",
            &unknown_kind,
            json!({}),
            vec!["not-a-hash".to_owned()],
        )
        .unwrap_err();
        prop_assert!(is_forbidden(&bad_after_err));

        // More than MAX_AFTER distinct hashes fails with Refusal::Forbidden.
        let too_many: Vec<String> = (0..=MAX_AFTER)
            .map(|i| {
                let mut s = [0u8; 32];
                s[0] = i as u8;
                s[1] = (i >> 8) as u8;
                hash_from_seed(s)
            })
            .collect();
        let over_err = SignedArtifact::sign_after(&key, 1, "", &unknown_kind, json!({}), too_many)
            .unwrap_err();
        prop_assert!(is_forbidden(&over_err));
    }

    /// `FriendRemove` accepts valid pairs signed by either participant with up
    /// to `MAX_FRIEND_REMOVE_REQUESTS` distinct request IDs, and refuses
    /// self-friendship, third-party signers, duplicates, and excess requests.
    #[test]
    fn friend_remove_symmetry_and_forbidden_refusals(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        sign_as_b in any::<bool>(),
        req_count in 0usize..=MAX_FRIEND_REMOVE_REQUESTS,
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(seed_c != seed_a && seed_c != seed_b);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_c = SigningKey::from_bytes(&seed_c);
        let a = author_hex(&key_a);
        let b = author_hex(&key_b);

        let requests: Vec<String> = (0..req_count)
            .map(|i| req_id_from_seed([i as u8; 16]))
            .collect();
        let remove = FriendRemove {
            a: a.clone(),
            b: b.clone(),
            requests: requests.clone(),
        };
        let (kind_name, body) = Kind::FriendRemove(remove.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, FRIEND_REMOVE);

        let signer = if sign_as_b { &key_b } else { &key_a };
        let signed = SignedArtifact::sign(signer, 1, "", kind_name, body.clone()).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert_eq!(signed.parsed().unwrap(), Some(Kind::FriendRemove(remove)));

        // Third-party signer is refused with Forbidden.
        let third_err = SignedArtifact::sign(&key_c, 1, "", kind_name, body).unwrap_err();
        prop_assert!(is_forbidden(&third_err));

        // Self-friendship is refused with Forbidden.
        let self_body = serde_json::to_value(FriendRemove {
            a: a.clone(),
            b: a.clone(),
            requests: Vec::new(),
        })
        .unwrap();
        let self_err = SignedArtifact::sign(&key_a, 1, "", FRIEND_REMOVE, self_body).unwrap_err();
        prop_assert!(is_forbidden(&self_err));

        // Excess requests (> MAX_FRIEND_REMOVE_REQUESTS) is refused.
        let excess_reqs: Vec<String> = (0..=MAX_FRIEND_REMOVE_REQUESTS)
            .map(|i| req_id_from_seed([i as u8; 16]))
            .collect();
        let excess_body = serde_json::to_value(FriendRemove {
            a,
            b,
            requests: excess_reqs,
        })
        .unwrap();
        let excess_err =
            SignedArtifact::sign(&key_a, 1, "", FRIEND_REMOVE, excess_body).unwrap_err();
        prop_assert!(is_forbidden(&excess_err));
    }

    /// `check_home_declared` enforces author ownership, server count cap,
    /// world-ID byte bounds across `ParseMode` variants, and whitespace/control
    /// rejection.
    #[test]
    fn check_home_declared_modes_and_bounds(
        seed_owner in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        seed_ep in any::<[u8; 32]>(),
        extra_bytes in 1usize..=32,
    ) {
        prop_assume!(seed_owner != seed_other);
        let owner = author_hex(&SigningKey::from_bytes(&seed_owner));
        let other = author_hex(&SigningKey::from_bytes(&seed_other));
        let ep = author_hex(&SigningKey::from_bytes(&seed_ep));

        // Empty server list is valid for owner across all modes, refused for non-owner.
        let empty = HomeDeclared {
            account: owner.clone(),
            servers: Vec::new(),
        };
        let (kind_name, _) = Kind::HomeDeclared(empty.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, HOME_DECLARED);
        prop_assert!(check_home_declared(&owner, &empty, ParseMode::Strict).is_ok());
        prop_assert!(check_home_declared(&owner, &empty, ParseMode::LegacyReceive).is_ok());
        prop_assert!(check_home_declared(&owner, &empty, ParseMode::Replay).is_ok());
        prop_assert!(is_forbidden(
            &check_home_declared(&other, &empty, ParseMode::Strict).unwrap_err()
        ));

        // Over-bound world_id (> MAX_WORLD_ID_BYTES): Strict refuses, LegacyReceive and Replay allow.
        let long_world = "w".repeat(MAX_WORLD_ID_BYTES + extra_bytes);
        let over_bound = HomeDeclared {
            account: owner.clone(),
            servers: vec![HomeServer {
                endpoint: ep.clone(),
                world_id: long_world,
            }],
        };
        prop_assert!(is_forbidden(
            &check_home_declared(&owner, &over_bound, ParseMode::Strict).unwrap_err()
        ));
        prop_assert!(check_home_declared(&owner, &over_bound, ParseMode::LegacyReceive).is_ok());
        prop_assert!(check_home_declared(&owner, &over_bound, ParseMode::Replay).is_ok());

        // Whitespace-only world_id is refused in both Strict and LegacyReceive.
        let ws_decl = HomeDeclared {
            account: owner.clone(),
            servers: vec![HomeServer {
                endpoint: ep,
                world_id: "   ".to_owned(),
            }],
        };
        prop_assert!(is_forbidden(
            &check_home_declared(&owner, &ws_decl, ParseMode::Strict).unwrap_err()
        ));
        prop_assert!(is_forbidden(
            &check_home_declared(&owner, &ws_decl, ParseMode::LegacyReceive).unwrap_err()
        ));

        // Exceeding MAX_HOME_SERVERS is refused even in Replay mode.
        let too_many_servers = HomeDeclared {
            account: owner.clone(),
            servers: (0..=MAX_HOME_SERVERS)
                .map(|i| {
                    let mut s = [0u8; 32];
                    s[0] = i as u8;
                    HomeServer {
                        endpoint: author_hex(&SigningKey::from_bytes(&s)),
                        world_id: format!("world-{i}"),
                    }
                })
                .collect(),
        };
        prop_assert!(is_forbidden(
            &check_home_declared(&owner, &too_many_servers, ParseMode::Strict).unwrap_err()
        ));
        prop_assert!(is_forbidden(
            &check_home_declared(&owner, &too_many_servers, ParseMode::Replay).unwrap_err()
        ));
    }
}

#[test]
fn document_content_size_boundary_enforced() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    // Oversized JSON string strictly exceeds MAX_DOCUMENT_BYTES.
    let huge = "a".repeat(MAX_DOCUMENT_BYTES + 1);
    let body = serde_json::to_value(Document {
        media_type: "text/plain".to_owned(),
        content: json!(huge),
    })
    .unwrap();
    let err = SignedArtifact::sign(&key, 1, "", DOCUMENT, body).unwrap_err();
    assert!(is_forbidden(&err));
}

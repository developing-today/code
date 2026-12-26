//! Cross-module property-based tests for `artifact` and `transfer`
//! (Run 45, `20261224-031243`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, HomeDeclared, HomeServer, Kind, MAX_HOME_SERVERS, MAX_WORLD_ID_BYTES,
    ParseMode, ProfileError, RecordProfile, Stored, check_home_declared, is_friend_request_id,
    record_profile,
};
use id_sync::transfer::TransferReceipt;
use iroh_base::EndpointId;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn record_profile_dispatches_disjoint_first_byte_ranges(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let res = record_profile(&buf);
        if first == b'{' {
            prop_assert_eq!(res, Ok(RecordProfile::LegacyArtifactJson));
        } else if (0xa0..=0xbb).contains(&first) {
            prop_assert_eq!(res, Ok(RecordProfile::SignedEnvelopeCbor));
        } else {
            prop_assert_eq!(res, Err(ProfileError::Unrecognized(first)));
        }
    }

    #[test]
    fn is_friend_request_id_accepts_only_32_lowercase_hex_chars(
        raw in prop::array::uniform16(any::<u8>()),
        extra in "[0-9a-f]{1,4}",
    ) {
        let lower = hex_lower(&raw);
        prop_assert!(is_friend_request_id(&lower));
        prop_assert!(!is_friend_request_id(&format!("{lower}{extra}")), "expected match");
        prop_assert!(!is_friend_request_id(&lower[..31]));

        // If any byte has a hex letter a..f, uppercasing must fail.
        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(!is_friend_request_id(&upper));
        }
    }

    #[test]
    fn artifact_log_chain_signing_dedupe_paging_and_tamper_rejection(
        author_seed in prop::array::uniform32(any::<u8>()),
        count in 1_usize..=5,
        payload_text in "[a-z0-9 ]{1,32}",
    ) {
        let key = SigningKey::from_bytes(&author_seed);
        let author = hex_lower(&key.verifying_key().to_bytes());
        let mut log = ArtifactLog::default();

        for idx in 1..=count {
            let kind = Kind::Document(Document {
                media_type: "application/json".to_owned(),
                content: serde_json::json!({ "idx": idx, "note": payload_text }),
            });
            let signed = log.sign(&key, &kind).unwrap();
            prop_assert_eq!(signed.seq, u64::try_from(idx).unwrap());
            prop_assert!(signed.verify().is_ok());

            let stored = log.insert(signed.clone()).unwrap();
            prop_assert_eq!(stored, Stored::New);
            prop_assert_eq!(log.head_seq(&author), u64::try_from(idx).unwrap());

            // Re-inserting identical artifact returns Duplicate without advancing head_seq.
            let dup = log.insert(signed.clone()).unwrap();
            prop_assert_eq!(dup, Stored::Duplicate);
            prop_assert_eq!(log.head_seq(&author), u64::try_from(idx).unwrap());

            // Tampering with body fails verification and insert.
            let mut tampered = signed;
            tampered.body = serde_json::json!({ "tampered": true });
            prop_assert!(tampered.verify().is_err());
            prop_assert!(log.insert(tampered).is_err());
        }

        let page_all = log.page(&author, 0);
        prop_assert_eq!(page_all.len(), count);
        for (pos, art) in page_all.iter().enumerate() {
            prop_assert_eq!(art.seq, u64::try_from(pos + 1).unwrap());
        }
        let page_after_head = log.page(&author, log.head_seq(&author));
        prop_assert!(page_after_head.is_empty());
    }

    #[test]
    fn check_home_declared_enforces_author_server_cap_and_world_id_bounds(
        author_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        world_len in 1_usize..=MAX_WORLD_ID_BYTES,
    ) {
        prop_assume!(author_seed != other_seed);

        let author = hex_lower(&SigningKey::from_bytes(&author_seed).verifying_key().to_bytes());
        let other = hex_lower(&SigningKey::from_bytes(&other_seed).verifying_key().to_bytes());
        let endpoint = other.clone();

        let ok_decl = HomeDeclared {
            account: author.clone(),
            servers: vec![HomeServer {
                endpoint: endpoint.clone(),
                world_id: "w".repeat(world_len),
            }],
        };
        prop_assert!(check_home_declared(&author, &ok_decl, ParseMode::Strict).is_ok());
        // Mismatched author refused.
        prop_assert!(check_home_declared(&other, &ok_decl, ParseMode::Strict).is_err());

        // Over-bound world_id refused in Strict, tolerated in LegacyReceive.
        let over_world = HomeDeclared {
            account: author.clone(),
            servers: vec![HomeServer {
                endpoint: endpoint.clone(),
                world_id: "w".repeat(MAX_WORLD_ID_BYTES + 1),
            }],
        };
        prop_assert!(check_home_declared(&author, &over_world, ParseMode::Strict).is_err());
        prop_assert!(check_home_declared(&author, &over_world, ParseMode::LegacyReceive).is_ok());

        // Exceeding MAX_HOME_SERVERS is refused even in Replay.
        let too_many = HomeDeclared {
            account: author.clone(),
            servers: (0..=MAX_HOME_SERVERS)
                .map(|i| HomeServer {
                    endpoint: endpoint.clone(),
                    world_id: format!("w{i}"),
                })
                .collect(),
        };
        prop_assert!(check_home_declared(&author, &too_many, ParseMode::Strict).is_err());
    }

    #[test]
    fn transfer_receipt_preserves_fields_clone_eq_and_debug(
        hash_bytes in prop::array::uniform32(any::<u8>()),
        dest_seed in prop::array::uniform32(any::<u8>()),
        source_name in "[a-z][a-z0-9_.-]{1,16}",
        dest_name in "[a-z][a-z0-9_.-]{1,16}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest_key = SigningKey::from_bytes(&dest_seed).verifying_key().to_bytes();
        let dest = EndpointId::from_bytes(&dest_key).unwrap();
        let hash = Hash::from(hash_bytes);

        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(receipt.source_name.as_str(), source_name.as_str());
        prop_assert_eq!(receipt.dest_name.as_str(), dest_name.as_str());
        prop_assert!(!format!("{receipt:?}").is_empty(), "expected match");
    }
}

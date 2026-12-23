//! Property-based tests for `protocol`, `protocol::ranked`, and `artifact`
//! window bounds, signed-record profile dispatch, and artifact chain verification.

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, Kind, ProfileError, RecordProfile, Stored, Tag,
    is_friend_request_id, record_profile,
};
use id_sync::protocol::META_PROTOCOL_DOMAIN;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use proptest::prelude::*;

proptest! {
    #[test]
    fn ranked_find_window_bounds_and_serialization(
        rows in 0_u32..=MAX_FIND_ROWS,
        over_delta in 1_u32..10_000_u32,
        query in "[a-z0-9_-]{0,24}",
        prefer_name in any::<bool>(),
    ) {
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(rows).rows(), rows);
        prop_assert_eq!(FindWindow::Last(rows).rows(), rows);

        for window in [FindWindow::Count, FindWindow::First(rows), FindWindow::Last(rows)] {
            let encoded = match serde_json::to_vec(&window) {
                Ok(b) => b,
                Err(err) => return Err(TestCaseError::fail(format!("serialize window: {err}"))),
            };
            let decoded: FindWindow = match serde_json::from_slice(&encoded) {
                Ok(w) => w,
                Err(err) => return Err(TestCaseError::fail(format!("deserialize window: {err}"))),
            };
            prop_assert_eq!(decoded, window);

            let finder = match RankedFind::new(&query, prefer_name, Some(window), &[]) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("RankedFind::new valid: {err}"))),
            };
            let (total, matches) = finder.finish();
            prop_assert_eq!(total, 0);
            prop_assert!(matches.is_empty());
        }

        let over = MAX_FIND_ROWS.saturating_add(over_delta);
        prop_assert!(RankedFind::new(&query, prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new(&query, prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn artifact_record_profile_dispatches_cleanly_without_overlap(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(first);
        bytes.extend_from_slice(&tail);
        let got = record_profile(&bytes);
        if first == b'{' {
            prop_assert_eq!(got, Ok(RecordProfile::LegacyArtifactJson));
        } else if (0xa0..=0xbb).contains(&first) {
            prop_assert_eq!(got, Ok(RecordProfile::SignedEnvelopeCbor));
        } else {
            prop_assert_eq!(got, Err(ProfileError::Unrecognized(first)));
        }
    }

    #[test]
    fn artifact_friend_request_id_shape_invariant(
        hex32 in "[0-9a-f]{32}",
        bad_upper in "[0-9A-F]{32}",
        bad_len in "[0-9a-f]{0,31}",
    ) {
        prop_assert!(is_friend_request_id(&hex32));
        prop_assert!(!is_friend_request_id(&bad_len));
        if bad_upper.bytes().any(|b| b.is_ascii_uppercase()) {
            prop_assert!(!is_friend_request_id(&bad_upper));
        }
    }

    #[test]
    fn artifact_log_sign_verify_insert_and_dedupe_roundtrip(
        seed in prop::array::uniform32(any::<u8>()),
        media_type in "[a-z]{3,10}/[a-z]{3,10}",
        doc_text in "[a-zA-Z0-9 _-]{0,40}",
        tag_name in "[a-z0-9_-]{1,16}",
        tag_val in prop::option::of("[a-z0-9_-]{1,16}"),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut log = ArtifactLog::default();

        let doc_kind = Kind::Document(Document {
            media_type,
            content: serde_json::Value::String(doc_text),
        });
        let art1 = match log.sign(&key, &doc_kind) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("sign doc failed: {err}"))),
        };
        prop_assert!(art1.verify().is_ok());
        prop_assert_eq!(art1.seq, 1);

        let stored1 = match log.insert(art1.clone()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("insert art1 failed: {err}"))),
        };
        prop_assert_eq!(stored1, Stored::Inserted);
        prop_assert_eq!(log.head_seq(&art1.author), 1);

        // Re-inserting the identical signed artifact is an idempotent duplicate.
        let dup1 = match log.insert(art1.clone()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("reinsert art1 failed: {err}"))),
        };
        prop_assert_eq!(dup1, Stored::Duplicate);

        // Second artifact chains onto seq 1.
        let tag_kind = Kind::Tag(Tag {
            subject: art1.hash.clone(),
            name: tag_name,
            value: tag_val,
        });
        let art2 = match log.sign(&key, &tag_kind) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("sign tag failed: {err}"))),
        };
        prop_assert!(art2.verify().is_ok());
        prop_assert_eq!(art2.seq, 2);
        prop_assert_eq!(art2.prev, art1.hash);

        let stored2 = match log.insert(art2.clone()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("insert art2 failed: {err}"))),
        };
        prop_assert_eq!(stored2, Stored::Inserted);
        prop_assert_eq!(log.head_seq(&art1.author), 2);
        prop_assert_eq!(log.page(&art1.author, 0).len(), 2);
        prop_assert_eq!(log.page(&art1.author, 1).len(), 1);
        prop_assert!(log.page(&art1.author, 2).is_empty());

        // Tampering with seq breaks verification.
        let mut tampered = art2;
        tampered.seq = tampered.seq.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }
}

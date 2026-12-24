//! Cross-module property-based integration tests for `protocol`,
//! `protocol::ranked`, and `artifact` (Run 23).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::artifact::{
    DOCUMENT, Document, FRIEND_REMOVE, FriendRemove, HOME_DECLARED, HomeDeclared, HomeServer, Kind,
    MAX_AFTER, MAX_DOCUMENT_BYTES, MAX_FRIEND_REMOVE_REQUESTS, MAX_HOME_SERVERS,
    MAX_WORLD_ID_BYTES, PAGE_BYTES, ProfileError, RecordProfile, TAG, Tag, is_friend_request_id,
    record_profile,
};
use id_sync::protocol::META_PROTOCOL_DOMAIN;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

proptest! {
    #[test]
    fn ranked_find_window_rows_and_bounds(n in 0u32..=(MAX_FIND_ROWS + 256)) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(n).rows(), n);
        prop_assert_eq!(FindWindow::Last(n).rows(), n);

        let first = RankedFind::new("alpha", true, Some(FindWindow::First(n)), &[]);
        let last = RankedFind::new("alpha", false, Some(FindWindow::Last(n)), &[]);
        if n <= MAX_FIND_ROWS {
            prop_assert!(first.is_ok());
            prop_assert!(last.is_ok());
        } else {
            prop_assert!(first.is_err());
            prop_assert!(last.is_err());
        }
    }

    #[test]
    fn ranked_find_window_consistency_and_exclusions(
        items in prop::collection::vec((0u8..6, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0u32..24,
    ) {
        let palette = ["alpha", "alpha-one", "beta-alpha", "gamma", "delta", "ALPHA-Z"];
        let exclude = vec!["gamma".to_owned()];

        let mut unbounded = RankedFind::new("alpha", prefer_name, None, &exclude).unwrap();
        let mut count_only =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first_win =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude)
                .unwrap();
        let mut last_win =
            RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &exclude)
                .unwrap();

        for &(idx, hb) in &items {
            let name = palette[usize::from(idx)];
            unbounded.push(make_tag(name, hb)).unwrap();
            count_only.push(make_tag(name, hb)).unwrap();
            first_win.push(make_tag(name, hb)).unwrap();
            last_win.push(make_tag(name, hb)).unwrap();
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_count, rows_count) = count_only.finish();
        let (total_first, rows_first) = first_win.finish();
        let (total_last, rows_last) = last_win.finish();

        prop_assert_eq!(total_all, total_count);
        prop_assert_eq!(total_all, total_first);
        prop_assert_eq!(total_all, total_last);
        prop_assert!(rows_count.is_empty());
        prop_assert!(rows_first.len() <= limit as usize);
        prop_assert!(rows_last.len() <= limit as usize);

        let expected_len = rows_all.len().min(limit as usize);
        prop_assert_eq!(rows_first.len(), expected_len);
        prop_assert_eq!(rows_last.len(), expected_len);
        for row in &rows_all {
            prop_assert!(!row.name.to_lowercase().contains("gamma"));
        }
    }

    #[test]
    fn artifact_record_profile_dispatch_exhaustive(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
        prop_assert!(!ProfileError::Empty.to_string().is_empty());

        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(first);
        bytes.extend_from_slice(&tail);

        match first {
            b'{' => prop_assert_eq!(record_profile(&bytes), Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => {
                prop_assert_eq!(record_profile(&bytes), Ok(RecordProfile::SignedEnvelopeCbor));
            }
            other => {
                let err = record_profile(&bytes).unwrap_err();
                prop_assert_eq!(err, ProfileError::Unrecognized(other));
                prop_assert!(!err.to_string().is_empty());
            }
        }
    }

    #[test]
    fn artifact_friend_request_id_and_kind_encode_roundtrip(
        hex_bytes in prop::array::uniform16(any::<u8>()),
        media_type in "[a-z]{3,8}/[a-z]{3,8}",
        label in "[a-z0-9_-]{1,16}",
        val in prop::option::of("[a-z0-9_-]{1,16}"),
        world_id in "[a-z0-9_-]{1,24}",
    ) {
        let lower_hex: String = hex_bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(is_friend_request_id(&lower_hex));
        prop_assert!(!is_friend_request_id(&lower_hex[..31]));
        prop_assert!(!is_friend_request_id(&format!("{lower_hex}0")), "condition must hold");
        if lower_hex.bytes().any(|b| (b'a'..=b'f').contains(&b)) {
            prop_assert!(!is_friend_request_id(&lower_hex.to_uppercase()));
        }

        let doc = Document {
            media_type: media_type.clone(),
            content: serde_json::json!({ "ok": true }),
        };
        let (kind_name, encoded_doc) = Kind::Document(doc.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, DOCUMENT);
        let decoded_doc: Document = serde_json::from_value(encoded_doc).unwrap();
        prop_assert_eq!(decoded_doc, doc);

        let tag = Tag {
            subject: format!("{lower_hex}{lower_hex}"),
            name: label,
            value: val,
        };
        let (kind_name, encoded_tag) = Kind::Tag(tag.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, TAG);
        let decoded_tag: Tag = serde_json::from_value(encoded_tag).unwrap();
        prop_assert_eq!(decoded_tag, tag);

        let remove = FriendRemove {
            a: "acct-a".to_owned(),
            b: "acct-b".to_owned(),
            requests: vec![lower_hex],
        };
        let (kind_name, encoded_rm) = Kind::FriendRemove(remove.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, FRIEND_REMOVE);
        let decoded_rm: FriendRemove = serde_json::from_value(encoded_rm).unwrap();
        prop_assert_eq!(decoded_rm, remove);

        let home = HomeDeclared {
            account: "acct-a".to_owned(),
            servers: vec![HomeServer {
                endpoint: "node-a".to_owned(),
                world_id,
            }],
        };
        let (kind_name, encoded_home) = Kind::HomeDeclared(home.clone()).encode().unwrap();
        prop_assert_eq!(kind_name, HOME_DECLARED);
        let decoded_home: HomeDeclared = serde_json::from_value(encoded_home).unwrap();
        prop_assert_eq!(decoded_home, home);
    }
}

#[test]
fn protocol_and_artifact_constants_invariants() {
    assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
    assert_eq!(PAGE_BYTES, 256 * 1024);
    assert_eq!(MAX_HOME_SERVERS, 8);
    assert_eq!(MAX_WORLD_ID_BYTES, 64);
    assert_eq!(MAX_AFTER, 32);
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert_eq!(MAX_FRIEND_REMOVE_REQUESTS, 3);
}

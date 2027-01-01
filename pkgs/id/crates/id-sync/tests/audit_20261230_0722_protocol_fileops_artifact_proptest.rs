//! Property-based tests for `protocol`, `fileops`, and `artifact`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::artifact::{
    LEGACY_PROFILE, MAX_AFTER, MAX_DOCUMENT_BYTES, MAX_HOME_SERVERS, PAGE_BYTES, ProfileError,
    RecordProfile, is_friend_request_id, record_profile,
};
use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::protocol::{
    MAX_META_STREAMS_PER_CONNECTION, MAX_REQUEST_BYTES, META_ALPN, META_PROTOCOL_DOMAIN, MatchKind,
    WireTag, decode_meta_exact, match_kind,
};
use proptest::prelude::*;

#[test]
fn protocol_and_artifact_constants_and_ordering_are_stable() {
    assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
    assert_eq!(META_ALPN, b"/iroh-meta/3");
    assert_eq!(MAX_META_STREAMS_PER_CONNECTION, 16);
    assert_eq!(MAX_REQUEST_BYTES, 1024 * 1024);
    assert!(MatchKind::Exact < MatchKind::Prefix);
    assert!(MatchKind::Prefix < MatchKind::Contains);

    assert_eq!(LEGACY_PROFILE, "id-artifact-serde-json/v1");
    assert_eq!(PAGE_BYTES, 256 * 1024);
    assert_eq!(MAX_HOME_SERVERS, 8);
    assert_eq!(MAX_AFTER, 32);
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
}

#[test]
fn fileops_validate_name_rejects_empty_traversal_rooted_and_control_inputs() {
    for empty in ["", " ", "\t", "   \n "] {
        assert!(matches!(
            FileOps::validate_name(empty),
            Err(FileOpError::EmptyName)
        ));
    }
    for invalid in [
        "/abs.txt",
        "\\win.txt",
        "C:drive.txt",
        "a/../b.txt",
        "./rel.txt",
        "a//b.txt",
        " leading.txt",
        "trailing.txt ",
        "bad\x07bell.txt",
    ] {
        assert!(
            matches!(
                FileOps::validate_name(invalid),
                Err(FileOpError::InvalidName(_))
            ),
            "expected InvalidName for {invalid:?}"
        );
    }
    assert!(is_blob_missing_message(
        "blob abc is not present in the store"
    ));
    assert!(is_blob_missing_message("error: blob not found"));
    assert!(!is_blob_missing_message("permission denied"));
}

proptest! {
    #[test]
    fn protocol_match_kind_and_wire_tag_decode_exact_invariants(
        haystack in "[a-z0-9._-]{0,24}",
        needle in "[a-z0-9._-]{0,24}",
        subject in "[a-z0-9._/-]{1,24}",
        key in "[a-z0-9._-]{1,24}",
        value in prop::option::of("[a-z0-9._ -]{0,24}"),
        trailing in any::<u8>(),
    ) {
        let expected = if haystack == needle {
            Some(MatchKind::Exact)
        } else if haystack.starts_with(&needle) {
            Some(MatchKind::Prefix)
        } else if haystack.contains(&needle) {
            Some(MatchKind::Contains)
        } else {
            None
        };
        prop_assert_eq!(match_kind(&haystack, &needle), expected);

        let tag = WireTag::from_strs(&subject, &key, value.as_deref());
        let encoded = postcard::to_allocvec(&tag).expect("WireTag must encode");
        let decoded: WireTag = decode_meta_exact(&encoded).expect("canonical WireTag must decode");
        prop_assert_eq!(decoded, tag);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert!(decode_meta_exact::<WireTag>(&with_trailing).is_err());
    }

    #[test]
    fn fileops_safe_names_and_archive_timestamps(
        stem in "[a-z][a-z0-9_-]{0,12}",
        ext in "[a-z0-9]{1,5}",
        ts in any::<u64>(),
    ) {
        let safe_name = format!("{stem}.{ext}");
        prop_assert!(FileOps::validate_name(&safe_name).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&safe_name), None);

        let suffix_archive = format!("{safe_name}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_archive), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&suffix_archive),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        let prefix_archive = format!(".archive/{ts}/{safe_name}");
        prop_assert_eq!(archive_tag_timestamp(&prefix_archive), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&prefix_archive),
            Err(FileOpError::ReservedArchiveName(_))
        ));
    }

    #[test]
    fn artifact_record_profile_dispatch_matches_first_byte(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let expected = match first {
            b'{' => Ok(RecordProfile::LegacyArtifactJson),
            0xa0..=0xbb => Ok(RecordProfile::SignedEnvelopeCbor),
            other => Err(ProfileError::Unrecognized(other)),
        };
        prop_assert_eq!(record_profile(&buf), expected);
    }

    #[test]
    fn artifact_friend_request_id_accepts_only_32_lowercase_hex(
        valid_hex in "[0-9a-f]{32}",
        arbitrary in "[0-9a-zA-Z_-]{0,40}",
    ) {
        prop_assert!(is_friend_request_id(&valid_hex));

        let expected_arbitrary = arbitrary.len() == 32
            && arbitrary
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        prop_assert_eq!(is_friend_request_id(&arbitrary), expected_arbitrary);
    }
}

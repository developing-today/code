//! Integration property-based tests for [`id_sync::meta_client`].
//!
//! Covers public constants and error/response mapping contracts added for
//! `#1617` and `#1761` without touching production code.

#![forbid(unsafe_code)]

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{FindMatch, ListEntry, MatchKind, MetaResponse};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

#[test]
fn response_limits_match_documented_bounds() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    assert!(!META_RESPONSE_TIMEOUT.is_zero());
}

#[test]
fn capped_response_error_too_long_names_exact_limit() {
    let err = capped_response_error(ReadToEndError::TooLong);
    let msg = format!("{err}");
    assert_eq!(
        msg,
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
    assert!(!msg.contains("stream too long"));
}

proptest! {
    #[test]
    fn expect_ok_maps_error_variant_to_matching_err(message in ".*") {
        let result = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        prop_assert!(result.is_err());
        if let Err(err) = result {
            prop_assert_eq!(format!("{err}"), message);
        }
    }

    #[test]
    fn expect_ok_preserves_find_matches_unchanged(
        items in prop::collection::vec(
            (any::<[u8; 32]>(), ".{0,32}", match_kind_strategy(), any::<bool>()),
            0..16,
        )
    ) {
        let matches: Vec<FindMatch> = items
            .into_iter()
            .map(|(hash_bytes, name, kind, is_hash_match)| FindMatch {
                hash: Hash::from_bytes(hash_bytes),
                name,
                kind,
                is_hash_match,
            })
            .collect();
        let expected_len = matches.len();
        let expected = matches.clone();
        let result = expect_ok(MetaResponse::Find { matches });
        prop_assert!(result.is_ok());
        if let Ok(MetaResponse::Find { matches: got }) = result {
            prop_assert_eq!(got.len(), expected_len);
            prop_assert_eq!(got.len(), expected.len());
            for (g, e) in got.iter().zip(expected.iter()) {
                prop_assert_eq!(g.hash, e.hash);
                prop_assert_eq!(&g.name, &e.name);
                prop_assert_eq!(g.kind, e.kind);
                prop_assert_eq!(g.is_hash_match, e.is_hash_match);
            }
        } else {
            prop_assert!(false, "expected MetaResponse::Find");
        }
    }

    #[test]
    fn expect_ok_preserves_list_entries_unchanged(
        items in prop::collection::vec(
            (
                any::<[u8; 32]>(),
                ".{0,32}",
                prop::option::of(".{0,16}"),
                prop::option::of(any::<u64>()),
            ),
            0..16,
        )
    ) {
        let entries: Vec<ListEntry> = items
            .into_iter()
            .map(|(hash_bytes, name, origin, uploaded_at)| ListEntry {
                hash: Hash::from_bytes(hash_bytes),
                name,
                origin,
                uploaded_at,
            })
            .collect();
        let expected_len = entries.len();
        let expected = entries.clone();
        let result = expect_ok(MetaResponse::List { items: entries });
        prop_assert!(result.is_ok());
        if let Ok(MetaResponse::List { items: got }) = result {
            prop_assert_eq!(got.len(), expected_len);
            prop_assert_eq!(got, expected);
        } else {
            prop_assert!(false, "expected MetaResponse::List");
        }
    }

    #[test]
    fn expect_ok_preserves_mutation_variants_unchanged(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".{0,32}"),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        let put_res = expect_ok(MetaResponse::Put { success: flag });
        prop_assert!(
            matches!(put_res, Ok(MetaResponse::Put { success }) if success == flag),
            "assertion failed"
        );

        let get_res = expect_ok(MetaResponse::Get { hash });
        prop_assert!(
            matches!(get_res, Ok(MetaResponse::Get { hash: got }) if got == hash),
            "assertion failed"
        );

        let del_res = expect_ok(MetaResponse::Delete { success: flag });
        prop_assert!(
            matches!(del_res, Ok(MetaResponse::Delete { success }) if success == flag),
            "assertion failed"
        );

        let ren_res = expect_ok(MetaResponse::Rename { success: flag });
        prop_assert!(
            matches!(ren_res, Ok(MetaResponse::Rename { success }) if success == flag),
            "assertion failed"
        );

        let copy_res = expect_ok(MetaResponse::Copy { success: flag });
        prop_assert!(
            matches!(copy_res, Ok(MetaResponse::Copy { success }) if success == flag),
            "assertion failed"
        );

        let set_tag_res = expect_ok(MetaResponse::SetTag { success: flag });
        prop_assert!(
            matches!(set_tag_res, Ok(MetaResponse::SetTag { success }) if success == flag),
            "assertion failed"
        );

        let del_tag_res = expect_ok(MetaResponse::DelTag {
            success: flag,
            deleted,
        });
        prop_assert!(matches!(
            del_tag_res,
            Ok(MetaResponse::DelTag { success, deleted: got_del })
                if success == flag && got_del == deleted
        ), "assertion failed");

        let mig_res = expect_ok(MetaResponse::MigrateTags { migrated });
        prop_assert!(matches!(
            mig_res,
            Ok(MetaResponse::MigrateTags { migrated: got_mig }) if got_mig == migrated
        ), "assertion failed");

        let pub_res = expect_ok(MetaResponse::Published {
            warning: warning.clone(),
        });
        prop_assert!(matches!(
            pub_res,
            Ok(MetaResponse::Published { warning: got_warn }) if got_warn == warning
        ), "assertion failed");

        let unpub_res = expect_ok(MetaResponse::Unpublished { success: flag });
        prop_assert!(matches!(
            unpub_res,
            Ok(MetaResponse::Unpublished { success }) if success == flag
        ), "assertion failed");
    }
}

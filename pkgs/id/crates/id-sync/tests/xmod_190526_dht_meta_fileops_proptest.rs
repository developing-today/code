//! Property-based tests for `dht` / `dht::directory`, `meta_client`, and
//! `fileops`.
//!
//! Producer batch `20261222-190526` (Rank 4).

use std::time::Duration;

use proptest::prelude::*;

use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{ALPN, Directory, MAX_PEERS, validate as validate_selector};
use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn valid_selector_name() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9_-]{1,64}").expect("valid regex")
}

fn safe_segment() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-zA-Z0-9_-]{1,16}").expect("valid regex")
}

proptest! {
    #[test]
    fn dht_directory_validate_and_policy_invariants(
        kind_idx in 0usize..6,
        name in valid_selector_name(),
        bad_upper in prop::string::string_regex("[A-Z]{1,8}").expect("valid regex"),
        worlds in prop::collection::vec(safe_segment(), 0..8),
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let kind = VALID_KINDS[kind_idx];
        let good = format!("{kind}:{name}");
        prop_assert!(validate_selector(&good).is_ok());

        // Missing colon, empty name, uppercase characters, and >64-byte names fail.
        prop_assert!(validate_selector(&name).is_err());
        prop_assert!(validate_selector(&format!("{kind}:")).is_err(), "expected Err");
        prop_assert!(validate_selector(&format!("{kind}:{bad_upper}")).is_err(), "expected Err");
        let overlong = format!("{kind}:{}", "a".repeat(65));
        prop_assert!(validate_selector(&overlong).is_err());
        prop_assert!(validate_selector(&format!("unknown:{name}")).is_err(), "expected Err");

        // Directory::new enforces 1..=32 explicit selectors.
        prop_assert!(Directory::new(Vec::new()).is_err());
        prop_assert!(Directory::new(vec![good.clone()]).is_ok());
        let too_many: Vec<String> = (0..=MAX_PEERS).map(|i| format!("{kind}:svc-{i}")).collect();
        prop_assert!(Directory::new(too_many).is_err());

        // DhtPolicy::from_worlds is Off when empty, Endpoint when non-empty, sorted and deduped.
        let policy = DhtPolicy::from_worlds(worlds.clone());
        if worlds.is_empty() {
            prop_assert_eq!(policy, DhtPolicy::Off);
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            let opted: Vec<&str> = policy.opted_in().collect();
            let mut expected = worlds;
            expected.sort();
            expected.dedup();
            prop_assert_eq!(opted, expected.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }

    #[test]
    fn meta_client_expect_ok_maps_errors_and_preserves_success(
        message in ".*",
        flag in any::<bool>(),
        deleted in any::<u32>(),
        migrated in 0usize..10_000,
    ) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("Error variant must map to Err");
        prop_assert_eq!(err.to_string(), message);

        prop_assert!(matches!(
            expect_ok(MetaResponse::Put { success: flag }),
            Ok(MetaResponse::Put { success }) if success == flag
        ), "expected Ok(Put)");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Delete { success: flag }),
            Ok(MetaResponse::Delete { success }) if success == flag
        ), "expected Ok(Delete)");
        prop_assert!(matches!(
            expect_ok(MetaResponse::DelTag { success: flag, deleted }),
            Ok(MetaResponse::DelTag { success, deleted: d }) if success == flag && d == deleted
        ), "expected Ok(DelTag)");
        prop_assert!(matches!(
            expect_ok(MetaResponse::MigrateTags { migrated }),
            Ok(MetaResponse::MigrateTags { migrated: m }) if m == migrated
        ), "expected Ok(MigrateTags)");
    }

    #[test]
    fn fileops_validate_name_archive_timestamp_and_blob_missing(
        segments in prop::collection::vec(safe_segment(), 1..4),
        ts in any::<u64>(),
        non_digit_suffix in prop::string::string_regex("[a-zA-Z_-]{1,8}").expect("valid regex"),
        prefix in "[^\\r\\n]{0,20}",
        suffix in "[^\\r\\n]{0,20}",
    ) {
        let rel = segments.join("/");
        prop_assert!(FileOps::validate_name(&rel).is_ok());

        // Archive tag round-trip and reservation rejection.
        let archived = format!("{rel}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archived), Some(ts));
        prop_assert!(matches!(
            FileOps::validate_name(&archived),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Non-numeric suffix or empty stem is not an archive tag.
        prop_assert_eq!(archive_tag_timestamp(&format!("{rel}.archive.{non_digit_suffix}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);

        // Traversal, rooted, padded, and Windows-drive paths are rejected.
        prop_assert!(matches!(
            FileOps::validate_name(&format!("/{rel}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("\\{rel}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!(" {rel}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("C:{rel}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{rel}/../x")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name("   \t  "),
            Err(FileOpError::EmptyName)
        ));

        // Blob missing message predicate matches exact phrase.
        let with_phrase = format!("{prefix}is not present in the store{suffix}");
        prop_assert!(is_blob_missing_message(&with_phrase));
        prop_assert!(!is_blob_missing_message(&rel));
    }
}

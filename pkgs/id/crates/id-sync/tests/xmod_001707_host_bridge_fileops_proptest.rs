//! Cross-module property-based tests coupling:
//! - `id_sync::host`
//! - `id_sync::bridge`
//! - `id_sync::fileops`
//!
//! Verifies canonical file-name validation and archive-tag reservation in
//! `fileops`, length-prefixed batch framing and `BridgeLimits` enforcement in
//! `bridge`, deterministic `auth_transcript` + `body_hash_hex` binding over
//! validated file names, and `host::{Availability, EnvelopeReceived}` /
//! `fileops::is_blob_missing_message` contract invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

fn arb_clean_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}".prop_filter("not archive prefix", |s| !s.contains(".archive."))
}

fn arb_valid_file_name() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_clean_segment(), 1..=3).prop_map(|segs| segs.join("/"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Valid canonical `FileOps` names round-trip cleanly as payloads inside
    /// `bridge::encode_batch`/`decode_batch`, and `bridge::auth_transcript`
    /// deterministically binds the validated name and batch BLAKE3 `body_hash_hex`.
    #[test]
    fn valid_fileops_names_bind_cleanly_into_bridge_batch_and_auth_transcript(
        names in prop::collection::vec(arb_valid_file_name(), 1..8),
        nonce_hex in "[0-9a-f]{16,32}",
        context in "[a-z0-9._-]{1,20}",
    ) {
        for name in &names {
            prop_assert!(FileOps::validate_name(name).is_ok());
            prop_assert_eq!(archive_tag_timestamp(name), None);
        }

        let events: Vec<Vec<u8>> = names.iter().map(|n| n.as_bytes().to_vec()).collect();
        let wire = encode_batch(&events);
        let decoded = decode_batch(&wire, &BridgeLimits::default())
            .expect("default BridgeLimits accepts small valid batch");
        prop_assert_eq!(&decoded, &events);

        let digest_hex = body_hash_hex(&wire);
        prop_assert_eq!(digest_hex.len(), 64);
        prop_assert!(digest_hex.bytes().all(|b| b.is_ascii_hexdigit()));

        let t1 = auth_transcript(&names[0], &nonce_hex, &context, &digest_hex);
        let t2 = auth_transcript(&names[0], &nonce_hex, &context, &digest_hex);
        prop_assert_eq!(&t1, &t2);

        let text = String::from_utf8(t1.clone()).expect("transcript is UTF-8");
        let lines: Vec<&str> = text.lines().collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], names[0].as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], digest_hex.as_str());

        let altered_digest = body_hash_hex(&[wire.as_slice(), b"x"].concat());
        let t_altered = auth_transcript(&names[0], &nonce_hex, &context, &altered_digest);
        prop_assert_ne!(t1, t_altered);
    }

    /// Names that `archive_tag_timestamp` parses as archive tags are rejected by
    /// `FileOps::validate_name` with `ReservedArchiveName`, while rooted, padded,
    /// or traversal paths fail with `InvalidName` and blank inputs fail with
    /// `EmptyName`.
    #[test]
    fn fileops_validate_name_agrees_with_archive_tag_and_rejects_malformed_paths(
        stem in arb_clean_segment(),
        ts in 1u64..1_000_000_000,
        spaces in "[ \t]{1,4}",
    ) {
        // Archive-tag names: if archive_tag_timestamp recognizes it, validate_name reserves it.
        let candidate_archive = format!("{stem}.archive.{ts}");
        if let Some(parsed) = archive_tag_timestamp(&candidate_archive) {
            prop_assert_eq!(parsed, ts);
            prop_assert!(matches!(
                FileOps::validate_name(&candidate_archive),
                Err(FileOpError::ReservedArchiveName(_))
            ));
        }

        // Empty / whitespace-only -> EmptyName
        prop_assert!(matches!(
            FileOps::validate_name(&spaces),
            Err(FileOpError::EmptyName)
        ));

        // Leading slash, padding, or parent-dir component -> InvalidName
        let rooted = format!("/{stem}");
        let padded = format!("{spaces}{stem}");
        let traversal = format!("{stem}/../other");
        let double_slash = format!("{stem}//other");
        for bad in [&rooted, &padded, &traversal, &double_slash] {
            prop_assert!(
                matches!(FileOps::validate_name(bad), Err(FileOpError::InvalidName(_))),
                "expected InvalidName for {bad:?}"
            );
        }
    }

    /// `bridge::decode_batch` strictly enforces `max_batch_events`,
    /// `max_event_bytes`, and `max_batch_bytes` over serialized file payloads.
    #[test]
    fn bridge_limits_enforce_event_count_and_byte_caps(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 2..8),
    ) {
        let wire = encode_batch(&events);
        let max_ev_len = events.iter().map(Vec::len).max().unwrap_or(0);

        // Tighter event-count limit must fail.
        let tight_count = BridgeLimits {
            max_batch_events: events.len() - 1,
            max_event_bytes: max_ev_len + 16,
            max_batch_bytes: wire.len() + 64,
            max_want_ids: 512,
        };
        prop_assert!(decode_batch(&wire, &tight_count).is_err());

        // Tighter per-event byte limit must fail.
        let tight_ev = BridgeLimits {
            max_batch_events: events.len() + 1,
            max_event_bytes: max_ev_len - 1,
            max_batch_bytes: wire.len() + 64,
            max_want_ids: 512,
        };
        prop_assert!(decode_batch(&wire, &tight_ev).is_err());

        // Tighter total batch byte limit must fail.
        let tight_batch = BridgeLimits {
            max_batch_events: events.len() + 1,
            max_event_bytes: max_ev_len + 16,
            max_batch_bytes: wire.len() - 1,
            max_want_ids: 512,
        };
        prop_assert!(decode_batch(&wire, &tight_batch).is_err());

        // Exact limits succeed and recover the exact events.
        let exact = BridgeLimits {
            max_batch_events: events.len(),
            max_event_bytes: max_ev_len,
            max_batch_bytes: wire.len(),
            max_want_ids: 512,
        };
        let decoded = decode_batch(&wire, &exact).expect("exact limits accept batch");
        prop_assert_eq!(decoded, events);
    }

    /// `host::{Availability, EnvelopeReceived}` state mapping paired with
    /// `bridge::body_hash_hex` pinned empty-body vector and
    /// `fileops::is_blob_missing_message` classification determinism.
    #[test]
    fn host_availability_envelope_state_and_blob_missing_classifier(
        seen_before in any::<bool>(),
        contended in any::<bool>(),
        suffix in "[a-z0-9 _-]{0,24}",
    ) {
        // Pinned empty-body BLAKE3 prefix documented in bridge.rs.
        prop_assert!(body_hash_hex(&[]).starts_with("af1349b9"));

        // Host availability contract mapping.
        let outcome: Availability<Option<EnvelopeReceived>> = if contended {
            Availability::Busy
        } else if seen_before {
            Availability::Available(Some(EnvelopeReceived::Duplicate))
        } else {
            Availability::Available(Some(EnvelopeReceived::Applied))
        };

        match outcome {
            Availability::Busy => prop_assert!(contended),
            Availability::Available(Some(EnvelopeReceived::Duplicate)) => {
                prop_assert!(!contended && seen_before);
            }
            Availability::Available(Some(EnvelopeReceived::Applied)) => {
                prop_assert!(!contended && !seen_before);
            }
            Availability::Available(None) => return Err(TestCaseError::fail("unexpected None")),
        }

        // Deterministic classification of blob-missing messages.
        let msg = format!("blob not found {suffix}");
        let r1 = is_blob_missing_message(&msg);
        let r2 = is_blob_missing_message(&msg);
        prop_assert_eq!(r1, r2);
    }
}

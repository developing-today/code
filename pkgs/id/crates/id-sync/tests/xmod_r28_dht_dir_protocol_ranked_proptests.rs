#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `dht::directory` and `protocol::ranked`.
//!
//! Covers:
//! - `dht::directory::validate` acceptance of valid `kind:public-name` selectors and
//!   rejection of unknown kinds, invalid lengths (0 or >64), uppercase/punctuation, and
//!   missing colons.
//! - `Directory::new` bounds (rejects empty or >32 services, accepts 1..=32 valid selectors).
//! - `RoomListing::retain_live` exact boundary pruning (`expires_at > at`).
//! - `RankedFind` window validation (`> MAX_FIND_ROWS` rejected), `Count`/`First`/`Last`
//!   total consistency, and local exclusion filtering.
//!
//! ABI drift audit (`2026-12-26T07:31:48Z`): Rust-only `dht::directory` / `protocol::ranked`
//! property test suite with no C FFI exports or Roc host shims; verified free of drift against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

use id_sync::dht::directory::{Directory, Hint, RoomListing, validate};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("room"),
        Just("server"),
        Just("peer"),
        Just("presence"),
        Just("board"),
        Just("replay"),
    ]
}

fn tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

proptest! {
    #[test]
    fn dht_directory_validate_accepts_valid_and_rejects_malformed_selectors(
        kind in arb_valid_kind(),
        name in "[a-z0-9_-]{1,64}",
        bad_kind in "[a-z]{1,12}".prop_filter(
            "must not be a valid service kind",
            |k| !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay"),
        ),
        too_long in "[a-z0-9]{65,80}",
    ) {
        let valid = format!("{kind}:{name}");
        prop_assert!(validate(&valid).is_ok());

        // Unknown kind rejected.
        prop_assert!(validate(&format!("{bad_kind}:{name}")).is_err(), "condition must hold");

        // Empty name and >64-char name rejected.
        prop_assert!(validate(&format!("{kind}:")).is_err(), "condition must hold");
        prop_assert!(validate(&format!("{kind}:{too_long}")).is_err(), "condition must hold");

        // Missing colon and uppercase characters rejected.
        prop_assert!(validate(&name).is_err());
        prop_assert!(validate(&format!("{kind}:BAD_UPPER")).is_err(), "condition must hold");
    }

    #[test]
    fn dht_directory_new_enforces_service_count_bounds(
        count in 1usize..=32usize,
    ) {
        prop_assert!(Directory::new(vec![]).is_err());

        let valid_services: Vec<String> = (0..count).map(|i| format!("room:svc-{i}")).collect();
        prop_assert!(Directory::new(valid_services).is_ok());

        let too_many: Vec<String> = (0..33).map(|i| format!("room:svc-{i}")).collect();
        prop_assert!(Directory::new(too_many).is_err());
    }

    #[test]
    fn dht_directory_room_listing_retain_live_prunes_strictly_at_expiry(
        room_exp in 0u64..10_000u64,
        svc_exps in proptest::collection::vec(0u64..10_000u64, 0..10),
        at in 0u64..10_000u64,
    ) {
        let expected_live_svcs: Vec<u64> = svc_exps.iter().copied().filter(|&e| e > at).collect();
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-1".to_owned(),
                service: "room:alpha".to_owned(),
                expires_at: room_exp,
            },
            services: svc_exps
                .into_iter()
                .enumerate()
                .map(|(i, expires_at)| Hint {
                    endpoint: "ep-1".to_owned(),
                    service: format!("board:svc-{i}"),
                    expires_at,
                })
                .collect(),
        };
        let room_alive = listing.retain_live(at);
        prop_assert_eq!(room_alive, room_exp > at);
        let remaining_exps: Vec<u64> = listing.services.iter().map(|h| h.expires_at).collect();
        prop_assert_eq!(remaining_exps, expected_live_svcs);
    }

    #[test]
    fn ranked_find_window_bounds_and_count_consistency(
        over in 1u32..1000u32,
        names in proptest::collection::vec(
            prop_oneof![
                Just("alpha"),
                Just("alpha-beta"),
                Just("gamma-alpha"),
                Just("beta-only"),
                Just("delta"),
            ],
            0..40,
        ),
        limit in 0u32..16u32,
        prefer_name in any::<bool>(),
    ) {
        // Windows above MAX_FIND_ROWS must fail closed.
        let too_big = MAX_FIND_ROWS.saturating_add(over);
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::First(too_big)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(too_big)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &[]).is_ok());

        let exclude = vec!["beta".to_owned()];
        let mut unbounded = RankedFind::new("alpha", prefer_name, None, &exclude).unwrap();
        let mut count_only = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &exclude).unwrap();
        let mut first_w = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &exclude).unwrap();
        let mut last_w = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &exclude).unwrap();

        for (idx, name) in names.iter().enumerate() {
            let t = tag(name, (idx & 0xff) as u8);
            unbounded.push(tag(name, (idx & 0xff) as u8)).unwrap();
            count_only.push(tag(name, (idx & 0xff) as u8)).unwrap();
            first_w.push(tag(name, (idx & 0xff) as u8)).unwrap();
            last_w.push(t).unwrap();
        }

        let (tot_all, rows_all) = unbounded.finish();
        let (tot_cnt, rows_cnt) = count_only.finish();
        let (tot_first, rows_first) = first_w.finish();
        let (tot_last, rows_last) = last_w.finish();

        prop_assert_eq!(tot_all, rows_all.len() as u64);
        prop_assert_eq!(tot_cnt, tot_all);
        prop_assert_eq!(tot_first, tot_all);
        prop_assert_eq!(tot_last, tot_all);
        prop_assert!(rows_cnt.is_empty());
        prop_assert_eq!(rows_first.len(), rows_all.len().min(limit as usize));
        prop_assert_eq!(rows_last.len(), rows_all.len().min(limit as usize));

        // Excluded substring "beta" must never appear in any retained row name.
        for row in &rows_all {
            prop_assert!(!row.name.to_lowercase().contains("beta"));
        }
    }
}

//! Property-based edge-case tests for `id_worlds::world_native::graph_pages`.
//!
//! Exercises `Snapshot::pin`, `Snapshot::reference`, `Journal::reference`, and
//! `Session::open` / `Session::finish` invariants across valid and invalid
//! queries, duplicate/over-budget projections, grant ceilings, and replay
//! receipt checks.

use std::collections::BTreeSet;

use id_core::portable_graph::{cid, digest};
use id_worlds::world_native::graph_pages::{Grant, Journal, Session, Snapshot};
use id_worlds::world_native::graph_reads::Limits;
use proptest::prelude::*;

const VALID_BUILD_SHA256: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const fn valid_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 64 << 10,
        bandwidth: 1 << 20,
        output: 1 << 20,
        input: 256 << 10,
        effects: 32,
    }
}

fn arb_term() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn arb_unique_cids(max_len: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..=max_len).prop_map(
        |payloads| {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for p in payloads {
                let id = cid(&p);
                if seen.insert(id.clone()) {
                    out.push(id);
                }
            }
            out
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Snapshot::pin` accepts valid `names:`, `search:`, and `links:` queries
    /// with unique content IDs within `max_rows`, produces a deterministic
    /// content-addressed reference, and rejects duplicate IDs or over-budget
    /// projections.
    #[test]
    fn snapshot_pin_valid_queries_are_deterministic_and_reject_duplicates_or_over_budget(
        kind_idx in 0u8..3u8,
        term in arb_term(),
        link_seed in prop::collection::vec(any::<u8>(), 0..32),
        items in arb_unique_cids(12),
    ) {
        let query = match kind_idx {
            0 => format!("names:{term}"),
            1 => format!("search:{term}"),
            _ => format!("links:{}", cid(&link_seed)),
        };

        let first = Snapshot::pin(&query, items.clone(), items.len());
        prop_assert!(first.is_ok(), "valid snapshot pin failed for query {query:?}");
        let second = Snapshot::pin(&query, items.clone(), items.len());
        prop_assert!(second.is_ok(), "repeat snapshot pin failed for query {query:?}");

        if let (Ok(snap_a), Ok(snap_b)) = (first, second) {
            prop_assert_eq!(snap_a.reference(), snap_b.reference());
            prop_assert!(digest(snap_a.reference()).is_ok());
        }

        if let Some(over_limit) = items.len().checked_sub(1) {
            let over = Snapshot::pin(&query, items.clone(), over_limit);
            prop_assert!(over.is_err(), "expected projection too large error");
        }

        if let Some(first_id) = items.first().cloned() {
            let mut dup_items = items;
            dup_items.push(first_id);
            let dup = Snapshot::pin(&query, dup_items.clone(), dup_items.len());
            prop_assert!(dup.is_err(), "expected duplicate result error");
        }
    }

    /// `Snapshot::pin` rejects queries with ASCII control bytes, lengths over
    /// 512 bytes, missing `:` separators, unknown query kinds, or whitespace-
    /// only `names:`/`search:` terms.
    #[test]
    fn snapshot_pin_rejects_control_bytes_missing_colon_or_unknown_kind(
        prefix in "[a-z]{1,8}",
        term in arb_term(),
        ctrl in prop::sample::select(vec![0x00u8, 0x07u8, 0x0au8, 0x0du8, 0x1fu8, 0x7fu8]),
        spaces in "[ \\t]{0,8}",
    ) {
        let mut with_ctrl = format!("names:{term}");
        with_ctrl.push(char::from(ctrl));
        prop_assert!(Snapshot::pin(&with_ctrl, Vec::new(), 4).is_err());

        let too_long = format!("names:{}", "a".repeat(513));
        prop_assert!(Snapshot::pin(&too_long, Vec::new(), 4).is_err());

        let no_colon = format!("{prefix}_{term}");
        prop_assert!(Snapshot::pin(&no_colon, Vec::new(), 4).is_err());

        let bad_kind = format!("unknown_{prefix}:{term}");
        prop_assert!(Snapshot::pin(&bad_kind, Vec::new(), 4).is_err());

        let blank_names = format!("names:{spaces}");
        prop_assert!(Snapshot::pin(&blank_names, Vec::new(), 4).is_err());

        let blank_search = format!("search:{spaces}");
        prop_assert!(Snapshot::pin(&blank_search, Vec::new(), 4).is_err());

        let bad_links = format!("links:not-a-digest-{term}");
        prop_assert!(Snapshot::pin(&bad_links, Vec::new(), 4).is_err());
    }

    /// `Session::open` enforces grant token, build SHA-256, object visibility,
    /// page-size bounds, and replay receipt matching, and `Session::finish`
    /// releases a deterministic empty `Journal`.
    #[test]
    fn session_open_enforces_grant_bounds_visibility_and_receipt_matching(
        term in arb_term(),
        items in arb_unique_cids(6),
        max_page in 1usize..=250usize,
        effects in 1usize..=256usize,
        bad_max_page in prop_oneof![Just(0usize), 251usize..=500usize],
    ) {
        let query = format!("search:{term}");
        let Ok(snapshot) = Snapshot::pin(&query, items, 16) else {
            prop_assert!(false, "valid snapshot should pin");
            return Ok(());
        };
        let mut limits = valid_limits();
        limits.effects = effects;

        let visible_yes = |_id: &str| true;
        let visible_no = |_id: &str| false;

        let grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "pub-1",
            app: "app-1",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy-1",
            visible: &visible_yes,
            max_page,
            limits,
        };

        let session = Session::open(&grant, None);
        prop_assert!(session.is_ok(), "valid grant should open session");
        if let Ok(opened) = session {
            let finished = opened.finish();
            prop_assert!(finished.is_ok(), "clean session should finish");
            if let Ok(journal) = finished {
                prop_assert_eq!(journal.input, 0);
                prop_assert_eq!(journal.output, 0);
                prop_assert_eq!(journal.bandwidth, 0);
                let ref_a = journal.reference();
                let ref_b = Journal::default().reference();
                prop_assert!(ref_a.is_ok() && ref_b.is_ok());
                if let (Ok(ra), Ok(rb)) = (ref_a, ref_b) {
                    prop_assert_eq!(ra.as_str(), rb.as_str());
                    let replay_ok = Session::open(&grant, Some((&journal, ra.as_str())));
                    prop_assert!(replay_ok.is_ok(), "matching replay receipt should open");
                    let replay_bad = Session::open(&grant, Some((&journal, "sha256:wrong")));
                    prop_assert!(replay_bad.is_err(), "mismatched replay receipt must fail");
                }
            }
        }

        let invisible_grant = Grant {
            visible: &visible_no,
            ..grant
        };
        prop_assert!(Session::open(&invisible_grant, None).is_err());

        let bad_page_grant = Grant {
            max_page: bad_max_page,
            ..grant
        };
        prop_assert!(Session::open(&bad_page_grant, None).is_err());

        let bad_sha_grant = Grant {
            build_sha256: "NOT-A-VALID-LOWERCASE-SHA256",
            ..grant
        };
        prop_assert!(Session::open(&bad_sha_grant, None).is_err());
    }
}

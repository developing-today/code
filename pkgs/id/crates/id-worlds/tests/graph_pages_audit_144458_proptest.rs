//! Property-based and boundary audit tests for `id_worlds::world_native::graph_pages`.
//!
//! Exercises content-addressed projection pinning, paged `graph.get` delivery,
//! cursor context binding, deterministic zero-bandwidth replay, visibility
//! enforcement, grant/limit validation, and session fail-closed semantics.

use anyhow::{Result, bail};
use id_core::portable_graph::cid;
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_pages::{Grant, Session, Snapshot};
use id_worlds::world_native::graph_reads::Limits;
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FRAME_BYTES: usize = 44 << 10;

fn generous_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        input: 1 << 20,
        output: 1 << 20,
        effects: 256,
    }
}

fn make_grant<'a>(
    snapshot: &'a Snapshot,
    visible: &'a dyn Fn(&str) -> bool,
    max_page: usize,
    limits: Limits,
) -> Grant<'a> {
    Grant {
        snapshot,
        object: snapshot.reference(),
        publisher: "host",
        app: "viewer",
        build_sha256: VALID_BUILD_SHA,
        policy: "viewer-policy",
        visible,
        max_page,
        limits,
    }
}

struct PageDriver {
    object: String,
    query: String,
    limit: usize,
    cursor: Value,
    delivered: Vec<String>,
    pages: usize,
}

impl PageDriver {
    fn new(object: String, query: String, limit: usize) -> Self {
        Self {
            object,
            query,
            limit,
            cursor: Value::Null,
            delivered: Vec::new(),
            pages: 0,
        }
    }
}

impl WorldProgram for PageDriver {
    fn wants(&mut self) -> Result<Option<String>> {
        let req = json!({
            "requests": [{
                "id": format!("page-{}", self.pages),
                "cap": "graph.get",
                "args": {
                    "ref": self.object,
                    "query": self.query,
                    "limit": self.limit,
                    "cursor": self.cursor,
                }
            }]
        });
        Ok(Some(req.to_string()))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            bail!("expected System event");
        };
        let parsed: Value = serde_json::from_str(event)?;
        let Some(arr) = parsed["value"]["items"].as_array() else {
            bail!("missing value.items array");
        };
        for item in arr {
            let Some(s) = item.as_str() else {
                bail!("non-string item in page");
            };
            self.delivered.push(s.to_owned());
        }
        self.cursor = parsed["value"]["cursor"].clone();
        self.pages += 1;
        Ok(())
    }
}

fn valid_term_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn unique_cids(count: usize) -> Vec<String> {
    (0..count)
        .map(|i| cid(&i.to_le_bytes()))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn snapshot_pin_validates_query_uniqueness_budget_and_determinism(
        term in valid_term_strategy(),
        kind_idx in 0_u8..3,
        count in 0_usize..=16,
    ) {
        let query = match kind_idx {
            0 => format!("names:{term}"),
            1 => format!("search:{term}"),
            _ => format!("links:{}", cid(term.as_bytes())),
        };
        let items = unique_cids(count);

        let snap1 = Snapshot::pin(&query, items.clone(), count);
        let snap2 = Snapshot::pin(&query, items.clone(), count);
        prop_assert!(snap1.is_ok());
        prop_assert!(snap2.is_ok());
        if let (Ok(s1), Ok(s2)) = (snap1, snap2) {
            prop_assert_eq!(s1.reference(), s2.reference());

            // Reversing >= 2 items changes the content-addressed projection reference.
            if count >= 2 {
                let mut rev = items.clone();
                rev.reverse();
                if let Ok(s_rev) = Snapshot::pin(&query, rev, count) {
                    prop_assert_ne!(s1.reference(), s_rev.reference());
                }
            }
        }

        // Exceeding max_rows is rejected.
        if count >= 1 {
            prop_assert!(Snapshot::pin(&query, items.clone(), count - 1).is_err());

            // Duplicate IDs are rejected.
            let mut dup = items.clone();
            dup.push(items[0].clone());
            prop_assert!(Snapshot::pin(&query, dup, count + 1).is_err());
        }

        // Invalid queries are rejected. Bind the formatted queries first:
        // captured format args cannot capture inside `prop_assert!`, which
        // stringifies its condition into a format string.
        let unknown_query = format!("unknown:{term}");
        prop_assert!(Snapshot::pin(&unknown_query, Vec::new(), 4).is_err());
        prop_assert!(Snapshot::pin("names:   \t ", Vec::new(), 4).is_err());
        let newline_query = format!("names:{term}\n");
        prop_assert!(Snapshot::pin(&newline_query, Vec::new(), 4).is_err());
        let oversized = format!("names:{}", "a".repeat(512));
        prop_assert!(Snapshot::pin(&oversized, Vec::new(), 4).is_err());
    }

    #[test]
    fn full_pagination_reconstructs_exact_snapshot_and_replays_zero_bandwidth(
        term in valid_term_strategy(),
        count in 1_usize..=24,
        page_size in 1_usize..=8,
    ) {
        let query = format!("search:{term}");
        let items = unique_cids(count);
        let snap_res = Snapshot::pin(&query, items.clone(), count);
        prop_assert!(snap_res.is_ok());
        if let Ok(snap) = snap_res {
            let allow_all = |_: &str| true;
            let grant = make_grant(&snap, &allow_all, page_size.max(8), generous_limits());

            // Live run.
            let sess_res = Session::open(&grant, None);
            prop_assert!(sess_res.is_ok());
            if let Ok(mut session) = sess_res {
                let mut driver = PageDriver::new(snap.reference().to_owned(), query.clone(), page_size);
                loop {
                    prop_assert!(session.answer(&mut driver).is_ok());
                    if driver.cursor.is_null() {
                        break;
                    }
                }
                let expected_pages = count.div_ceil(page_size);
                prop_assert_eq!(driver.pages, expected_pages);
                prop_assert_eq!(&driver.delivered, &items);

                let live_res = session.finish();
                prop_assert!(live_res.is_ok());
                if let Ok(live_journal) = live_res {
                    prop_assert_eq!(live_journal.bandwidth, live_journal.output);
                    prop_assert!(live_journal.output > 0);
                    prop_assert!(live_journal.input > 0);

                    let receipt_res = live_journal.reference();
                    prop_assert!(receipt_res.is_ok());
                    if let Ok(receipt) = receipt_res {
                        // Wrong receipt is rejected.
                        let bad_receipt = cid(b"wrong-receipt");
                        prop_assert!(Session::open(&grant, Some((&live_journal, &bad_receipt))).is_err());

                        // Valid replay reconstructs identical items with zero bandwidth.
                        let replay_open = Session::open(&grant, Some((&live_journal, &receipt)));
                        prop_assert!(replay_open.is_ok());
                        if let Ok(mut replay_sess) = replay_open {
                            let mut replay_driver = PageDriver::new(
                                snap.reference().to_owned(),
                                query.clone(),
                                page_size,
                            );
                            loop {
                                prop_assert!(replay_sess.answer(&mut replay_driver).is_ok());
                                if replay_driver.cursor.is_null() {
                                    break;
                                }
                            }
                            prop_assert_eq!(&replay_driver.delivered, &items);
                            let replay_fin = replay_sess.finish();
                            prop_assert!(replay_fin.is_ok());
                            if let Ok(replay_journal) = replay_fin {
                                prop_assert_eq!(replay_journal.bandwidth, 0);
                                prop_assert_eq!(replay_journal.output, live_journal.output);
                                prop_assert_eq!(replay_journal.input, live_journal.input);
                                if let Ok(replay_ref) = replay_journal.reference() {
                                    // Compare by reference: `receipt` is
                                    // borrowed again for the early-finish
                                    // replay below.
                                    prop_assert_eq!(&replay_ref, &receipt);
                                }
                            }
                        }

                        // Early finish before consuming replay entries is rejected.
                        if let Ok(early_sess) = Session::open(&grant, Some((&live_journal, &receipt))) {
                            prop_assert!(early_sess.finish().is_err());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn session_open_enforces_grant_and_limits_bounds(
        bad_max_page in prop_oneof![Just(0_usize), 251_usize..500],
        bad_effects in prop_oneof![Just(0_usize), 257_usize..500],
    ) {
        let snap_res = Snapshot::pin("names:bounds", unique_cids(2), 2);
        prop_assert!(snap_res.is_ok());
        if let Ok(snap) = snap_res {
            let allow_all = |_: &str| true;
            let deny_all = |_: &str| false;

            // Invisible root object is denied.
            let g_hidden = make_grant(&snap, &deny_all, 10, generous_limits());
            prop_assert!(Session::open(&g_hidden, None).is_err());

            // Uppercase build_sha256 is denied.
            let mut g_upper = make_grant(&snap, &allow_all, 10, generous_limits());
            g_upper.build_sha256 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
            prop_assert!(Session::open(&g_upper, None).is_err());

            // Mismatched object reference is denied.
            let other_cid = cid(b"different-object");
            let mut g_wrong_obj = make_grant(&snap, &allow_all, 10, generous_limits());
            g_wrong_obj.object = &other_cid;
            prop_assert!(Session::open(&g_wrong_obj, None).is_err());

            // Out-of-range max_page is denied.
            let g_page = make_grant(&snap, &allow_all, bad_max_page, generous_limits());
            prop_assert!(Session::open(&g_page, None).is_err());

            // Out-of-range effects ceiling is denied.
            let mut lim_eff = generous_limits();
            lim_eff.effects = bad_effects;
            let g_eff = make_grant(&snap, &allow_all, 10, lim_eff);
            prop_assert!(Session::open(&g_eff, None).is_err());

            // in_flight below FRAME_BYTES is denied.
            let mut lim_small_flight = generous_limits();
            lim_small_flight.in_flight = FRAME_BYTES - 1;
            let g_flight = make_grant(&snap, &allow_all, 10, lim_small_flight);
            prop_assert!(Session::open(&g_flight, None).is_err());
        }
    }

    #[test]
    fn tampered_cursor_fails_and_poisons_session(
        tamper_mode in 0_u8..4,
    ) {
        let query = "names:cursor-check".to_owned();
        let items = unique_cids(6);
        let snap_res = Snapshot::pin(&query, items, 6);
        prop_assert!(snap_res.is_ok());
        if let Ok(snap) = snap_res {
            let allow_all = |_: &str| true;
            let grant = make_grant(&snap, &allow_all, 10, generous_limits());
            if let Ok(mut session) = Session::open(&grant, None) {
                let mut driver = PageDriver::new(snap.reference().to_owned(), query, 2);
                prop_assert!(session.answer(&mut driver).is_ok());
                prop_assert!(!driver.cursor.is_null());

                match tamper_mode {
                    0 => driver.cursor["position"] = json!("0"),
                    1 => driver.cursor["position"] = json!("1"),
                    2 => driver.cursor["context"] = json!(cid(b"forged-context")),
                    _ => driver.limit = 3,
                }
                prop_assert!(session.answer(&mut driver).is_err());
                // Failed session refuses subsequent finish() as well.
                prop_assert!(session.finish().is_err());
            }
        }
    }

    #[test]
    fn item_visibility_revocation_blocks_containing_page(
        count in 2_usize..=10,
        hidden_idx in 0_usize..10,
    ) {
        let idx = hidden_idx % count;
        let query = "search:visibility".to_owned();
        let items = unique_cids(count);
        let hidden_id = items[idx].clone();
        let snap_res = Snapshot::pin(&query, items, count);
        prop_assert!(snap_res.is_ok());
        if let Ok(snap) = snap_res {
            let vis = |id: &str| id != hidden_id;
            let grant = make_grant(&snap, &vis, count, generous_limits());
            if let Ok(mut session) = Session::open(&grant, None) {
                let mut driver = PageDriver::new(snap.reference().to_owned(), query, count);
                prop_assert!(session.answer(&mut driver).is_err());
                prop_assert!(session.finish().is_err());
            }
        }
    }
}

#[test]
fn empty_snapshot_delivers_single_empty_page_with_null_cursor() {
    let query = "names:empty".to_owned();
    let snap_res = Snapshot::pin(&query, Vec::new(), 0);
    assert!(snap_res.is_ok());
    if let Ok(snap) = snap_res {
        let allow_all = |_: &str| true;
        let grant = make_grant(&snap, &allow_all, 10, generous_limits());
        let sess_res = Session::open(&grant, None);
        assert!(sess_res.is_ok());
        if let Ok(mut session) = sess_res {
            let mut driver = PageDriver::new(snap.reference().to_owned(), query, 5);
            assert!(session.answer(&mut driver).is_ok());
            assert_eq!(driver.pages, 1);
            assert!(driver.delivered.is_empty());
            assert!(driver.cursor.is_null());
            let fin = session.finish();
            assert!(fin.is_ok());
            if let Ok(j) = fin {
                assert!(j.reference().is_ok());
            }
        }
    }
}

#[test]
fn bandwidth_below_frame_ceiling_blocks_tiny_page_audit_pin() {
    let query = "names:bw-pin".to_owned();
    let snap_res = Snapshot::pin(&query, unique_cids(1), 1);
    assert!(snap_res.is_ok());
    if let Ok(snap) = snap_res {
        let allow_all = |_: &str| true;
        let mut limits = generous_limits();
        limits.bandwidth = 4_096; // Passes Session::open, but < FRAME_BYTES (44 KiB).
        let grant = make_grant(&snap, &allow_all, 5, limits);
        let sess_res = Session::open(&grant, None);
        assert!(sess_res.is_ok());
        if let Ok(mut session) = sess_res {
            let mut driver = PageDriver::new(snap.reference().to_owned(), query, 1);
            assert!(session.answer(&mut driver).is_err());
            assert!(session.finish().is_err());
        }
    }
}

//! Property-based audit tests for `id_worlds::world_native::graph_pages`.
//!
//! Producer run: `20261228-033454` (`Gemini`, generic runtime name only).
//! Verifies `Snapshot::pin` query/CID/budget/dedup invariants, paginated
//! `Session` delivery order with visibility filtering, and deterministic replay.

use anyhow::Result;
use id_core::portable_graph::cid;
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_pages::{Grant, Session, Snapshot};
use id_worlds::world_native::graph_reads::Limits;
use proptest::prelude::*;
use serde_json::{Value, json};

const BUILD_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn default_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        input: 1 << 20,
        output: 1 << 20,
        effects: 256,
    }
}

struct PageReader {
    object: String,
    query: String,
    limit: usize,
    cursor: Value,
    collected: Vec<String>,
    events: Vec<String>,
}

impl PageReader {
    fn new(object: String, query: String, limit: usize) -> Self {
        Self {
            object,
            query,
            limit,
            cursor: Value::Null,
            collected: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl WorldProgram for PageReader {
    fn wants(&mut self) -> Result<Option<String>> {
        let req = json!({
            "requests": [{
                "id": format!("p{}", self.events.len()),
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
            anyhow::bail!("expected system event");
        };
        let parsed: Value = serde_json::from_str(event)?;
        self.cursor = parsed["value"]["cursor"].clone();
        if let Some(arr) = parsed["value"]["items"].as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    self.collected.push(s.to_owned());
                }
            }
        }
        self.events.push(event.clone());
        Ok(())
    }
}

proptest! {
    /// `Snapshot::pin` accepts valid `names:`/`search:`/`links:` queries with
    /// unique CIDs up to `max_rows`, rejects over-budget or duplicate inputs,
    /// and computes a deterministic CID independent of `max_rows`.
    #[test]
    fn prop_snapshot_pin_determinism_budget_and_dedup(
        term in "[a-zA-Z0-9_-]{1,24}",
        kind_idx in 0u8..3u8,
        seeds in proptest::collection::btree_set(any::<u8>(), 0..=12),
        extra_budget in 0usize..16usize,
    ) {
        let query = match kind_idx {
            0 => format!("names:{term}"),
            1 => format!("search:{term}"),
            _ => format!("links:{}", cid(term.as_bytes())),
        };
        let items: Vec<String> = seeds.iter().map(|&b| cid(&[b])).collect();
        let n = items.len();

        let Ok(snap_exact) = Snapshot::pin(&query, items.clone(), n) else {
            return Err(TestCaseError::fail("valid snapshot failed to pin"));
        };
        let Ok(snap_extra) = Snapshot::pin(&query, items.clone(), n + extra_budget) else {
            return Err(TestCaseError::fail("valid snapshot with extra budget failed"));
        };
        prop_assert_eq!(snap_exact.reference(), snap_extra.reference());

        if n > 0 {
            prop_assert!(Snapshot::pin(&query, items.clone(), n - 1).is_err());

            let mut dup = items.clone();
            dup.push(items[0].clone());
            prop_assert!(Snapshot::pin(&query, dup, n + 1).is_err());
        }
        if n >= 2 {
            let mut reversed = items;
            reversed.reverse();
            let Ok(snap_rev) = Snapshot::pin(&query, reversed, n) else {
                return Err(TestCaseError::fail("reversed snapshot failed to pin"));
            };
            prop_assert_ne!(snap_exact.reference(), snap_rev.reference());
        }
    }

    /// `Snapshot::pin` rejects control characters, missing kind prefix,
    /// unsupported query kinds, whitespace-only terms, and invalid CIDs.
    #[test]
    fn prop_snapshot_pin_rejects_malformed_queries_and_items(
        term in "[a-z]{1,12}",
        ctrl in 0u8..32u8,
    ) {
        let with_ctrl = format!("names:{term}{}", char::from(ctrl));
        prop_assert!(Snapshot::pin(&with_ctrl, Vec::new(), 4).is_err());

        prop_assert!(Snapshot::pin(&term, Vec::new(), 4).is_err());
        prop_assert!(Snapshot::pin(&format!("unknown:{term}"), Vec::new(), 4).is_err(), "expected the asserted condition to hold");
        prop_assert!(Snapshot::pin("names:   ", Vec::new(), 4).is_err());
        prop_assert!(Snapshot::pin("links:not-a-cid", Vec::new(), 4).is_err());
        prop_assert!(
            Snapshot::pin(&format!("names:{term}"), vec!["not-a-cid".to_owned()], 4).is_err()
        , "expected the asserted condition to hold");
    }

    /// Paginating a `Snapshot` through `Session` delivers every visible item in
    /// exact snapshot order across arbitrary page limits, and replaying the
    /// resulting `Journal` yields the exact same event stream and reference.
    #[test]
    fn prop_session_pagination_and_replay_determinism(
        term in "[a-z0-9]{1,16}",
        count in 1usize..=12usize,
        page_limit in 1usize..=5usize,
        mask in any::<u16>(),
    ) {
        let query = format!("names:{term}");
        let items: Vec<String> = (0..count)
            .map(|i| cid(&[u8::try_from(i).unwrap_or(0)]))
            .collect();
        // Current production contract: `visible` is a fail-closed revocation
        // predicate, not a filter. Session::open requires visible(object)
        // (graph_pages.rs Session::open) and Session::answer refuses a whole
        // page when any item on it is not visible (graph_pages.rs eligible
        // check); production's own test_page_grants_limits_and_cursors
        // asserts a hidden item makes run() fail. The pagination half
        // therefore runs with every item visible; the mask picks one item
        // for the fail-closed half below.
        let expected_visible: Vec<String> = items.clone();

        let Ok(snapshot) = Snapshot::pin(&query, items.clone(), count) else {
            return Err(TestCaseError::fail("snapshot pin failed"));
        };
        let visible_fn = |_: &str| true;

        let grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            visible: &visible_fn,
            max_page: 20,
            limits: default_limits(),
        };

        let mut reader = PageReader::new(snapshot.reference().to_owned(), query.clone(), page_limit);
        let Ok(mut session) = Session::open(&grant, None) else {
            return Err(TestCaseError::fail("Session::open failed"));
        };
        for _ in 0..32 {
            if session.answer(&mut reader).is_err() {
                return Err(TestCaseError::fail("Session::answer failed"));
            }
            if reader.cursor.is_null() {
                break;
            }
        }
        prop_assert!(reader.cursor.is_null());
        prop_assert_eq!(&reader.collected, &expected_visible);

        let Ok(journal) = session.finish() else {
            return Err(TestCaseError::fail("Session::finish failed"));
        };
        let Ok(jref) = journal.reference() else {
            return Err(TestCaseError::fail("Journal::reference failed"));
        };

        let mut replay_reader = PageReader::new(snapshot.reference().to_owned(), query.clone(), page_limit);
        let Ok(mut replay_session) = Session::open(&grant, Some((&journal, &jref))) else {
            return Err(TestCaseError::fail("replay Session::open failed"));
        };
        for _ in 0..reader.events.len() {
            if replay_session.answer(&mut replay_reader).is_err() {
                return Err(TestCaseError::fail("replay Session::answer failed"));
            }
        }
        prop_assert_eq!(&replay_reader.events, &reader.events);
        prop_assert_eq!(&replay_reader.collected, &expected_visible);

        // Fail-closed half: hiding one item (chosen by mask) refuses the
        // session at or before the page that would have delivered it, and
        // only the whole pages before that page are delivered.
        let hidden_idx = (mask as usize) % count;
        let hidden = items[hidden_idx].clone();
        let visible2 = |id: &str| id != hidden;
        let grant2 = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            visible: &visible2,
            max_page: 20,
            limits: default_limits(),
        };
        let mut reader2 = PageReader::new(snapshot.reference().to_owned(), query, page_limit);
        let Ok(mut session2) = Session::open(&grant2, None) else {
            return Err(TestCaseError::fail("fail-closed Session::open failed"));
        };
        let mut refused = false;
        for _ in 0..32 {
            if session2.answer(&mut reader2).is_err() {
                refused = true;
                break;
            }
            if reader2.cursor.is_null() {
                break;
            }
        }
        prop_assert!(refused);
        let hidden_page_start = hidden_idx - (hidden_idx % page_limit);
        prop_assert_eq!(&reader2.collected, &items[..hidden_page_start]);
    }
}

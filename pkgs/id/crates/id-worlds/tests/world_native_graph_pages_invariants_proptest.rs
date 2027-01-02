//! Property-based invariants for `id_worlds::world_native::graph_pages`.
//!
//! Additive integration suite covering `Snapshot::pin` validation, deterministic
//! content-ID references, `Session::open` grant checks, and full paging +
//! replay journal equivalence without modifying production code.
//!
//! Refs #20785

use anyhow::Result;
use id_core::portable_graph::cid;
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_pages::{Grant, Journal, Session, Snapshot};
use id_worlds::world_native::graph_reads::Limits;
use proptest::prelude::*;
use serde_json::{Value, json};

struct PagingReader {
    object: String,
    query: String,
    limit: usize,
    cursor: Value,
    pages: Vec<Value>,
}

impl PagingReader {
    fn new(snapshot: &Snapshot, query: &str, limit: usize) -> Self {
        Self {
            object: snapshot.reference().to_owned(),
            query: query.to_owned(),
            limit,
            cursor: Value::Null,
            pages: Vec::new(),
        }
    }
}

impl WorldProgram for PagingReader {
    fn wants(&mut self) -> Result<Option<String>> {
        let payload = json!({
            "requests": [{
                "id": format!("page-{}", self.pages.len()),
                "cap": "graph.get",
                "args": {
                    "ref": self.object,
                    "query": self.query,
                    "limit": self.limit,
                    "cursor": self.cursor,
                }
            }]
        });
        Ok(Some(payload.to_string()))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            anyhow::bail!("unexpected world event kind");
        };
        let decoded: Value = serde_json::from_str(event)?;
        self.cursor = decoded["value"]["cursor"].clone();
        self.pages.push(decoded["value"]["items"].clone());
        Ok(())
    }
}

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

fn make_items(count: usize) -> Vec<String> {
    (0..count)
        .map(|i| cid(&u64::try_from(i).unwrap_or(u64::MAX).to_le_bytes()))
        .collect()
}

fn make_grant<'a>(
    snapshot: &'a Snapshot,
    object: &'a str,
    visible: &'a dyn Fn(&str) -> bool,
) -> Grant<'a> {
    Grant {
        snapshot,
        object,
        publisher: "host",
        app: "viewer",
        build_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        policy: "viewer-policy",
        visible,
        max_page: 20,
        limits: default_limits(),
    }
}

proptest! {
    #[test]
    fn snapshot_pin_is_deterministic_and_rejects_over_budget(
        term in "[a-z0-9_-]{1,24}",
        count in 0_usize..16,
    ) {
        let query = format!("names:{term}");
        let items = make_items(count);
        let s1 = match Snapshot::pin(&query, items.clone(), count) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "pin failed: {err}");
                return Ok(());
            }
        };
        let s2 = match Snapshot::pin(&query, items.clone(), count) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "second pin failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(s1.reference(), s2.reference());
        if count > 0 {
            prop_assert!(Snapshot::pin(&query, items, count - 1).is_err());
        }
    }

    #[test]
    fn snapshot_pin_rejects_duplicates_and_bad_queries(
        term in "[a-z0-9_-]{1,16}",
        seed in 0_u64..10_000,
    ) {
        let id = cid(&seed.to_le_bytes());
        let query = format!("search:{term}");
        prop_assert!(Snapshot::pin(&query, vec![id.clone(), id], 4).is_err());
        prop_assert!(Snapshot::pin("unknown:term", Vec::new(), 4).is_err());
        prop_assert!(Snapshot::pin("missing-kind", Vec::new(), 4).is_err());
        prop_assert!(Snapshot::pin("names:   ", Vec::new(), 4).is_err());
    }

    #[test]
    fn paging_covers_all_items_and_replay_matches_receipt(
        term in "[a-z0-9_-]{1,16}",
        count in 1_usize..25,
        limit in 1_usize..10,
    ) {
        let query = format!("names:{term}");
        let items = make_items(count);
        let snapshot = match Snapshot::pin(&query, items.clone(), count) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "pin failed: {err}");
                return Ok(());
            }
        };
        let allow_all = |_: &str| true;
        let grant = make_grant(&snapshot, snapshot.reference(), &allow_all);
        let mut session = match Session::open(&grant, None) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "open failed: {err}");
                return Ok(());
            }
        };
        let mut reader = PagingReader::new(&snapshot, &query, limit);
        loop {
            if let Err(err) = session.answer(&mut reader) {
                prop_assert!(false, "answer failed: {err}");
                return Ok(());
            }
            if reader.cursor.is_null() {
                break;
            }
        }
        let journal: Journal = match session.finish() {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "finish failed: {err}");
                return Ok(());
            }
        };
        let receipt = match journal.reference() {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "journal reference failed: {err}");
                return Ok(());
            }
        };
        let flattened: Vec<String> = reader
            .pages
            .iter()
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        prop_assert_eq!(flattened, items);
        prop_assert!(journal.bandwidth <= default_limits().bandwidth);
        prop_assert!(journal.input <= default_limits().input);
        prop_assert!(journal.output <= default_limits().output);

        let mut replay_session = match Session::open(&grant, Some((&journal, &receipt))) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "replay open failed: {err}");
                return Ok(());
            }
        };
        let mut replay_reader = PagingReader::new(&snapshot, &query, limit);
        loop {
            if let Err(err) = replay_session.answer(&mut replay_reader) {
                prop_assert!(false, "replay answer failed: {err}");
                return Ok(());
            }
            if replay_reader.cursor.is_null() {
                break;
            }
        }
        let replay_journal = match replay_session.finish() {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "replay finish failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(replay_journal.bandwidth, 0);
        let replay_receipt = match replay_journal.reference() {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "replay reference failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(replay_receipt, receipt);
    }

    #[test]
    fn open_rejects_invisible_object_or_mismatched_reference(
        term in "[a-z0-9_-]{1,12}",
    ) {
        let query = format!("names:{term}");
        let snapshot = match Snapshot::pin(&query, make_items(1), 4) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "pin failed: {err}");
                return Ok(());
            }
        };
        let deny_all = |_: &str| false;
        let denied = make_grant(&snapshot, snapshot.reference(), &deny_all);
        prop_assert!(Session::open(&denied, None).is_err());

        let allow_all = |_: &str| true;
        let other_ref = cid(b"different-snapshot");
        let mismatch = make_grant(&snapshot, &other_ref, &allow_all);
        prop_assert!(Session::open(&mismatch, None).is_err());
    }
}

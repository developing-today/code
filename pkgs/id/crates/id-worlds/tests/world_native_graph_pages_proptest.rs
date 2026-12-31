//! Property-based tests for `id_worlds::world_native::graph_pages`.
//!
//! Exercises snapshot pinning invariants, multi-page partition and exact
//! wire-byte replay, tampered cursor rejection, item visibility revocation,
//! replay receipt/policy mismatches, and limit enforcement.

use anyhow::{Result, bail};
use id_core::portable_graph::cid;
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_pages::{Grant, Journal, Session, Snapshot};
use id_worlds::world_native::graph_reads::Limits;
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA256: &str =
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct PageGuest {
    object: String,
    query: String,
    limit: usize,
    cursor: Value,
    events: Vec<String>,
}

impl PageGuest {
    fn new(object: String, query: String, limit: usize) -> Self {
        Self {
            object,
            query,
            limit,
            cursor: Value::Null,
            events: Vec::new(),
        }
    }
}

impl WorldProgram for PageGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(
            json!({
                "requests": [{
                    "id": format!("p{}", self.events.len()),
                    "cap": "graph.get",
                    "args": {
                        "ref": self.object,
                        "query": self.query,
                        "limit": self.limit,
                        "cursor": self.cursor
                    }
                }]
            })
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            bail!("unexpected non-system event");
        };
        let value: Value = serde_json::from_str(event)?;
        self.cursor = value["value"]["cursor"].clone();
        self.events.push(event.clone());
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

fn make_query(kind: u8, suffix: &str) -> String {
    match kind % 3 {
        0 => format!("links:{}", cid(suffix.as_bytes())),
        1 => format!("names:{suffix}"),
        _ => format!("search:{suffix}"),
    }
}

fn make_items(count: usize) -> Vec<String> {
    (0..count)
        .map(|i| cid(&i.to_le_bytes()))
        .collect()
}

fn run_all_pages(
    grant: &Grant<'_>,
    query: &str,
    limit: usize,
    replay: Option<(&Journal, &str)>,
) -> Result<(Vec<String>, Journal)> {
    let mut guest = PageGuest::new(grant.object.to_owned(), query.to_owned(), limit);
    let mut session = Session::open(grant, replay)?;
    loop {
        session.answer(&mut guest)?;
        if guest.cursor.is_null() {
            break;
        }
    }
    Ok((guest.events, session.finish()?))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_snapshot_pin_invariants(
        kind in 0u8..3u8,
        suffix in "[a-zA-Z0-9/_-]{1,24}",
        count in 0usize..=24usize,
    ) {
        let query = make_query(kind, &suffix);
        let items = make_items(count);

        let Ok(snap_a) = Snapshot::pin(&query, items.clone(), count) else {
            prop_assert!(false, "valid Snapshot::pin should succeed");
            unreachable!();
        };
        let Ok(snap_b) = Snapshot::pin(&query, items.clone(), count.saturating_add(4)) else {
            prop_assert!(false, "valid Snapshot::pin with larger max_rows should succeed");
            unreachable!();
        };
        prop_assert_eq!(snap_a.reference(), snap_b.reference());

        if count > 0 {
            prop_assert!(Snapshot::pin(&query, items.clone(), count.saturating_sub(1)).is_err());
            let mut dup_items = items;
            dup_items.push(dup_items[0].clone());
            prop_assert!(Snapshot::pin(&query, dup_items, count.saturating_add(2)).is_err());
        }

        let ctrl_query = format!("search:bad\x07{suffix}");
        prop_assert!(Snapshot::pin(&ctrl_query, Vec::new(), 4).is_err());
    }

    #[test]
    fn prop_pages_partition_and_replay_exact(
        kind in 0u8..3u8,
        suffix in "[a-zA-Z0-9_-]{1,16}",
        count in 0usize..=48usize,
        limit in 1usize..=16usize,
    ) {
        let query = make_query(kind, &suffix);
        let items = make_items(count);
        let Ok(snapshot) = Snapshot::pin(&query, items.clone(), count) else {
            prop_assert!(false, "Snapshot::pin failed");
            unreachable!();
        };
        let visible = |_: &str| true;
        let grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            visible: &visible,
            max_page: 20,
            limits: default_limits(),
        };

        let Ok((events, journal)) = run_all_pages(&grant, &query, limit, None) else {
            prop_assert!(false, "live paging failed");
            unreachable!();
        };

        let mut collected = Vec::new();
        for row in &events {
            let Ok(parsed) = serde_json::from_str::<Value>(row) else {
                prop_assert!(false, "page event was not valid JSON");
                unreachable!();
            };
            prop_assert_eq!(parsed["ok"].as_bool(), Some(true));
            let Some(arr) = parsed["value"]["items"].as_array() else {
                prop_assert!(false, "missing value.items array");
                unreachable!();
            };
            prop_assert!(arr.len() <= limit);
            for item in arr {
                if let Some(s) = item.as_str() {
                    collected.push(s.to_owned());
                }
            }
        }
        prop_assert_eq!(collected, items);
        prop_assert!(journal.bandwidth > 0);
        prop_assert_eq!(journal.output, journal.bandwidth);

        let Ok(receipt) = journal.reference() else {
            prop_assert!(false, "journal.reference failed");
            unreachable!();
        };
        let Ok((replay_events, replay_journal)) =
            run_all_pages(&grant, &query, limit, Some((&journal, &receipt)))
        else {
            prop_assert!(false, "replay paging failed");
            unreachable!();
        };
        prop_assert_eq!(replay_events, events);
        prop_assert_eq!(replay_journal.reference().ok(), Some(receipt));
        prop_assert_eq!(replay_journal.bandwidth, 0);
    }

    #[test]
    fn prop_pages_reject_tampered_cursor(
        count in 3usize..=32usize,
        raw_limit in 1usize..=8usize,
        tamper_context in any::<bool>(),
    ) {
        let limit = raw_limit.min(count.saturating_sub(1)).max(1);
        let query = "search:cursor-check";
        let items = make_items(count);
        let Ok(snapshot) = Snapshot::pin(query, items, count) else {
            prop_assert!(false, "Snapshot::pin failed");
            unreachable!();
        };
        let visible = |_: &str| true;
        let grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            visible: &visible,
            max_page: 20,
            limits: default_limits(),
        };

        let mut first = PageGuest::new(snapshot.reference().to_owned(), query.to_owned(), limit);
        let Ok(mut session) = Session::open(&grant, None) else {
            prop_assert!(false, "Session::open failed");
            unreachable!();
        };
        prop_assert!(session.answer(&mut first).is_ok());
        prop_assert!(!first.cursor.is_null());

        let mut tampered = PageGuest::new(snapshot.reference().to_owned(), query.to_owned(), limit);
        tampered.cursor = first.cursor;
        if tamper_context {
            tampered.cursor["context"] = json!(cid(b"forged-context"));
        } else {
            tampered.cursor["position"] = json!(count.saturating_add(limit).to_string());
        }
        prop_assert!(session.answer(&mut tampered).is_err());
        prop_assert!(tampered.events.is_empty());
        prop_assert!(session.finish().is_err());
    }

    #[test]
    fn prop_pages_reject_hidden_item_live_and_replay(
        count in 1usize..=20usize,
        hidden_raw in 0usize..20usize,
        limit in 1usize..=8usize,
    ) {
        let hidden_idx = hidden_raw % count;
        let query = "names:visibility/";
        let items = make_items(count);
        let hidden_id = items[hidden_idx].clone();
        let Ok(snapshot) = Snapshot::pin(query, items, count) else {
            prop_assert!(false, "Snapshot::pin failed");
            unreachable!();
        };

        let allow_all = |_: &str| true;
        let open_grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            visible: &allow_all,
            max_page: 20,
            limits: default_limits(),
        };
        let Ok((_, journal)) = run_all_pages(&open_grant, query, limit, None) else {
            prop_assert!(false, "baseline paging failed");
            unreachable!();
        };
        let Ok(receipt) = journal.reference() else {
            prop_assert!(false, "journal.reference failed");
            unreachable!();
        };

        let filter = |id: &str| id != hidden_id.as_str();
        let filtered_grant = Grant {
            visible: &filter,
            ..open_grant
        };
        prop_assert!(run_all_pages(&filtered_grant, query, limit, None).is_err());
        prop_assert!(
            run_all_pages(&filtered_grant, query, limit, Some((&journal, &receipt))).is_err()
        );
    }

    #[test]
    fn prop_pages_reject_receipt_or_policy_mismatch(
        count in 1usize..=16usize,
        limit in 1usize..=8usize,
    ) {
        let query = "search:replay-guard";
        let items = make_items(count);
        let Ok(snapshot) = Snapshot::pin(query, items, count) else {
            prop_assert!(false, "Snapshot::pin failed");
            unreachable!();
        };
        let visible = |_: &str| true;
        let grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "policy-one",
            visible: &visible,
            max_page: 20,
            limits: default_limits(),
        };
        let Ok((_, journal)) = run_all_pages(&grant, query, limit, None) else {
            prop_assert!(false, "baseline paging failed");
            unreachable!();
        };
        let Ok(receipt) = journal.reference() else {
            prop_assert!(false, "journal.reference failed");
            unreachable!();
        };

        let wrong_receipt = cid(b"wrong-receipt");
        prop_assert!(Session::open(&grant, Some((&journal, &wrong_receipt))).is_err());

        let alt_grant = Grant {
            policy: "policy-two",
            ..grant
        };
        prop_assert!(
            run_all_pages(&alt_grant, query, limit, Some((&journal, &receipt))).is_err()
        );
    }

    #[test]
    fn prop_pages_reject_invalid_limits_or_oversize_request(
        count in 2usize..=16usize,
    ) {
        let query = "search:limits";
        let items = make_items(count);
        let Ok(snapshot) = Snapshot::pin(query, items, count) else {
            prop_assert!(false, "Snapshot::pin failed");
            unreachable!();
        };
        let visible = |_: &str| true;
        let base_grant = Grant {
            snapshot: &snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            visible: &visible,
            max_page: 4,
            limits: default_limits(),
        };

        let zero_page_grant = Grant {
            max_page: 0,
            ..base_grant
        };
        prop_assert!(Session::open(&zero_page_grant, None).is_err());

        let zero_effects_grant = Grant {
            limits: Limits {
                effects: 0,
                ..default_limits()
            },
            ..base_grant
        };
        prop_assert!(Session::open(&zero_effects_grant, None).is_err());

        let tiny_inflight_grant = Grant {
            limits: Limits {
                in_flight: 1024,
                ..default_limits()
            },
            ..base_grant
        };
        prop_assert!(Session::open(&tiny_inflight_grant, None).is_err());

        prop_assert!(run_all_pages(&base_grant, query, 5, None).is_err());
    }
}

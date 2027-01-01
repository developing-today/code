#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based audit tests for `id_sync::announcement_relay`.
//!
//! Run 187 (`Gemini`, `2026-12-29T23:23:58Z`, seed `64333f0f4a1ba727`).
//! Refs #10706.

use std::collections::HashMap;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{PkarrItem, Publisher};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

#[derive(Default)]
struct MockRelays {
    stored: HashMap<String, (u64, Vec<u8>)>,
    down: Vec<String>,
    refusing: Vec<String>,
}

impl BridgeHttp for MockRelays {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map(|(prefix, _)| prefix.to_owned())
            .unwrap_or_default();
        if self.down.contains(&base) {
            bail!("connection refused");
        }
        let respond = |status: u16, body: Vec<u8>| HttpResponse {
            status,
            headers: Vec::new(),
            body,
        };
        if self.refusing.contains(&base) {
            return Ok(respond(503, b"service unavailable".to_vec()));
        }
        match request.method.as_str() {
            "PUT" => {
                let item = PkarrItem::from_relay_payload(&request.body)?;
                if let Some((stored_ts, _)) = self.stored.get(&request.url) {
                    if *stored_ts >= item.timestamp_us {
                        return Ok(respond(409, b"stale".to_vec()));
                    }
                }
                self.stored
                    .insert(request.url, (item.timestamp_us, request.body));
                Ok(respond(204, Vec::new()))
            }
            "GET" => Ok(match self.stored.get(&request.url) {
                Some((_, body)) => respond(200, body.clone()),
                None => respond(404, b"not found".to_vec()),
            }),
            other => bail!("unexpected method {other}"),
        }
    }
}

fn world_fields(key_byte: u8) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&[key_byte; 32]);
    let fields = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "relay-audit".to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: SigningKey::from_bytes(&[key_byte.wrapping_add(1); 32])
                .verifying_key()
                .to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Unlisted,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    };
    (key, fields)
}

fn outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16).prop_map(|status| SinkOutcome::Refused {
            status,
            message: "err".to_owned(),
        }),
        Just(SinkOutcome::Unreachable {
            error: "down".to_owned(),
        }),
    ]
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_and_deduplicates_hosts(
        use_https in any::<bool>(),
        host in r"[a-z][a-z0-9-]{1,10}\.[a-z]{2,5}",
        path in "[a-z0-9_-]{1,8}",
        slashes in 0usize..=4usize,
    ) {
        let scheme = if use_https { "https" } else { "http" };
        let trailing = "/".repeat(slashes);
        let url = format!("{scheme}://{host}/{path}{trailing}");
        let expected = format!("{scheme}://{host}/{path}");

        let sinks = RelaySinks::new([url.clone()]).unwrap();
        prop_assert_eq!(sinks.bases(), &[expected]);

        // Case-insensitive authority duplicate must be rejected.
        let upper_dup = format!("{scheme}://{}/{path}", host.to_ascii_uppercase());
        prop_assert!(RelaySinks::new([url, upper_dup]).is_err());

        // Malformed URLs with query, fragment, userinfo, or dot-segments must be rejected.
        // (URLs bound first: prop_assert! stringifies its condition into a
        // format string, so format! placeholders cannot live inside it.)
        let query_url = format!("{scheme}://{host}/{path}?q=1");
        let fragment_url = format!("{scheme}://{host}/{path}#frag");
        let userinfo_url = format!("{scheme}://user@{host}/{path}");
        let dot_segment_url = format!("{scheme}://{host}/../{path}");
        let ftp_url = format!("ftp://{host}/{path}");
        prop_assert!(RelaySinks::new([query_url]).is_err());
        prop_assert!(RelaySinks::new([fragment_url]).is_err());
        prop_assert!(RelaySinks::new([userinfo_url]).is_err());
        prop_assert!(RelaySinks::new([dot_segment_url]).is_err());
        prop_assert!(RelaySinks::new([ftp_url]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_truth_table(
        outcomes in prop::collection::vec(outcome_strategy(), 0..=8),
    ) {
        let expected_succeeded = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expected_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn publish_and_fetch_selects_newest_across_mixed_relays(
        key_byte in 1u8..=50u8,
        base_sec in 1_700_000_000u64..1_800_000_000u64,
        delta_sec in 1u64..300u64,
        reverse_order in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let (key, fields) = world_fields(key_byte);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3_600).unwrap();

        let ts_old_us = base_sec * 1_000_000;
        let ts_new_us = (base_sec + delta_sec) * 1_000_000;
        let item_old = publisher.publish(&fields, ts_old_us).unwrap();
        let item_new = publisher.publish(&fields, ts_new_us).unwrap();

        let mut relays = MockRelays {
            down: vec!["https://down.example".to_owned()],
            refusing: vec!["https://refuse.example".to_owned()],
            ..MockRelays::default()
        };

        let sink_old = RelaySinks::new(["https://old.example"]).unwrap();
        let sink_new = RelaySinks::new(["https://new.example"]).unwrap();
        let rep_old = rt.block_on(sink_old.publish(&mut relays, &world_key, &item_old));
        let rep_new = rt.block_on(sink_new.publish(&mut relays, &world_key, &item_new));
        prop_assert!(rep_old.succeeded());
        prop_assert!(rep_new.succeeded());

        // Re-publishing an older item to the newer relay triggers 409 Stale -> contested.
        let rep_stale = rt.block_on(sink_new.publish(&mut relays, &world_key, &item_old));
        prop_assert!(!rep_stale.succeeded());
        prop_assert!(rep_stale.contested());

        let mut urls = vec![
            "https://down.example",
            "https://refuse.example",
            "https://old.example",
            "https://new.example",
        ];
        if reverse_order {
            urls.reverse();
        }
        let all_sinks = RelaySinks::new(urls).unwrap();
        let fetched = rt
            .block_on(all_sinks.fetch(&mut relays, &world_key, base_sec + delta_sec + 10))
            .unwrap();
        prop_assert_eq!(fetched.announcement.seq, item_new.timestamp_us);

        // Empty sink list publishes nowhere and fails fetch.
        let empty = RelaySinks::new(Vec::<String>::new()).unwrap();
        let empty_rep = rt.block_on(empty.publish(&mut relays, &world_key, &item_new));
        prop_assert!(!empty_rep.succeeded());
        prop_assert!(!empty_rep.contested());
        prop_assert!(
            rt.block_on(empty.fetch(&mut relays, &world_key, base_sec + delta_sec + 10))
                .is_err()
        );
    }
}

//! Property-based audit suite for `id_sync::announcement_relay` (Run 72, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};
use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{PkarrItem, Publisher, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[derive(Default)]
struct ScriptedRelays {
    put_status: HashMap<String, Option<u16>>,
    get_body: HashMap<String, Option<(u16, Vec<u8>)>>,
}

impl BridgeHttp for ScriptedRelays {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(b, _)| b)
            .to_owned();
        match request.method.as_str() {
            "PUT" => match self.put_status.get(&base).copied().flatten() {
                Some(status) => Ok(HttpResponse {
                    status,
                    headers: Vec::new(),
                    body: Vec::new(),
                }),
                None => bail!("unreachable"),
            },
            "GET" => match self.get_body.get(&base).cloned().flatten() {
                Some((status, body)) => Ok(HttpResponse {
                    status,
                    headers: Vec::new(),
                    body,
                }),
                None => bail!("unreachable"),
            },
            other => bail!("unexpected method {other}"),
        }
    }
}

fn host_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}\\.example"
}

fn world_announcement(seed: [u8; 32]) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&seed);
    let fields = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: [5u8; 32],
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

proptest! {
    /// `RelaySinks::new` strips arbitrary trailing slashes, preserves order, and rejects
    /// duplicates (even with differing slash counts), non-http(s) schemes, queries,
    /// fragments, whitespace, and empty hosts.
    #[test]
    fn relay_sinks_new_normalizes_and_validates_urls(
        hosts in prop::collection::vec(host_strategy(), 1..=6),
        use_http in prop::collection::vec(any::<bool>(), 6..=6),
        slashes in prop::collection::vec(0_usize..=4_usize, 6..=6),
    ) {
        let mut unique_hosts = Vec::new();
        let mut seen = BTreeSet::new();
        for h in hosts {
            if seen.insert(h.clone()) {
                unique_hosts.push(h);
            }
        }

        let mut raw = Vec::new();
        let mut expected = Vec::new();
        for (i, h) in unique_hosts.iter().enumerate() {
            let scheme = if use_http[i] { "http://" } else { "https://" };
            let canonical = format!("{scheme}{h}/pkarr");
            let suffix = "/".repeat(slashes[i]);
            raw.push(format!("{canonical}{suffix}"));
            expected.push(canonical);
        }

        let sinks = RelaySinks::new(raw.clone()).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Duplicate after trailing-slash normalization is rejected.
        let mut with_dup = raw;
        with_dup.push(format!("{}/", expected[0]));
        prop_assert!(RelaySinks::new(with_dup).is_err());

        // Invalid schemes, empty hosts, queries, fragments, and whitespace are rejected.
        let bad_sink_1 = format!("ftp://{}/pkarr", unique_hosts[0]);
        prop_assert!(RelaySinks::new([bad_sink_1]).is_err());
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///path"]).is_err());
        let bad_sink_2 = format!("{}?k=1", expected[0]);
        prop_assert!(RelaySinks::new([bad_sink_2]).is_err());
        let bad_sink_3 = format!("{}#frag", expected[0]);
        prop_assert!(RelaySinks::new([bad_sink_3]).is_err());
        let bad_sink_4 = format!("{} extra", expected[0]);
        prop_assert!(RelaySinks::new([bad_sink_4]).is_err());
    }

    /// `PublishReport::succeeded()` and `contested()` match exact `SinkOutcome` classifications
    /// across arbitrary sequences of 2xx, 409, other HTTP statuses, and transport errors.
    #[test]
    fn publish_report_classifies_outcomes_in_order(
        seed in any::<[u8; 32]>(),
        statuses in prop::collection::vec(
            prop_oneof![
                Just(None),
                (200_u16..=299_u16).prop_map(Some),
                Just(Some(409_u16)),
                Just(Some(500_u16)),
                Just(Some(503_u16)),
                Just(Some(404_u16)),
            ],
            0..=6
        ),
    ) {
        let (key, fields) = world_announcement(seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3_600).unwrap();
        let item: PkarrItem = publisher.publish(&fields, 1_763_500_000_000_000).unwrap();

        let mut bases = Vec::new();
        let mut http = ScriptedRelays::default();
        for (idx, st) in statuses.iter().enumerate() {
            let base = format!("https://r{idx}.example/pkarr");
            http.put_status.insert(base.clone(), *st);
            bases.push(base);
        }

        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let report: PublishReport = block_on(sinks.publish(&mut http, &world_key, &item));

        prop_assert_eq!(report.outcomes.len(), statuses.len());
        let any_2xx = statuses.iter().any(|s| matches!(s, Some(c) if (200..300).contains(c)));
        let any_409 = statuses.iter().any(|s| *s == Some(409));
        prop_assert_eq!(report.succeeded(), any_2xx);
        prop_assert_eq!(report.contested(), any_409);

        for ((base, outcome), expected_status) in report.outcomes.iter().zip(statuses.iter()) {
            prop_assert!(bases.contains(base));
            match expected_status {
                None => prop_assert!(matches!(outcome, SinkOutcome::Unreachable { .. }), "expected Unreachable"),
                Some(c) if (200..300).contains(c) => prop_assert_eq!(outcome, &SinkOutcome::Accepted),
                Some(409) => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                Some(c) => prop_assert!(matches!(outcome, SinkOutcome::Refused { status, .. } if status == c), "expected Refused with the status"),
            }
        }
    }

    /// `RelaySinks::fetch` selects the highest valid `seq` across relays while skipping
    /// unreachable, non-200, and corrupted payloads.
    #[test]
    fn fetch_selects_highest_valid_seq_and_skips_corrupt_relays(
        seed in any::<[u8; 32]>(),
        delta_us in 1_u64..=10_000_000_u64,
    ) {
        let now_s = 1_763_500_000_u64;
        let now_us = now_s * 1_000_000;
        let (key, fields) = world_announcement(seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3_600).unwrap();
        let older = publisher.publish(&fields, now_us).unwrap();
        let newer = publisher.publish(&fields, now_us + delta_us).unwrap();

        let mut corrupt = newer.to_relay_payload();
        let last_idx = corrupt.len() - 1;
        corrupt[last_idx] ^= 0xff;

        let bases = [
            "https://down.example/pkarr",
            "https://older.example/pkarr",
            "https://corrupt.example/pkarr",
            "https://newer.example/pkarr",
            "https://missing.example/pkarr",
        ];
        let mut http = ScriptedRelays::default();
        http.get_body.insert(bases[0].to_owned(), None);
        http.get_body.insert(bases[1].to_owned(), Some((200, older.to_relay_payload())));
        http.get_body.insert(bases[2].to_owned(), Some((200, corrupt)));
        http.get_body.insert(bases[3].to_owned(), Some((200, newer.to_relay_payload())));
        http.get_body.insert(bases[4].to_owned(), Some((404, b"not found".to_vec())));

        let sinks = RelaySinks::new(bases).unwrap();
        let fetched = block_on(sinks.fetch(&mut http, &world_key, now_s + 60)).unwrap();
        prop_assert_eq!(fetched.announcement.seq, newer.timestamp_us);
        prop_assert_eq!(z32_encode(&world_key).len(), 52);

        // Empty sink list fails fetch cleanly.
        let empty = RelaySinks::new(Vec::<String>::new()).unwrap();
        prop_assert!(block_on(empty.fetch(&mut http, &world_key, now_s)).is_err());
    }
}

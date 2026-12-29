//! Cross-module property-based tests for `fanout_answer`, `protocol::ranked`,
//! and `announcement_relay` (Run 20261224-112631, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400_u16..599_u16, "[a-z ]{0,16}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z ]{1,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

struct ScriptedRelayHttp {
    responses: HashMap<String, Result<HttpResponse, String>>,
    seen_methods: Vec<String>,
}

impl ScriptedRelayHttp {
    fn new() -> Self {
        Self {
            responses: HashMap::new(),
            seen_methods: Vec::new(),
        }
    }
}

impl BridgeHttp for ScriptedRelayHttp {
    fn request(
        &mut self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        self.seen_methods.push(request.method);
        let outcome = self.responses.get(&request.url).cloned();
        async move {
            match outcome {
                Some(Ok(resp)) => Ok(resp),
                Some(Err(msg)) => bail!("{msg}"),
                None => Ok(HttpResponse {
                    status: 404,
                    headers: Vec::new(),
                    body: Vec::new(),
                }),
            }
        }
    }
}

fn make_announcement(key: &SigningKey, name: &str) -> Announcement {
    let node = SigningKey::from_bytes(&[9; 32]);
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest relay world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn hop_status_predicates_form_exact_partition(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let count = flags.into_iter().filter(|flag| *flag).count();
        prop_assert_eq!(count, 1);

        let json = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn fanout_collector_enforces_deadline_and_completeness_invariants(
        local_items in prop::collection::vec(0_u32..50, 0..4),
        deadline in 10_u64..10_000,
        outcomes in prop::collection::vec(
            (any::<bool>(), 0_u64..20_000, prop::collection::vec(0_u32..50, 0..3), arb_non_answer_status()),
            0..8,
        ),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local_items.clone(), 5, deadline);
        for idx in 0..outcomes.len() {
            let peer = format!("peer-{idx}");
            collector.plan(&peer, vec!["local".to_owned(), peer.clone()]).unwrap();
            prop_assert_eq!(
                collector.plan(&peer, vec![]),
                Err(FanoutError::DuplicatePeer(peer)),
            );
        }

        let mut expected_unanswered = Vec::new();
        let mut expected_results = local_items;

        for (idx, (send_answer, at, items, non_ans)) in outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            if *send_answer {
                collector
                    .record_answer(&peer, items.clone(), format!("sig-{idx}"), None, *at)
                    .unwrap();
                if *at >= deadline {
                    expected_unanswered.push(peer.clone());
                } else {
                    expected_results.extend(items.iter().copied());
                }
            } else {
                prop_assert_eq!(
                    collector.record_status(&peer, HopStatus::Answered, *at),
                    Err(FanoutError::StatusNeedsResponse(HopStatus::Answered)),
                );
                collector.record_status(&peer, *non_ans, *at).unwrap();
                if non_ans.leaves_partial() {
                    expected_unanswered.push(peer.clone());
                }
            }
            prop_assert_eq!(
                collector.record_status(&peer, HopStatus::Unavailable, *at),
                Err(FanoutError::AlreadyRecorded(peer)),
            );
        }

        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &expected_results);
        prop_assert_eq!(&answer.unanswered_peers, &expected_unanswered);

        if outcomes.is_empty() {
            prop_assert_eq!(answer.completeness, None);
            prop_assert!(answer.provenance.is_empty());
            let json = serde_json::to_string(&answer).unwrap();
            prop_assert!(!json.contains("completeness"));
            prop_assert!(!json.contains("provenance"));
            prop_assert!(!json.contains("unanswered_peers"));
        } else {
            let expected_comp = if expected_unanswered.is_empty() {
                Completeness::Complete
            } else {
                Completeness::Partial
            };
            prop_assert_eq!(answer.completeness, Some(expected_comp));
            prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);
            for (hop, entry) in answer.provenance.iter().enumerate() {
                prop_assert_eq!(entry.hop_index as usize, hop);
            }
        }

        let roundtrip: FanoutAnswer<u32> =
            serde_json::from_str(&serde_json::to_string(&answer).unwrap()).unwrap();
        prop_assert_eq!(roundtrip, answer);
    }

    #[test]
    fn ranked_find_window_bounds_and_json_roundtrip(
        rows in 0_u32..=(MAX_FIND_ROWS + 64),
        kind in 0_u8..3,
        prefer_name in any::<bool>(),
    ) {
        let window = match kind {
            0 => FindWindow::Count,
            1 => FindWindow::First(rows),
            _ => FindWindow::Last(rows),
        };
        let encoded = serde_json::to_string(&window).unwrap();
        let decoded: FindWindow = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, window);

        let res = RankedFind::new("alpha", prefer_name, Some(window), &[]);
        if window.rows() > MAX_FIND_ROWS {
            prop_assert!(res.is_err());
        } else {
            let mut finder = res.unwrap();
            finder
                .push(TagInfo {
                    name: "alpha-1".into(),
                    format: BlobFormat::Raw,
                    hash: Hash::from_bytes([1; 32]),
                })
                .unwrap();
            let (total, out) = finder.finish();
            prop_assert_eq!(total, 1);
            prop_assert!(out.len() <= window.rows() as usize);
        }
    }

    #[test]
    fn relay_sinks_validates_urls_and_normalizes_trailing_slashes(
        hosts in prop::collection::hash_set(r"[a-z]{3,8}\.example", 0..5),
        slashes in prop::collection::vec(0_usize..4, 5),
        https_flags in prop::collection::vec(any::<bool>(), 5),
    ) {
        let inputs: Vec<String> = hosts
            .iter()
            .enumerate()
            .map(|(i, host)| {
                let scheme = if https_flags[i] { "https" } else { "http" };
                format!("{scheme}://{host}/pkarr{}", "/".repeat(slashes[i]))
            })
            .collect();
        let sinks = RelaySinks::new(inputs.clone()).unwrap();
        prop_assert_eq!(sinks.bases().len(), inputs.len());
        for base in sinks.bases() {
            prop_assert!(!base.ends_with('/'));
        }
        if let Some(first) = inputs.first() {
            let dup = vec![first.clone(), format!("{first}/")];
            prop_assert!(RelaySinks::new(dup).is_err());
        }
        prop_assert!(RelaySinks::new(["ftp://bad.example/pkarr"]).is_err());
        prop_assert!(RelaySinks::new(["https://bad.example/pkarr?q=1"]).is_err());
        prop_assert!(RelaySinks::new(["https://bad.example/pkarr#frag"]).is_err());
        prop_assert!(RelaySinks::new(["https:///no-host"]).is_err());
    }

    #[test]
    fn publish_report_predicates_match_outcomes(
        outcomes in prop::collection::vec(arb_sink_outcome(), 0..8),
    ) {
        let expected_succeeded = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expected_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example/pkarr"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn relay_sinks_fetch_selects_highest_valid_seq(
        key_seed in any::<[u8; 32]>(),
        first_ts in 1_763_500_000_u64..1_763_500_500_u64,
        delta in 1_u64..50_u64,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let key = SigningKey::from_bytes(&key_seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let ann = make_announcement(&key, "harbor");
        let item1 = publisher.publish(&ann, first_ts * 1_000_000).unwrap();
        let item2 = publisher.publish(&ann, (first_ts + delta) * 1_000_000).unwrap();

        let sinks = RelaySinks::new([
            "https://r1.example/pkarr",
            "https://r2.example/pkarr",
            "https://r3.example/pkarr",
        ])
        .unwrap();
        let z32 = id_sync::announcement_pkarr::z32_encode(&world_key);
        let mut http = ScriptedRelayHttp::new();
        http.responses.insert(
            format!("https://r1.example/pkarr/{z32}"),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: item1.to_relay_payload(),
            }),
        );
        http.responses.insert(
            format!("https://r2.example/pkarr/{z32}"),
            Err("simulated timeout".to_owned()),
        );
        http.responses.insert(
            format!("https://r3.example/pkarr/{z32}"),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: item2.to_relay_payload(),
            }),
        );

        let fetched = rt
            .block_on(sinks.fetch(&mut http, &world_key, first_ts + delta + 10))
            .unwrap();
        prop_assert_eq!(fetched.announcement.seq, (first_ts + delta) * 1_000_000);
        prop_assert_eq!(http.seen_methods.len(), 3);
    }
}

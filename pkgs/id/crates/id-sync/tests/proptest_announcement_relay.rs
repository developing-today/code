#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashMap;

use anyhow::anyhow;
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum ScriptedReply {
    Status(u16, Vec<u8>),
    Unreachable(String),
}

struct MockRelayHttp {
    replies: HashMap<String, ScriptedReply>,
}

impl BridgeHttp for MockRelayHttp {
    async fn request(&mut self, request: HttpRequest) -> anyhow::Result<HttpResponse> {
        let reply = self
            .replies
            .get(&request.url)
            .cloned()
            .unwrap_or(ScriptedReply::Status(404, b"not found".to_vec()));
        match reply {
            ScriptedReply::Status(status, body) => Ok(HttpResponse {
                status,
                headers: Vec::new(),
                body,
            }),
            ScriptedReply::Unreachable(msg) => Err(anyhow!("{msg}")),
        }
    }
}

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, "[a-z ]{0,16}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z ]{1,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

fn sample_announcement(world_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id,
        name: "Relay Test".to_owned(),
        description: "In-memory relay proptest".to_owned(),
        subject: Subject::Program {
            content_hash: [0x42u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 0,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn relay_sinks_strips_trailing_slashes_and_rejects_duplicates(
        hosts in prop::collection::hash_set("[a-z0-9-]{1,12}", 0..=8),
        slashes in 0usize..=4,
    ) {
        let mut urls: Vec<String> = Vec::new();
        let mut expected: Vec<String> = Vec::new();
        let suffix = "/".repeat(slashes);
        for host in hosts {
            let base = format!("https://{host}.example.com/pkarr");
            urls.push(format!("{base}{suffix}"));
            expected.push(base);
        }

        let sinks = RelaySinks::new(urls.clone()).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Adding a duplicate (even with different trailing slash count) must fail.
        if let Some(first) = expected.first() {
            let mut dup = urls;
            dup.push(format!("{first}///"));
            prop_assert!(RelaySinks::new(dup).is_err());
        }
    }

    #[test]
    fn relay_sinks_rejects_non_http_query_fragment_or_whitespace(
        host in "[a-z]{1,10}",
        bad_suffix in prop_oneof![
            Just("?k=v"),
            Just("#frag"),
            Just(" extra"),
            Just("\tbad"),
        ],
    ) {
        prop_assert!(RelaySinks::new([format!("ftp://{host}.example.com")]).is_err(), "condition must hold");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.com{bad_suffix}")]).is_err(), "condition must hold");
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["http:///path"]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_predicates(
        outcomes in prop::collection::vec(arb_outcome(), 0..=16),
    ) {
        let expect_succeeded = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let expect_contested = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example.com"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), expect_succeeded);
        prop_assert_eq!(report.contested(), expect_contested);
    }

    #[test]
    fn publish_maps_http_status_classes_deterministically(
        seed in any::<[u8; 32]>(),
        status_a in 200u16..300u16,
        status_c in 500u16..510u16,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async move {
            let key = SigningKey::from_bytes(&seed);
            let world_key = key.verifying_key().to_bytes();
            let z32 = z32_encode(&world_key);
            let mut pub_sm = Publisher::new(key, 600).unwrap();
            let item = pub_sm.publish(&sample_announcement(world_key), 10_000_000_000).unwrap();

            let sinks = RelaySinks::new([
                "https://r1.example.com/pkarr",
                "https://r2.example.com/pkarr",
                "https://r3.example.com/pkarr",
                "https://r4.example.com/pkarr",
            ])
            .unwrap();

            let mut replies = HashMap::new();
            replies.insert(
                format!("https://r1.example.com/pkarr/{z32}"),
                ScriptedReply::Status(status_a, Vec::new()),
            );
            replies.insert(
                format!("https://r2.example.com/pkarr/{z32}"),
                ScriptedReply::Status(409, b"stale".to_vec()),
            );
            replies.insert(
                format!("https://r3.example.com/pkarr/{z32}"),
                ScriptedReply::Status(status_c, b"err".to_vec()),
            );
            replies.insert(
                format!("https://r4.example.com/pkarr/{z32}"),
                ScriptedReply::Unreachable("conn reset".to_owned()),
            );
            let mut http = MockRelayHttp { replies };

            let report = sinks.publish(&mut http, &world_key, &item).await;
            assert!(report.succeeded());
            assert!(report.contested());
            assert_eq!(report.outcomes.len(), 4);
            assert_eq!(report.outcomes[0].1, SinkOutcome::Accepted);
            assert_eq!(report.outcomes[1].1, SinkOutcome::Stale);
            assert_eq!(
                report.outcomes[2].1,
                SinkOutcome::Refused {
                    status: status_c,
                    message: "err".to_owned(),
                }
            );
            assert!(matches!(report.outcomes[3].1, SinkOutcome::Unreachable { .. }));
        });
    }

    #[test]
    fn fetch_picks_highest_seq_valid_announcement_ignoring_failures(
        seed in any::<[u8; 32]>(),
        t1_sec in 1_000_000u64..10_000_000,
        gap_sec in 1u64..100,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async move {
            let key = SigningKey::from_bytes(&seed);
            let world_key = key.verifying_key().to_bytes();
            let z32 = z32_encode(&world_key);
            let mut pub_sm = Publisher::new(key, 3_600).unwrap();
            let fields = sample_announcement(world_key);

            let older = pub_sm.publish(&fields, t1_sec * 1_000_000).unwrap();
            let newer = pub_sm.publish(&fields, (t1_sec + gap_sec) * 1_000_000).unwrap();

            let sinks = RelaySinks::new([
                "https://bad.example.com/pkarr",
                "https://old.example.com/pkarr",
                "https://new.example.com/pkarr",
                "https://down.example.com/pkarr",
            ])
            .unwrap();

            let mut replies = HashMap::new();
            replies.insert(
                format!("https://bad.example.com/pkarr/{z32}"),
                ScriptedReply::Status(200, b"corrupt-payload".to_vec()),
            );
            replies.insert(
                format!("https://old.example.com/pkarr/{z32}"),
                ScriptedReply::Status(200, older.to_relay_payload()),
            );
            replies.insert(
                format!("https://new.example.com/pkarr/{z32}"),
                ScriptedReply::Status(200, newer.to_relay_payload()),
            );
            replies.insert(
                format!("https://down.example.com/pkarr/{z32}"),
                ScriptedReply::Unreachable("timeout".to_owned()),
            );
            let mut http = MockRelayHttp { replies };

            let winner = sinks
                .fetch(&mut http, &world_key, t1_sec + gap_sec)
                .await
                .unwrap();
            assert_eq!(winner.announcement.seq, newer.timestamp_us);
        });
    }
}

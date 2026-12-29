//! Property-based tests for `id_sync::announcement_relay` URL validation,
//! publish-outcome classification, and multi-relay highest-seq arbitration.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{PkarrItem, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

#[derive(Clone, Debug)]
enum MockRelayReply {
    Status(u16, Vec<u8>),
    TransportErr,
}

#[derive(Default)]
struct ScriptedHttp {
    replies: HashMap<String, MockRelayReply>,
}

impl BridgeHttp for ScriptedHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(b, _)| b);
        match self.replies.get(base) {
            Some(MockRelayReply::Status(status, body)) => Ok(HttpResponse {
                status: *status,
                headers: Vec::new(),
                body: body.clone(),
            }),
            Some(MockRelayReply::TransportErr) | None => bail!("relay unreachable"),
        }
    }
}

fn signed_announcement(key: &SigningKey, seq: u64, now: u64) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: format!("world-{seq}"),
            description: String::new(),
            subject: Subject::Endpoint {
                node_id: [9; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: now.saturating_sub(30),
            expires_at: now.saturating_add(3_600),
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn outcome_from_u8(v: u8) -> SinkOutcome {
    match v % 4 {
        0 => SinkOutcome::Accepted,
        1 => SinkOutcome::Stale,
        2 => SinkOutcome::Refused {
            status: 503,
            message: "unavailable".to_owned(),
        },
        _ => SinkOutcome::Unreachable {
            error: "timeout".to_owned(),
        },
    }
}

proptest! {
    /// Normalization & ordering invariant: valid http/https bases drop trailing
    /// slashes, preserve order, and reject duplicates even across trailing-slash
    /// spelling differences.
    #[test]
    fn prop_relay_sinks_normalization_and_dedup(
        hosts in prop::collection::hash_set("[a-z][a-z0-9-]{1,12}", 1..=8),
        slashes in prop::collection::vec(0usize..=4, 1..=8),
        use_https in prop::collection::vec(any::<bool>(), 1..=8),
    ) {
        let host_list: Vec<String> = hosts.into_iter().collect();
        let mut raw = Vec::with_capacity(host_list.len());
        let mut expected = Vec::with_capacity(host_list.len());
        for (i, host) in host_list.iter().enumerate() {
            let scheme = if use_https[i % use_https.len()] { "https" } else { "http" };
            let canonical = format!("{scheme}://{host}.example/pkarr");
            let suffix = "/".repeat(slashes[i % slashes.len()]);
            raw.push(format!("{canonical}{suffix}"));
            expected.push(canonical);
        }

        let sinks = RelaySinks::new(raw.clone()).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Appending a duplicate of the first base with an extra slash must fail.
        let mut dup = raw;
        dup.push(format!("{}/", expected[0]));
        prop_assert!(RelaySinks::new(dup).is_err());
    }

    /// Error path: URLs with invalid schemes, queries, fragments, whitespace,
    /// or missing hosts are always rejected by `RelaySinks::new`.
    #[test]
    fn prop_relay_sinks_rejects_malformed_urls(
        host in "[a-z][a-z0-9]{1,10}",
        bad_kind in 0u8..5,
    ) {
        let bad = match bad_kind {
            0 => format!("ftp://{host}.example/pkarr"),
            1 => format!("https://{host}.example/pkarr?x=1"),
            2 => format!("https://{host}.example/pkarr#frag"),
            3 => format!("https://{host}.example/pk arr"),
            _ => "https:///pkarr".to_owned(),
        };
        prop_assert!(RelaySinks::new([bad]).is_err());
    }

    /// Report predicate invariant: `succeeded()` holds iff at least one outcome
    /// is `Accepted`, and `contested()` holds iff at least one is `Stale`.
    #[test]
    fn prop_publish_report_predicates(raw in prop::collection::vec(any::<u8>(), 0..=16)) {
        let outcomes: Vec<(String, SinkOutcome)> = raw
            .into_iter()
            .enumerate()
            .map(|(i, tag)| (format!("https://r{i}.example/pkarr"), outcome_from_u8(tag)))
            .collect();
        let expect_ok = outcomes.iter().any(|(_, o)| matches!(o, SinkOutcome::Accepted));
        let expect_contested = outcomes.iter().any(|(_, o)| matches!(o, SinkOutcome::Stale));
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expect_ok);
        prop_assert_eq!(report.contested(), expect_contested);
    }

    /// Sync arbitration invariant: across arbitrary relay orderings, faults,
    /// and valid payloads, `RelaySinks::fetch` always selects the highest `seq`.
    #[test]
    fn prop_fetch_selects_highest_valid_seq(
        seqs in prop::collection::vec(1u64..10_000, 1..=6),
        faults in prop::collection::vec(0u8..4, 1..=6),
        key_seed in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let world_key = key.verifying_key().to_bytes();

        let mut bases = Vec::with_capacity(seqs.len());
        let mut http = ScriptedHttp::default();
        let mut expected_max: Option<u64> = None;

        for (i, &seq) in seqs.iter().enumerate() {
            let base = format!("https://relay-{i}.example/pkarr");
            bases.push(base.clone());
            let fault = faults[i % faults.len()];
            match fault {
                0 | 1 => {
                    let signed = signed_announcement(&key, seq, NOW);
                    let item = PkarrItem::sign(&key, &signed).unwrap();
                    http.replies.insert(
                        base,
                        MockRelayReply::Status(200, item.to_relay_payload()),
                    );
                    expected_max = Some(expected_max.map_or(seq, |m| m.max(seq)));
                }
                2 => {
                    // Corrupted payload with HTTP 200 must be skipped, not crash.
                    http.replies.insert(
                        base,
                        MockRelayReply::Status(200, b"corrupt-payload".to_vec()),
                    );
                }
                _ => {
                    http.replies.insert(base, MockRelayReply::TransportErr);
                }
            }
        }

        let sinks = RelaySinks::new(bases).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let res = rt.block_on(sinks.fetch(&mut http, &world_key, NOW));
        match expected_max {
            Some(max_seq) => {
                let got = res.unwrap();
                prop_assert_eq!(got.announcement.seq, max_seq);
                prop_assert_eq!(got.announcement.world_id, world_key);
            }
            None => {
                prop_assert!(res.is_err());
            }
        }
    }

    /// Status mapping invariant: `publish` preserves relay order and maps HTTP
    /// 2xx -> Accepted, 409 -> Stale, other status -> Refused, error -> Unreachable.
    #[test]
    fn prop_publish_status_classification(
        codes in prop::collection::vec(prop::option::of(prop_oneof![
            200u16..300u16,
            Just(409u16),
            400u16..409u16,
            500u16..600u16,
        ]), 0..=8),
        key_seed in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let world_key = key.verifying_key().to_bytes();
        let signed = signed_announcement(&key, 1, NOW);
        let item = PkarrItem::sign(&key, &signed).unwrap();

        let mut bases = Vec::with_capacity(codes.len());
        let mut http = ScriptedHttp::default();
        for (i, code) in codes.iter().enumerate() {
            let base = format!("https://pub-{i}.example/pkarr");
            bases.push(base.clone());
            match code {
                Some(status) => {
                    http.replies.insert(base, MockRelayReply::Status(*status, b"resp".to_vec()));
                }
                None => {
                    http.replies.insert(base, MockRelayReply::TransportErr);
                }
            }
        }

        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let report = rt.block_on(sinks.publish(&mut http, &world_key, &item));
        prop_assert_eq!(report.outcomes.len(), bases.len());
        // Verify z32_encode sanity on the world_key as well.
        prop_assert_eq!(z32_encode(&world_key).len(), 52);

        for ((got_base, outcome), (want_base, code)) in
            report.outcomes.iter().zip(bases.iter().zip(codes.iter()))
        {
            prop_assert_eq!(got_base, want_base);
            match code {
                Some(s) if (200..300).contains(s) => prop_assert_eq!(outcome, &SinkOutcome::Accepted),
                Some(409) => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                Some(s) => prop_assert!(matches!(outcome, SinkOutcome::Refused { status, .. } if status == s), "expected Refused"),
                None => prop_assert!(matches!(outcome, SinkOutcome::Unreachable { .. }), "expected Unreachable"),
            }
        }
    }
}

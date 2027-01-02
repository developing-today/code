//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks` URL normalization/validation invariants and
//! `PublishReport` outcome classification (`succeeded` / `contested`).

use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};
use proptest::prelude::*;

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}".prop_map(|label| format!("{label}.example.test"))
}

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("http://"), Just("https://")]
}

fn arb_optional_path() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-z0-9_-]{1,10}".prop_map(|seg| format!("/{seg}")),
        ("[a-z0-9_-]{1,8}", "[a-z0-9_-]{1,8}").prop_map(|(a, b)| format!("/{a}/{b}")),
    ]
}

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (100u16..600u16, "[a-zA-Z0-9 _-]{0,24}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-zA-Z0-9 _:-]{0,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

#[test]
fn relay_sinks_accepts_empty_and_default_relay() {
    let empty = RelaySinks::new(Vec::<String>::new());
    assert!(empty.is_ok());
    if let Ok(sinks) = empty {
        assert!(sinks.bases().is_empty());
    }

    let default_only = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(default_only.is_ok());
    if let Ok(sinks) = default_only {
        assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    }
}

#[test]
fn publish_report_empty_is_neither_succeeded_nor_contested() {
    let report = PublishReport {
        outcomes: Vec::new(),
    };
    assert!(!report.succeeded());
    assert!(!report.contested());
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_preserves_order(
        entries in prop::collection::vec(
            (arb_scheme(), arb_host(), arb_optional_path(), 0usize..=4usize),
            1..=6,
        )
    ) {
        let mut raw_urls = Vec::with_capacity(entries.len());
        let mut expected = Vec::with_capacity(entries.len());
        let mut seen = std::collections::HashSet::new();

        for (scheme, host, path, slashes) in entries {
            let normalized = format!("{scheme}{host}{path}");
            if seen.insert(normalized.clone()) {
                let suffix = "/".repeat(slashes);
                raw_urls.push(format!("{normalized}{suffix}"));
                expected.push(normalized);
            }
        }

        let built = RelaySinks::new(raw_urls);
        prop_assert!(built.is_ok());
        if let Ok(sinks) = built {
            prop_assert_eq!(sinks.bases(), expected.as_slice());
            for base in sinks.bases() {
                prop_assert!(!base.ends_with('/'));
            }
        }
    }

    #[test]
    fn relay_sinks_rejects_duplicates_after_slash_trimming(
        scheme in arb_scheme(),
        host in arb_host(),
        path in arb_optional_path(),
        slashes_a in 0usize..=4usize,
        slashes_b in 0usize..=4usize,
    ) {
        let base = format!("{scheme}{host}{path}");
        let url_a = format!("{base}{}", "/".repeat(slashes_a));
        let url_b = format!("{base}{}", "/".repeat(slashes_b));
        prop_assert!(RelaySinks::new([url_a, url_b]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_query_fragment_whitespace_and_bad_schemes(
        scheme in arb_scheme(),
        host in arb_host(),
        path in arb_optional_path(),
        bad_kind in 0u8..=6u8,
    ) {
        let candidate = match bad_kind {
            0 => format!("{scheme}{host}{path}?k=v"),
            1 => format!("{scheme}{host}{path}#frag"),
            2 => format!(" {scheme}{host}{path}"),
            3 => format!("{scheme}{host}{path} "),
            4 => format!("ftp://{host}{path}"),
            5 => format!("ws://{host}{path}"),
            _ => format!("{scheme}/"),
        };
        prop_assert!(RelaySinks::new([candidate]).is_err());
    }

    #[test]
    fn publish_report_flags_match_outcomes(
        outcomes in prop::collection::vec(("[a-z0-9.:/-]{1,20}", arb_outcome()), 0..=10)
    ) {
        let expect_succeeded = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Accepted));
        let expect_contested = outcomes
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Stale));

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expect_succeeded);
        prop_assert_eq!(report.contested(), expect_contested);
    }
}

// ---- Divergent union (r47): `id-sync-audit-20261223-151511-announcement-relay-proptest-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Helpers renamed div_* (arb_outcome collided with main's); scripted BridgeHttp publish/fetch tests added.

use std::collections::HashMap;
use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};

#[derive(Debug, Clone)]
enum ScriptedReply {
    Status(u16, Vec<u8>),
    Error(String),
}

#[derive(Debug, Default)]
struct ScriptedHttp {
    replies: HashMap<String, ScriptedReply>,
    requests: Vec<HttpRequest>,
}

impl BridgeHttp for ScriptedHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or_else(|| request.url.clone(), |(b, _)| b.to_owned());
        self.requests.push(request);
        match self.replies.get(&base) {
            Some(ScriptedReply::Status(status, body)) => Ok(HttpResponse {
                status: *status,
                headers: Vec::new(),
                body: body.clone(),
            }),
            Some(ScriptedReply::Error(msg)) => bail!("{msg}"),
            None => Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            }),
        }
    }
}

fn div_block_on<F: Future>(future: F) -> Option<F::Output> {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .ok()
        .map(|rt| rt.block_on(future))
}

fn div_arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..=599u16)
            .prop_filter("non-409", |s| *s != 409)
            .prop_map(|status| {
                SinkOutcome::Refused {
                    status,
                    message: String::from("err"),
                }
            }),
        Just(SinkOutcome::Unreachable {
            error: String::from("down"),
        }),
    ]
}

fn div_make_fields(world_sk: &SigningKey, node_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Unlisted,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn prop_relay_sinks_accepts_valid_http_https_and_strips_trailing_slashes(
        host1 in "[a-z][a-z0-9-]{1,12}",
        host2 in "[a-z][a-z0-9-]{1,12}",
        slashes1 in 0usize..=4usize,
        slashes2 in 0usize..=4usize,
    ) {
        prop_assume!(host1 != host2);
        let u1_clean = format!("https://{host1}.example/pkarr");
        let u2_clean = format!("http://{host2}.example");
        let u1 = format!("{u1_clean}{}", "/".repeat(slashes1));
        let u2 = format!("{u2_clean}{}", "/".repeat(slashes2));

        let sinks = RelaySinks::new([
            DEVELOPING_TODAY_RELAY.to_owned(),
            u1,
            u2,
        ]);
        prop_assert!(sinks.is_ok());
        if let Ok(s) = sinks {
            prop_assert_eq!(
                s.bases(),
                &[DEVELOPING_TODAY_RELAY.to_owned(), u1_clean, u2_clean]
            );
        }
    }

    #[test]
    fn prop_relay_sinks_rejects_invalid_urls_and_duplicates(
        host in "[a-z][a-z0-9-]{1,12}",
        slashes in 1usize..=3usize,
    ) {
        let base = format!("https://{host}.example");
        let with_slashes = format!("{base}{}", "/".repeat(slashes));

        // Duplicate modulo trailing slashes.
        prop_assert!(RelaySinks::new([base.clone(), with_slashes]).is_err());
        // Missing scheme.
        let missing_scheme = format!("{host}.example");
        prop_assert!(RelaySinks::new([missing_scheme]).is_err());
        // Unsupported scheme.
        let bad_scheme = format!("ftp://{host}.example");
        prop_assert!(RelaySinks::new([bad_scheme]).is_err());
        // Empty host.
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["http:///path"]).is_err());
        // Query, fragment, or whitespace.
        let with_query = format!("{base}?a=1");
        prop_assert!(RelaySinks::new([with_query]).is_err());
        let with_fragment = format!("{base}#frag");
        prop_assert!(RelaySinks::new([with_fragment]).is_err());
        let with_space = format!("{base} extra");
        prop_assert!(RelaySinks::new([with_space]).is_err());
    }

    #[test]
    fn prop_publish_report_succeeded_and_contested_truth_table(
        outcomes in prop::collection::vec(div_arb_outcome(), 0..=12),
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
    fn prop_publish_classifies_http_statuses_and_preserves_relay_order(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        ok_status in 200u16..300u16,
        err_status in prop_oneof![400u16..409u16, 410u16..=599u16],
        now_s in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let world_key = sk.verifying_key().to_bytes();
        let fields = div_make_fields(&sk, node_id);
        let publisher = Publisher::new(sk, 3_600);
        prop_assert!(publisher.is_ok());
        if let Ok(mut pub_state) = publisher {
            let item = pub_state.publish(&fields, now_s * 1_000_000);
            prop_assert!(item.is_ok());
            if let Ok(pkarr_item) = item {
                let bases = [
                    "https://ok.example/pkarr",
                    "https://stale.example/pkarr",
                    "https://refused.example/pkarr",
                    "https://down.example/pkarr",
                ];
                let sinks = RelaySinks::new(bases);
                prop_assert!(sinks.is_ok());
                if let Ok(s) = sinks {
                    let mut http = ScriptedHttp::default();
                    http.replies.insert(
                        String::from(bases[0]),
                        ScriptedReply::Status(ok_status, Vec::new()),
                    );
                    http.replies.insert(
                        String::from(bases[1]),
                        ScriptedReply::Status(409, b"stale".to_vec()),
                    );
                    http.replies.insert(
                        String::from(bases[2]),
                        ScriptedReply::Status(err_status, b"nope".to_vec()),
                    );
                    http.replies.insert(
                        String::from(bases[3]),
                        ScriptedReply::Error(String::from("reset")),
                    );

                    let report_opt = div_block_on(s.publish(&mut http, &world_key, &pkarr_item));
                    prop_assert!(report_opt.is_some());
                    if let Some(report) = report_opt {
                        prop_assert!(report.succeeded());
                        prop_assert!(report.contested());
                        prop_assert_eq!(report.outcomes.len(), 4);
                        prop_assert_eq!(&report.outcomes[0].1, &SinkOutcome::Accepted);
                        prop_assert_eq!(&report.outcomes[1].1, &SinkOutcome::Stale);
                        prop_assert_eq!(
                            &report.outcomes[2].1,
                            &SinkOutcome::Refused {
                                status: err_status,
                                message: String::from("nope"),
                            }
                        );
                        let unreachable = matches!(
                            report.outcomes[3].1,
                            SinkOutcome::Unreachable { .. }
                        );
                        prop_assert!(unreachable);

                        let encoded_key = z32_encode(&world_key);
                        for (idx, req) in http.requests.iter().enumerate() {
                            prop_assert_eq!(&req.method, "PUT");
                            prop_assert_eq!(req.url.as_str(), format!("{}/{encoded_key}", bases[idx]));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_fetch_selects_highest_seq_across_mixed_and_failing_relays(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now_s in 1_700_000_000u64..=1_800_000_000u64,
        gap_s in 1u64..=600u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let world_key = sk.verifying_key().to_bytes();
        let fields = div_make_fields(&sk, node_id);
        let publisher = Publisher::new(sk, 3_600);
        prop_assert!(publisher.is_ok());
        if let Ok(mut pub_state) = publisher {
            let t_low_us = now_s * 1_000_000;
            let t_high_us = (now_s + gap_s) * 1_000_000;
            let item_low = pub_state.publish(&fields, t_low_us);
            let item_high = pub_state.publish(&fields, t_high_us);
            prop_assert!(item_low.is_ok() && item_high.is_ok());
            if let (Ok(low), Ok(high)) = (item_low, item_high) {
                let bases = [
                    "https://down.example",
                    "https://low.example",
                    "https://high.example",
                    "https://garbage.example",
                ];
                let sinks = RelaySinks::new(bases);
                prop_assert!(sinks.is_ok());
                if let Ok(s) = sinks {
                    let mut http = ScriptedHttp::default();
                    http.replies.insert(
                        String::from(bases[0]),
                        ScriptedReply::Error(String::from("timeout")),
                    );
                    http.replies.insert(
                        String::from(bases[1]),
                        ScriptedReply::Status(200, low.to_relay_payload()),
                    );
                    http.replies.insert(
                        String::from(bases[2]),
                        ScriptedReply::Status(200, high.to_relay_payload()),
                    );
                    http.replies.insert(
                        String::from(bases[3]),
                        ScriptedReply::Status(200, vec![0xDE, 0xAD, 0xBE, 0xEF]),
                    );

                    let fetched = div_block_on(s.fetch(&mut http, &world_key, now_s + gap_s + 10));
                    prop_assert!(fetched.is_some());
                    if let Some(res) = fetched {
                        prop_assert!(res.is_ok());
                        if let Ok(signed) = res {
                            prop_assert_eq!(signed.announcement.seq, high.timestamp_us);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_empty_relay_sinks_publish_and_fetch_behavior(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now_s in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let world_key = sk.verifying_key().to_bytes();
        let fields = div_make_fields(&sk, node_id);
        let sinks = RelaySinks::new(Vec::<String>::new());
        prop_assert!(sinks.is_ok());
        if let Ok(s) = sinks {
            prop_assert!(s.bases().is_empty());
            let mut http = ScriptedHttp::default();
            if let Ok(mut pub_state) = Publisher::new(sk, 3_600) {
                if let Ok(item) = pub_state.publish(&fields, now_s * 1_000_000) {
                    if let Some(report) = div_block_on(s.publish(&mut http, &world_key, &item)) {
                        prop_assert!(report.outcomes.is_empty());
                        prop_assert!(!report.succeeded());
                        prop_assert!(!report.contested());
                    }
                }
            }
            if let Some(payloads) = div_block_on(s.fetch_payloads(&mut http, &world_key)) {
                prop_assert!(payloads.is_empty());
            }
            if let Some(fetch_res) = div_block_on(s.fetch(&mut http, &world_key, now_s + 1)) {
                prop_assert!(fetch_res.is_err());
            }
            prop_assert!(http.requests.is_empty());
        }
    }
}

//! Property-based tests for `id_sync::announcement_relay` (Refs #10706, Refs #18843).
//!
//! Covers URL normalization, authority/path validation, host case-insensitive
//! deduplication, `PublishReport` predicates, HTTP status mapping in `publish`,
//! and strict HTTP 200 gating in `fetch_payloads`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

const NOW_US: u64 = 1_763_500_000_000_000;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn sample_item(seed: u8) -> ([u8; 32], id_sync::announcement_pkarr::PkarrItem) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_key = key.verifying_key().to_bytes();
    let fields = Announcement {
        world_id: world_key,
        name: "relay-prop".to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: SigningKey::from_bytes(&[seed.wrapping_add(1); 32])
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
    let mut publisher = Publisher::new(key, 3600).unwrap();
    let item = publisher.publish(&fields, NOW_US).unwrap();
    (world_key, item)
}

#[derive(Clone, Debug)]
struct StatusStub {
    responses: Vec<std::result::Result<(u16, Vec<u8>), String>>,
    cursor: usize,
    requests: Vec<HttpRequest>,
}

impl BridgeHttp for StatusStub {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request);
        let next = self
            .responses
            .get(self.cursor)
            .cloned()
            .unwrap_or_else(|| Err("exhausted stub responses".to_owned()));
        self.cursor = self.cursor.saturating_add(1);
        match next {
            Ok((status, body)) => Ok(HttpResponse {
                status,
                headers: Vec::new(),
                body,
            }),
            Err(msg) => bail!("{msg}"),
        }
    }
}

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,8}".prop_map(|s| format!("{s}.example.net"))
}

fn outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (100u16..600u16, "[a-z0-9 ]{0,16}").prop_map(|(status, message)| SinkOutcome::Refused {
            status,
            message,
        }),
        "[a-z0-9 ]{0,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn prop_relay_sinks_normalizes_trailing_slashes_and_preserves_order(
        entries in prop::collection::vec(
            (prop::bool::ANY, host_label(), "[a-z]{0,6}", 0usize..5),
            0..6,
        ),
    ) {
        let mut bases = Vec::new();
        let mut expected = Vec::new();
        let mut seen = Vec::new();
        for (https, host, path, slashes) in entries {
            let scheme = if https { "https" } else { "http" };
            let normalized = if path.is_empty() {
                format!("{scheme}://{host}")
            } else {
                format!("{scheme}://{host}/{path}")
            };
            if seen.contains(&normalized) {
                continue;
            }
            seen.push(normalized.clone());
            let mut raw = normalized.clone();
            raw.extend(std::iter::repeat_n('/', slashes));
            bases.push(raw);
            expected.push(normalized);
        }
        let sinks = RelaySinks::new(bases).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());
    }

    #[test]
    fn prop_relay_sinks_rejects_disallowed_chars_and_uppercase_schemes(
        host in host_label(),
        bad in prop_oneof![
            Just("?k=1"),
            Just("#frag"),
            Just("\\bad"),
            Just("\n"),
            Just("\t"),
            Just(" "),
            Just("\0"),
            Just("/.."),
            Just("/."),
        ],
    ) {
        let url = format!("https://{host}{bad}");
        prop_assert!(RelaySinks::new([url]).is_err());
        let upper_https = format!("HTTPS://{host}");
        prop_assert!(RelaySinks::new([upper_https]).is_err());
        let upper_http = format!("HTTP://{host}");
        prop_assert!(RelaySinks::new([upper_http]).is_err());
        let userinfo = format!("https://user@{host}/pkarr");
        prop_assert!(RelaySinks::new([userinfo]).is_err());
    }

    #[test]
    fn prop_relay_sinks_dedup_is_case_insensitive_for_host_only(
        host in "[a-z]{2,8}",
        path in "[a-z]{1,6}",
    ) {
        let lower_host = format!("https://{host}.example/{path}");
        let upper_host = format!("https://{}.EXAMPLE/{path}", host.to_ascii_uppercase());
        prop_assert!(RelaySinks::new([lower_host.clone(), upper_host]).is_err());

        let upper_path = format!("https://{host}.example/{}", path.to_ascii_uppercase());
        if upper_path != lower_host {
            prop_assert!(RelaySinks::new([lower_host, upper_path]).is_ok());
        }
    }

    #[test]
    fn prop_publish_report_flags_match_outcomes(
        outcomes in prop::collection::vec((host_label(), outcome_strategy()), 0..10),
    ) {
        let pairs: Vec<(String, SinkOutcome)> = outcomes
            .into_iter()
            .map(|(h, o)| (format!("https://{h}"), o))
            .collect();
        let expected_succeeded = pairs.iter().any(|(_, o)| *o == SinkOutcome::Accepted);
        let expected_contested = pairs.iter().any(|(_, o)| *o == SinkOutcome::Stale);
        let report = PublishReport { outcomes: pairs };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn prop_publish_maps_http_status_codes_accurately(
        statuses in prop::collection::vec(prop::option::of(100u16..600u16), 1..6),
        seed in any::<u8>(),
    ) {
        let bases: Vec<String> = (0..statuses.len())
            .map(|i| format!("https://r{i}.example.net/pkarr"))
            .collect();
        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let responses = statuses
            .iter()
            .map(|opt| match opt {
                Some(code) => Ok((*code, format!("body-{code}").into_bytes())),
                None => Err("down".to_owned()),
            })
            .collect();
        let mut stub = StatusStub {
            responses,
            cursor: 0,
            requests: Vec::new(),
        };
        let (world_key, item) = sample_item(seed);
        let report = block_on(sinks.publish(&mut stub, &world_key, &item));
        let expected_suffix = z32_encode(&world_key);
        prop_assert_eq!(report.outcomes.len(), statuses.len());
        prop_assert_eq!(stub.requests.len(), statuses.len());
        for (i, status_opt) in statuses.iter().enumerate() {
            let req = &stub.requests[i];
            prop_assert_eq!(req.method.as_str(), "PUT");
            let expected_url = format!("{}/{expected_suffix}", bases[i]);
            prop_assert_eq!(req.url.as_str(), expected_url.as_str());
            let (_, ref outcome) = report.outcomes[i];
            match status_opt {
                Some(code) if (200..300).contains(code) => {
                    prop_assert_eq!(outcome, &SinkOutcome::Accepted);
                }
                Some(409) => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                Some(code) => prop_assert_eq!(
                    outcome,
                    &SinkOutcome::Refused {
                        status: *code,
                        message: format!("body-{code}"),
                    }
                ),
                None => {
                    let is_unreachable = matches!(outcome, SinkOutcome::Unreachable { .. });
                    prop_assert!(is_unreachable);
                }
            }
        }
    }

    #[test]
    fn prop_fetch_payloads_requires_exact_200_and_preserves_order(
        statuses in prop::collection::vec(prop::option::of(100u16..600u16), 0..6),
        world_key in any::<[u8; 32]>(),
    ) {
        let bases: Vec<String> = (0..statuses.len())
            .map(|i| format!("https://f{i}.example.net/pkarr"))
            .collect();
        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let responses = statuses
            .iter()
            .map(|opt| match opt {
                Some(code) => Ok((*code, vec![(*code & 0xff) as u8])),
                None => Err("unreachable".to_owned()),
            })
            .collect();
        let mut stub = StatusStub {
            responses,
            cursor: 0,
            requests: Vec::new(),
        };
        let results = block_on(sinks.fetch_payloads(&mut stub, &world_key));
        let expected_suffix = z32_encode(&world_key);
        prop_assert_eq!(results.len(), statuses.len());
        for (i, status_opt) in statuses.iter().enumerate() {
            prop_assert_eq!(stub.requests[i].method.as_str(), "GET");
            let expected_url = format!("{}/{expected_suffix}", bases[i]);
            prop_assert_eq!(stub.requests[i].url.as_str(), expected_url.as_str());
            prop_assert_eq!(results[i].0.as_str(), bases[i].as_str());
            match status_opt {
                Some(200) => prop_assert_eq!(results[i].1.as_ref().unwrap().as_slice(), &[200u8]),
                _ => prop_assert!(results[i].1.is_err()),
            }
        }
    }
}

#[test]
fn default_relay_constant_is_accepted_by_relay_sinks() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).unwrap();
    assert_eq!(sinks.bases(), [DEVELOPING_TODAY_RELAY]);
}

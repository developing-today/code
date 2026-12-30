//! Property-based tests for `id_sync::announcement_relay`.
//!
//! Covers `RelaySinks::new` URL validation, trailing-slash normalization,
//! duplicate rejection, `PublishReport::{succeeded, contested}` predicates,
//! `RelaySinks::publish` HTTP status and transport-error classification, and
//! `RelaySinks::fetch_payloads` request shaping and response mapping.

use std::collections::VecDeque;

use anyhow::{Result, anyhow};
use futures_lite::future::block_on;
use id_sync::announcement_pkarr::{PkarrItem, z32_encode};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

const RELAY_CONTENT_TYPE: &str = "application/pkarr.org/relays#payload";

#[derive(Clone, Debug)]
enum ScriptedResponse {
    Http { status: u16, body: Vec<u8> },
    Error(String),
}

#[derive(Default)]
struct ScriptedRelayHttp {
    responses: VecDeque<ScriptedResponse>,
    requests: Vec<HttpRequest>,
}

impl ScriptedRelayHttp {
    fn from_script(script: Vec<ScriptedResponse>) -> Self {
        Self {
            responses: VecDeque::from(script),
            requests: Vec::new(),
        }
    }
}

impl BridgeHttp for ScriptedRelayHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request);
        match self.responses.pop_front() {
            Some(ScriptedResponse::Http { status, body }) => Ok(HttpResponse {
                status,
                headers: Vec::new(),
                body,
            }),
            Some(ScriptedResponse::Error(msg)) => Err(anyhow!("{msg}")),
            None => Err(anyhow!("unexpected extra HTTP request")),
        }
    }
}

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("http://"), Just("https://")]
}

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}\\.example"
}

fn arb_optional_path() -> impl Strategy<Value = String> {
    prop_oneof![Just(String::new()), "/[a-z0-9]{1,6}"]
}

fn arb_canonical_base() -> impl Strategy<Value = String> {
    (arb_scheme(), arb_host(), arb_optional_path())
        .prop_map(|(scheme, host, path)| format!("{scheme}{host}{path}"))
}

fn arb_distinct_bases(max_len: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_canonical_base(), 0..=max_len).prop_map(|bases| {
        let mut unique = Vec::new();
        for base in bases {
            if !unique.contains(&base) {
                unique.push(base);
            }
        }
        unique
    })
}

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (100_u16..=599_u16, "[a-z0-9 ]{0,16}")
            .prop_map(|(status, message)| { SinkOutcome::Refused { status, message } }),
        "[a-z0-9 ]{0,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

fn arb_scripted_response() -> impl Strategy<Value = ScriptedResponse> {
    prop_oneof![
        (
            100_u16..=599_u16,
            prop::collection::vec(any::<u8>(), 0..=32)
        )
            .prop_map(|(status, body)| ScriptedResponse::Http { status, body }),
        "[a-z0-9_-]{1,16}".prop_map(ScriptedResponse::Error),
    ]
}

fn arb_pkarr_item() -> impl Strategy<Value = PkarrItem> {
    (
        any::<u64>(),
        prop::collection::vec(any::<u8>(), 0..=48),
        prop::array::uniform32(any::<u8>()),
        prop::array::uniform32(any::<u8>()),
    )
        .prop_map(|(timestamp_us, dns_packet, sig_lo, sig_hi)| {
            let mut signature = [0_u8; 64];
            for (dst, src) in signature.iter_mut().zip(sig_lo.iter().chain(sig_hi.iter())) {
                *dst = *src;
            }
            PkarrItem {
                timestamp_us,
                dns_packet,
                signature,
            }
        })
}

#[test]
fn developing_today_relay_constant_is_accepted_and_empty_sinks_allowed() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]);
    assert!(sinks.is_ok());
    if let Ok(sinks) = sinks {
        assert_eq!(sinks.bases(), [DEVELOPING_TODAY_RELAY]);
    }

    let empty = RelaySinks::new(Vec::<String>::new());
    assert!(empty.is_ok());
    if let Ok(empty) = empty {
        assert!(empty.bases().is_empty());
    }
}

proptest! {
    #[test]
    fn relay_sinks_accepts_valid_bases_and_trims_trailing_slashes(
        bases in arb_distinct_bases(6),
        slash_counts in prop::collection::vec(0_usize..=4_usize, 6),
    ) {
        let inputs: Vec<String> = bases
            .iter()
            .zip(slash_counts.iter())
            .map(|(base, &slashes)| format!("{base}{}", "/".repeat(slashes)))
            .collect();

        let parsed = RelaySinks::new(inputs);
        prop_assert!(parsed.is_ok());
        if let Ok(sinks) = parsed {
            prop_assert_eq!(sinks.bases(), bases.as_slice());
            for stored in sinks.bases() {
                prop_assert!(!stored.ends_with('/'));
            }
        }
    }

    #[test]
    fn relay_sinks_rejects_duplicates_after_trailing_slash_normalization(
        base in arb_canonical_base(),
        n1 in 0_usize..=4_usize,
        n2 in 0_usize..=4_usize,
    ) {
        let first = format!("{base}{}", "/".repeat(n1));
        let second = format!("{base}{}", "/".repeat(n2));
        prop_assert!(RelaySinks::new([first, second]).is_err());
    }

    #[test]
    fn relay_sinks_rejects_bad_scheme_empty_host_and_forbidden_chars(
        host in arb_host(),
        scheme in arb_scheme(),
        bad_scheme in prop_oneof![Just(""), Just("ftp://"), Just("ws://"), Just("wss://")],
        bad_char in prop_oneof![Just('?'), Just('#'), Just(' '), Just('\t'), Just('\n')],
        suffix in "[a-z0-9]{0,6}",
    ) {
        let bad_url_1 = format!("{bad_scheme}{host}");
        prop_assert!(RelaySinks::new([bad_url_1]).is_err());
        prop_assert!(RelaySinks::new([scheme.to_owned()]).is_err());
        let bad_url_2 = format!("{scheme}/{host}");
        prop_assert!(RelaySinks::new([bad_url_2]).is_err());
        let bad_url_3 = format!("{scheme}{host}/{suffix}{bad_char}x");
        prop_assert!(RelaySinks::new([bad_url_3]).is_err());
    }

    #[test]
    fn publish_report_predicates_match_outcome_membership(
        entries in prop::collection::vec((arb_canonical_base(), arb_sink_outcome()), 0..=8),
    ) {
        let expected_succeeded = entries
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Accepted));
        let expected_contested = entries
            .iter()
            .any(|(_, outcome)| matches!(outcome, SinkOutcome::Stale));

        let report = PublishReport { outcomes: entries };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn publish_classifies_outcomes_and_shapes_put_requests_in_order(
        bases in arb_distinct_bases(5),
        responses in prop::collection::vec(arb_scripted_response(), 5),
        world_key in prop::array::uniform32(any::<u8>()),
        item in arb_pkarr_item(),
    ) {
        let sinks = RelaySinks::new(bases.clone());
        prop_assert!(sinks.is_ok());
        let Ok(sinks) = sinks else {
            return Ok(());
        };

        let script: Vec<ScriptedResponse> = responses.into_iter().take(bases.len()).collect();
        let mut mock = ScriptedRelayHttp::from_script(script.clone());
        let report = block_on(sinks.publish(&mut mock, &world_key, &item));

        prop_assert_eq!(report.outcomes.len(), bases.len());
        prop_assert_eq!(mock.requests.len(), bases.len());

        let expected_key = z32_encode(&world_key);
        let expected_payload = item.to_relay_payload();

        for (((base, scripted), (outcome_base, outcome)), req) in bases
            .iter()
            .zip(script.iter())
            .zip(report.outcomes.iter())
            .zip(mock.requests.iter())
        {
            prop_assert_eq!(outcome_base, base);
            prop_assert_eq!(req.method.as_str(), "PUT");
            prop_assert_eq!(req.url.as_str(), format!("{base}/{expected_key}"));
            prop_assert_eq!(req.body.as_slice(), expected_payload.as_slice());
            prop_assert!(
                req.headers
                    .iter()
                    .any(|(k, v)| k == "content-type" && v == RELAY_CONTENT_TYPE)
            );

            match scripted {
                ScriptedResponse::Http { status, body } => match *status {
                    200..=299 => prop_assert_eq!(outcome, &SinkOutcome::Accepted),
                    409 => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                    other => {
                        let expected_msg = String::from_utf8_lossy(body).into_owned();
                        prop_assert_eq!(
                            outcome,
                            &SinkOutcome::Refused {
                                status: other,
                                message: expected_msg,
                            }
                        );
                    }
                },
                ScriptedResponse::Error(msg) => match outcome {
                    SinkOutcome::Unreachable { error } => {
                        prop_assert!(error.contains(msg.as_str()));
                    }
                    other => {
                        prop_assert!(false, "expected Unreachable, got {other:?}");
                    }
                },
            }
        }
    }

    #[test]
    fn fetch_payloads_preserves_order_and_maps_status_and_errors(
        bases in arb_distinct_bases(5),
        responses in prop::collection::vec(arb_scripted_response(), 5),
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let sinks = RelaySinks::new(bases.clone());
        prop_assert!(sinks.is_ok());
        let Ok(sinks) = sinks else {
            return Ok(());
        };

        let script: Vec<ScriptedResponse> = responses.into_iter().take(bases.len()).collect();
        let mut mock = ScriptedRelayHttp::from_script(script.clone());
        let results = block_on(sinks.fetch_payloads(&mut mock, &key));

        prop_assert_eq!(results.len(), bases.len());
        prop_assert_eq!(mock.requests.len(), bases.len());

        let expected_key = z32_encode(&key);

        for (((base, scripted), (result_base, outcome)), req) in bases
            .iter()
            .zip(script.iter())
            .zip(results.iter())
            .zip(mock.requests.iter())
        {
            prop_assert_eq!(result_base, base);
            prop_assert_eq!(req.method.as_str(), "GET");
            prop_assert_eq!(req.url.as_str(), format!("{base}/{expected_key}"));
            prop_assert!(req.body.is_empty());
            prop_assert!(req.headers.is_empty());

            match scripted {
                ScriptedResponse::Http { status: 200, body } => {
                    prop_assert!(outcome.is_ok());
                    if let Ok(actual) = outcome {
                        prop_assert_eq!(actual.as_slice(), body.as_slice());
                    }
                }
                ScriptedResponse::Http { .. } | ScriptedResponse::Error(_) => {
                    prop_assert!(outcome.is_err());
                }
            }
        }
    }
}

//! Property-based tests for `id_caps::lock_diff` and `id_caps::fetch_policy`.
//!
//! Covers `diff_locks` symmetry/ordering/metadata, `assess_effect` duality and
//! neutrality, `FetchPolicy` SSRF/segment-boundary enforcement, credential
//! header stripping, `RedirectChain` hop/downgrade limits, and `RecordingStore`
//! BLAKE3 deduplication and TTL replay invariants.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn simple_lock_strat() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        Just(LockExpr::Role("mod".to_owned())),
        Just(LockExpr::Tag("muted".to_owned())),
        Just(LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned())))),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("mod".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("mod".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        ])),
    ]
}

fn domain_locks_strat() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(
        prop::sample::select(Verb::ALL.to_vec()),
        simple_lock_strat(),
        0..=5,
    )
}

fn probe_strat() -> impl Strategy<Value = AdmissionFacts> {
    (any::<bool>(), any::<bool>()).prop_map(|(is_mod, is_muted)| {
        let mut facts = AdmissionFacts::default();
        if is_mod {
            facts.roles.insert("mod".to_owned());
        }
        if is_muted {
            facts.tags.insert("muted".to_owned());
        }
        facts
    })
}

fn public_rule(
    host: &str,
    prefixes: Vec<String>,
    max_bytes: u64,
    ttl: Option<u64>,
) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: prefixes,
        max_bytes,
        freshness_ttl_ms: ttl,
    }
}

proptest! {
    #[test]
    fn prop_lock_diff_symmetry_ordering_and_effect_duality(
        before in domain_locks_strat(),
        after in domain_locks_strat(),
        probes in prop::collection::vec(probe_strat(), 0..8),
    ) {
        // Reflexivity: diffing a set with itself is empty.
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strict verb ordering and helper consistency.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fn1, depth: fd1, .. },
                    LockChange::Removed { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert!(f.is_added() && !f.is_removed() && !f.is_changed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fn1));
                    prop_assert_eq!(f.before_depth(), None);
                    prop_assert_eq!(f.after_depth(), Some(*fd1));
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                }
                (
                    LockChange::Removed { nodes: fn1, depth: fd1, .. },
                    LockChange::Added { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert!(f.is_removed() && !f.is_added() && !f.is_changed());
                    prop_assert_eq!(f.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), Some(*fn1));
                    prop_assert_eq!(f.after_nodes(), None);
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert!(f.is_changed() && !f.is_added() && !f.is_removed());
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                }
                _ => return Err(TestCaseError::fail("asymmetric LockChange pair")),
            }
        }

        // Effect duality under reversal and neutrality on identical sets.
        for verb in Verb::ALL {
            prop_assert_eq!(
                assess_effect(&before, &before, verb, &probes),
                LockEffect::Neutral
            );
            let ef = assess_effect(&before, &after, verb, &probes);
            let er = assess_effect(&after, &before, verb, &probes);
            let expected_rev = match ef {
                LockEffect::Widens => LockEffect::Narrows,
                LockEffect::Narrows => LockEffect::Widens,
                LockEffect::Mixed => LockEffect::Mixed,
                LockEffect::Neutral => LockEffect::Neutral,
            };
            prop_assert_eq!(er, expected_rev);
            prop_assert_eq!(ef.is_widening(), matches!(ef, LockEffect::Widens | LockEffect::Mixed));
            prop_assert_eq!(ef.is_narrowing(), matches!(ef, LockEffect::Narrows | LockEffect::Mixed));
            prop_assert_eq!(ef.is_neutral(), ef == LockEffect::Neutral);

            if let Some(lock) = before.get(&verb) {
                prop_assert_eq!(&lock_or_pass(&before, verb), lock);
            } else {
                prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(true));
            }
        }
    }

    #[test]
    fn prop_fetch_policy_ssrf_and_credential_stripping(
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        extra_headers in prop::collection::vec(("[a-z]{3,8}", "[a-z0-9]{1,8}"), 0..6),
    ) {
        // Loopback 127.x.y.z, RFC1918 10.x.y.z, link-local 169.254.x.y, CGNAT 100.64..127.x.y.
        let v4_private = [
            Ipv4Addr::new(127, a, b, c),
            Ipv4Addr::new(10, a, b, c),
            Ipv4Addr::new(169, 254, a, b),
            Ipv4Addr::new(100, 64 + (a % 64), b, c),
            Ipv4Addr::new(192, 168, a, b),
        ];
        for ip in v4_private {
            prop_assert!(resolved_address_is_host_network(IpAddr::V4(ip)));
            prop_assert!(resolved_address_is_host_network(IpAddr::V6(ip.to_ipv6_mapped())));
        }

        // IPv6 ULA fc00::/7 and link-local fe80::/10.
        let ula = Ipv6Addr::new(0xfc00 | u16::from(a & 1), 0, 0, 0, 0, 0, 0, 1);
        let ll = Ipv6Addr::new(0xfe80 | u16::from(a & 0x3f), 0, 0, 0, 0, 0, 0, 1);
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(ula)));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(ll)));

        // Credential header stripping is case-insensitive and idempotent.
        let mut headers: Vec<(String, String)> = CREDENTIAL_HEADERS
            .iter()
            .map(|h| (h.to_ascii_uppercase(), "secret".to_owned()))
            .collect();
        let mut expected_kept = Vec::new();
        for (k, v) in extra_headers {
            if !CREDENTIAL_HEADERS.contains(&k.as_str()) {
                expected_kept.push((k.clone(), v.clone()));
                headers.push((k, v));
            }
        }
        let removed_first = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed_first.len(), CREDENTIAL_HEADERS.len());
        prop_assert_eq!(&headers, &expected_kept);
        let removed_second = strip_credential_headers(&mut headers);
        prop_assert!(removed_second.is_empty());
    }

    #[test]
    fn prop_recording_store_dedup_size_and_ttl_replay(
        body in prop::collection::vec(any::<u8>(), 0..64),
        fetched_at in 0u64..1_000_000,
        ttl in 0u64..10_000,
        delta in 0u64..20_000,
    ) {
        let max_bytes = u64::try_from(body.len()).unwrap_or(u64::MAX);
        let rule = public_rule("api.example.com", vec!["/".to_owned()], max_bytes, Some(ttl));
        let mut store = RecordingStore::new();

        let rec1 = store
            .record(&rule, "GET", "https://api.example.com/a", 200, &body, fetched_at)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let rec2 = store
            .record(&rule, "GET", "https://api.example.com/b", 200, &body, fetched_at)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(rec1.body_digest, rec2.body_digest);
        prop_assert_eq!(store.body_count(), 1);

        let now = fetched_at.saturating_add(delta);
        let replayed = store.replay(&rule, "GET", "https://api.example.com/a", now);
        if delta <= ttl {
            prop_assert!(replayed.is_some());
            if let Some((rec, bytes)) = replayed {
                prop_assert_eq!(rec.body_len, max_bytes);
                prop_assert_eq!(bytes, body.as_slice());
            }
        } else {
            prop_assert!(replayed.is_none());
        }

        // Clock before fetched_at fails closed to None.
        if fetched_at > 0 {
            prop_assert!(store.replay(&rule, "GET", "https://api.example.com/a", fetched_at - 1).is_none());
        }

        // Body larger than max_bytes is refused.
        let mut bigger = body.clone();
        bigger.push(0xAA);
        prop_assert_eq!(
            store.record(&rule, "GET", "https://api.example.com/c", 200, &bigger, fetched_at),
            Err(FetchRefusal::TooLarge {
                bytes: max_bytes + 1,
                max_bytes,
            })
        );
    }
}

#[test]
fn fetch_policy_segments_redirects_and_manifest_parsing() {
    let policy = FetchPolicy::new(vec![public_rule(
        "api.example.com",
        vec!["/v1".to_owned()],
        1024,
        None,
    )]);
    assert!(policy.is_ok());
    if let Ok(policy) = policy {
        assert!(policy.admit("GET", "https://api.example.com/v1").is_ok());
        assert!(
            policy
                .admit("GET", "https://api.example.com/v1/items")
                .is_ok()
        );
        assert!(matches!(
            policy.admit("GET", "https://api.example.com/v10"),
            Err(FetchRefusal::NotAllowed { .. })
        ));
        assert!(matches!(
            policy.admit("GET", "https://localhost/v1"),
            Err(FetchRefusal::PrivateAddress(_))
        ));
        assert!(matches!(
            policy.admit("GET", "https://svc.internal./v1"),
            Err(FetchRefusal::PrivateAddress(_))
        ));

        // Redirect chain enforces downgrade refusal and MAX_REDIRECT_HOPS.
        let chain_res = RedirectChain::start(&policy, "GET", "https://api.example.com/v1/0");
        assert!(chain_res.is_ok());
        if let Ok(mut chain) = chain_res {
            assert!(matches!(
                chain.follow(&policy, "http://api.example.com/v1/downgrade"),
                Err(FetchRefusal::Downgrade(_))
            ));
            for hop in 1..=MAX_REDIRECT_HOPS {
                let next = format!("/v1/{hop}");
                assert!(chain.follow(&policy, &next).is_ok());
                assert_eq!(chain.hops(), hop);
            }
            assert_eq!(
                chain.follow(&policy, "/v1/overflow"),
                Err(FetchRefusal::TooManyRedirects)
            );
        }
    }

    let empty_manifest = FetchPolicy::from_manifest_toml("[world]\nname = \"demo\"\n");
    assert!(empty_manifest.is_ok());
    if let Ok(p) = empty_manifest {
        assert!(p.rules().is_empty());
    }

    let rule = public_rule("api.example.com", vec!["/".to_owned()], 10, None);
    assert_eq!(check_response_size(&rule, 10), Ok(()));
    assert_eq!(
        check_response_size(&rule, 11),
        Err(FetchRefusal::TooLarge {
            bytes: 11,
            max_bytes: 10,
        })
    );
    assert_eq!(LockEffect::Mixed.as_str(), "mixed");
}

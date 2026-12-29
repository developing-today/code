//! Cross-module property-based invariants for `fetch_policy`, `query_policy`,
//! and `agent_quota_ledger` (Run 125 — `115959z`; Refs #20785, Refs #4403).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::agent_quota_ledger::{
    AgentQuotaLedger, LedgerCheckedOut, QuotaLedgerStore, spend_by_role,
};
use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::mcp_policy::Quota;
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_caps::role_config::{QuotaClass, Replenishment};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct StaticAuthority {
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        // `Full` was removed from DisclosureProfile; DiscloseUnauthorized
        // is the remaining non-LowDisclosure profile (and the trait default).
        DisclosureProfile::DiscloseUnauthorized
    }
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn arb_quota(max_val: u64) -> impl Strategy<Value = Quota> {
    (0..=max_val, 0..=max_val, 0..=max_val).prop_map(|(frames, tool_calls, program_invocations)| {
        Quota {
            frames,
            tool_calls,
            program_invocations,
        }
    })
}

fn arb_rule(host: &str, path_prefix: &str, max_bytes: u64, ttl: Option<u64>) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec![path_prefix.to_owned()],
        max_bytes,
        freshness_ttl_ms: ttl,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // 1. fetch_policy: SSRF host-network closure & credential header stripping idempotence.
    #[test]
    fn fetch_policy_ssrf_and_credential_stripping(
        a in 0_u8..=255,
        b in 0_u8..=255,
        c in 0_u8..=255,
        d in 0_u8..=255,
        suffix_idx in 0_usize..4,
        label in "[a-z]{1,8}",
        extra_header_val in "[a-zA-Z0-9_-]{1,12}",
    ) {
        let ipv4 = Ipv4Addr::new(a, b, c, d);
        let expected_v4_private = ipv4.is_loopback()
            || ipv4.is_private()
            || ipv4.is_link_local()
            || ipv4.is_unspecified()
            || ipv4.is_multicast()
            || ipv4.is_broadcast()
            || a == 0
            || (a == 100 && (64..128).contains(&b))
            || (a == 198 && (b == 18 || b == 19));

        prop_assert_eq!(resolved_address_is_host_network(IpAddr::V4(ipv4)), expected_v4_private);
        let mapped_v6 = ipv4.to_ipv6_mapped();
        prop_assert_eq!(resolved_address_is_host_network(IpAddr::V6(mapped_v6)), expected_v4_private);

        // Unique-local fc00::/7 and link-local fe80::/10 are always host-network.
        let ula = Ipv6Addr::new(0xfd00 | u16::from(a & 0x00ff), 0, 0, 0, 0, 0, 0, 1);
        let link_local = Ipv6Addr::new(0xfe80 | u16::from(b & 0x003f), 0, 0, 0, 0, 0, 0, 1);
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(ula)));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(link_local)));

        // Reserved internal hostnames are always refused with PrivateAddress even if allowlisted.
        let internal_host = match suffix_idx {
            0 => "localhost".to_owned(),
            1 => format!("{label}.localhost"),
            2 => format!("{label}.local"),
            _ => format!("{label}.internal"),
        };
        let policy = match FetchPolicy::new(vec![arb_rule(&internal_host, "/", 1024, None)]) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("valid host rule failed: {err}"))),
        };
        let url = format!("https://{internal_host}/data");
        prop_assert!(matches!(policy.admit("GET", &url), Err(FetchRefusal::PrivateAddress(_))));

        // Credential stripping removes mixed-case credential headers and is idempotent.
        let mut headers = vec![
            ("X-Custom-Safe".to_owned(), extra_header_val),
            ("Authorization".to_owned(), "Bearer secret".to_owned()),
            ("COOKIE".to_owned(), "sid=1".to_owned()),
            ("X-Api-Key".to_owned(), "k".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        let removed_first = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed_first, vec![
            "authorization".to_owned(),
            "cookie".to_owned(),
            "x-api-key".to_owned(),
        ]);
        prop_assert_eq!(headers.len(), 2);
        prop_assert_eq!(&headers[0].0, "X-Custom-Safe");
        prop_assert_eq!(&headers[1].0, "Accept");
        for (name, _) in &headers {
            prop_assert!(!CREDENTIAL_HEADERS.contains(&name.to_ascii_lowercase().as_str()));
        }
        let removed_second = strip_credential_headers(&mut headers);
        prop_assert!(removed_second.is_empty());
    }

    // 2. fetch_policy: segment-boundary paths, redirect downgrade/hop limits, and size bounds.
    #[test]
    fn fetch_policy_path_boundary_redirects_and_size(
        seg in "[a-z]{2,8}",
        child in "[a-z]{2,8}",
        max_bytes in 0_u64..=100_000,
        body_len in 0_u64..=120_000,
    ) {
        let mut dual_scheme_rule = arb_rule("api.example.com", &format!("/{seg}"), max_bytes, None);
        dual_scheme_rule.schemes.insert("http".to_owned());
        let policy = match FetchPolicy::new(vec![dual_scheme_rule.clone()]) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy construction failed: {err}"))),
        };

        let exact_url = format!("https://api.example.com/{seg}");
        let child_url = format!("https://api.example.com/{seg}/{child}");
        let sibling_url = format!("https://api.example.com/{seg}extra");

        prop_assert!(policy.admit("GET", &exact_url).is_ok());
        prop_assert!(policy.admit("GET", &child_url).is_ok());
        prop_assert!(
            matches!(policy.admit("GET", &sibling_url), Err(FetchRefusal::NotAllowed { .. })),
            "expected NotAllowed refusal"
        );

        // Redirect downgrade from https -> http is always refused even when http is in rule.schemes.
        let mut chain = match RedirectChain::start(&policy, "GET", &exact_url) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("chain start failed: {err}"))),
        };
        let downgrade_loc = format!("http://api.example.com/{seg}/{child}");
        prop_assert!(matches!(chain.follow(&policy, &downgrade_loc), Err(FetchRefusal::Downgrade(_))));
        prop_assert_eq!(chain.hops(), 0);
        prop_assert_eq!(chain.current(), exact_url.as_str());

        // Following exactly MAX_REDIRECT_HOPS succeeds; the next hop fails with TooManyRedirects.
        for step in 1..=MAX_REDIRECT_HOPS {
            let loc = format!("/{seg}/{child}{step}");
            prop_assert!(chain.follow(&policy, &loc).is_ok());
            prop_assert_eq!(chain.hops(), step);
        }
        prop_assert_eq!(
            chain.follow(&policy, &format!("/{seg}/{child}overflow")),
            Err(FetchRefusal::TooManyRedirects)
        );
        prop_assert_eq!(chain.hops(), MAX_REDIRECT_HOPS);

        // Response size check is exact at max_bytes.
        let size_check = check_response_size(&dual_scheme_rule, body_len);
        if body_len <= max_bytes {
            prop_assert!(size_check.is_ok());
        } else {
            prop_assert_eq!(size_check, Err(FetchRefusal::TooLarge { bytes: body_len, max_bytes }));
        }
    }

    // 3. fetch_policy: RecordingStore TTL bounds, deduplication, and backward clock safety.
    #[test]
    fn fetch_policy_recording_store_ttl_dedup_and_clock_regression(
        body in prop::collection::vec(any::<u8>(), 0..=64),
        fetched_at in 0_u64..=1_000_000,
        ttl in 0_u64..=50_000,
        delta in 0_u64..=80_000,
        back_step in 1_u64..=10_000,
    ) {
        let body_len = body.len() as u64;
        let rule_with_ttl = arb_rule("cdn.example.com", "/v1", body_len, Some(ttl));
        let rule_no_ttl = arb_rule("cdn.example.com", "/v1", body_len, None);
        let mut store = RecordingStore::new();

        let rec1 = store.record(&rule_with_ttl, "GET", "https://cdn.example.com/v1/a", 200, &body, fetched_at);
        let rec2 = store.record(&rule_with_ttl, "GET", "https://cdn.example.com/v1/b", 200, &body, fetched_at);
        prop_assert!(rec1.is_ok());
        prop_assert!(rec2.is_ok());
        prop_assert_eq!(store.body_count(), 1);

        // Oversized body is rejected without increasing body_count.
        let mut oversized = body.clone();
        oversized.push(0xAA);
        prop_assert!(
            matches!(
                store.record(&rule_with_ttl, "GET", "https://cdn.example.com/v1/c", 200, &oversized, fetched_at),
                Err(FetchRefusal::TooLarge { .. })
            ),
            "expected TooLarge refusal"
        );
        prop_assert_eq!(store.body_count(), 1);

        // Replay is served iff rule has TTL and 0 <= now - fetched_at <= ttl.
        let now_forward = fetched_at.saturating_add(delta);
        let replayed = store.replay(&rule_with_ttl, "GET", "https://cdn.example.com/v1/a", now_forward);
        if delta <= ttl {
            prop_assert!(replayed.is_some());
            if let Some((rec, bytes)) = replayed {
                prop_assert_eq!(rec.body_len, body_len);
                prop_assert_eq!(bytes, body.as_slice());
            }
        } else {
            prop_assert!(replayed.is_none());
        }

        // No TTL -> never replayed.
        prop_assert!(store.replay(&rule_no_ttl, "GET", "https://cdn.example.com/v1/a", fetched_at).is_none());

        // Clock regression -> never replayed.
        if fetched_at >= back_step {
            let now_backward = fetched_at - back_step;
            prop_assert!(store.replay(&rule_with_ttl, "GET", "https://cdn.example.com/v1/a", now_backward).is_none());
        }
    }

    // 4. query_policy: default S2, S3 remote withholding, deny-wins composition, and low disclosure.
    #[test]
    fn query_policy_sensitivity_ordering_and_s3_withholding(
        graph_byte in any::<u8>(),
        labeled in prop::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        underlying_allows in any::<bool>(),
        auth_gen in any::<u64>(),
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let mut catalogue = HashMap::new();
        if let Some(level) = labeled {
            catalogue.insert(graph, level);
        }

        let ctx = ClassifiedQueryContext::new(&catalogue, clearance, origin);
        prop_assert_eq!(ctx.clearance(), clearance);
        prop_assert_eq!(ctx.origin(), origin);

        let expected_effective = labeled.unwrap_or(QuerySensitivity::S2);
        prop_assert_eq!(ctx.effective_sensitivity(&graph), expected_effective);

        let expected_permits = expected_effective <= clearance
            && !(origin.is_remote() && expected_effective.is_restricted());
        prop_assert_eq!(ctx.permits_classification(&graph), expected_permits);

        let mut allowed = BTreeSet::new();
        if underlying_allows {
            allowed.insert(*graph.as_bytes());
        }
        let authority = StaticAuthority {
            allowed,
            generation: auth_gen,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &catalogue,
            clearance,
            origin,
        };

        prop_assert_eq!(policy.may_read(&graph), underlying_allows && expected_permits);
        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    // 5. query_policy: authority_generation is order-independent and sensitive to policy inputs.
    #[test]
    fn query_policy_authority_generation_order_independence_and_sensitivity(
        entries in prop::collection::vec((any::<u8>(), arb_sensitivity()), 1..=8),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        auth_gen in any::<u64>(),
    ) {
        let mut forward = HashMap::new();
        for (b, s) in &entries {
            forward.insert(LogicalGraphId::new([*b; 32]), *s);
        }
        let mut reverse_exact = HashMap::new();
        let pairs: Vec<(LogicalGraphId, QuerySensitivity)> =
            forward.iter().map(|(k, v)| (*k, *v)).collect();
        for (k, v) in pairs.iter().rev() {
            reverse_exact.insert(*k, *v);
        }

        let authority_a = StaticAuthority {
            allowed: BTreeSet::new(),
            generation: auth_gen,
        };
        let authority_b = StaticAuthority {
            allowed: BTreeSet::new(),
            generation: auth_gen.wrapping_add(1),
        };

        let policy_fwd = ClassifiedGraphPolicy {
            authority: &authority_a,
            classifications: &forward,
            clearance,
            origin,
        };
        let policy_rev = ClassifiedGraphPolicy {
            authority: &authority_a,
            classifications: &reverse_exact,
            clearance,
            origin,
        };
        prop_assert_eq!(policy_fwd.authority_generation(), policy_rev.authority_generation());

        // Flipping origin must change authority_generation.
        let flipped_origin = if origin.is_local() {
            QueryOrigin::Remote
        } else {
            QueryOrigin::Local
        };
        let policy_origin = ClassifiedGraphPolicy {
            authority: &authority_a,
            classifications: &forward,
            clearance,
            origin: flipped_origin,
        };
        prop_assert_ne!(policy_fwd.authority_generation(), policy_origin.authority_generation());

        // Changing underlying authority generation must change authority_generation.
        let policy_auth = ClassifiedGraphPolicy {
            authority: &authority_b,
            classifications: &forward,
            clearance,
            origin,
        };
        prop_assert_ne!(policy_fwd.authority_generation(), policy_auth.authority_generation());
    }

    // 6. agent_quota_ledger: can_admit/charge equivalence, replenishment monotonicity, and reopen.
    #[test]
    fn agent_quota_ledger_charge_admit_and_replenishment_invariants(
        agent_byte in any::<u8>(),
        budget in arb_quota(500),
        charge1 in arb_quota(600),
        amount in arb_quota(100),
        every_secs in 1_u64..=3600,
        t0 in 1_000_u64..=100_000,
        ticks in 0_u64..=10,
        back_step in 1_u64..=500,
        has_replenish in any::<bool>(),
    ) {
        let class = QuotaClass {
            budget,
            replenishment: if has_replenish {
                Some(Replenishment { every_secs, amount })
            } else {
                None
            },
        };
        let mut ledger = AgentQuotaLedger::open([agent_byte; 32], "world-a", "worker", class.clone(), t0);

        let admitted_preview = ledger.can_admit(t0, charge1);
        let spend_before = ledger.spend_at(t0);
        let res = ledger.charge(t0, charge1);

        prop_assert_eq!(admitted_preview, res.is_ok());
        match res {
            Ok(()) => {
                prop_assert_eq!(ledger.spend_at(t0), charge1);
            }
            Err(ex) => {
                prop_assert_eq!(ledger.spend_at(t0), spend_before);
                prop_assert_eq!(ex.replenishes_at.is_some(), has_replenish);
            }
        }

        // Backward clock never regains spend.
        let spend_now = ledger.spend_at(t0);
        let spend_back = ledger.spend_at(t0 - back_step);
        prop_assert_eq!(spend_back, spend_now);

        // Advancing by `ticks * every_secs` regains at most `ticks * amount` per axis (when replenishing).
        let t_later = t0.saturating_add(ticks.saturating_mul(every_secs));
        let spend_later = ledger.spend_at(t_later);
        if has_replenish {
            prop_assert_eq!(
                spend_later.frames,
                spend_now.frames.saturating_sub(amount.frames.saturating_mul(ticks))
            );
            prop_assert_eq!(
                spend_later.tool_calls,
                spend_now.tool_calls.saturating_sub(amount.tool_calls.saturating_mul(ticks))
            );
            prop_assert_eq!(
                spend_later.program_invocations,
                spend_now
                    .program_invocations
                    .saturating_sub(amount.program_invocations.saturating_mul(ticks))
            );
        } else {
            prop_assert_eq!(spend_later, spend_now);
        }

        // Reopen adopts new role without resetting existing spend.
        let expected_after_reopen = ledger.spend_at(t_later);
        ledger.reopen("auditor", class, t_later);
        prop_assert_eq!(ledger.role(), "auditor");
        prop_assert_eq!(ledger.spend_at(t_later), expected_after_reopen);
    }

    // 7. agent_quota_ledger: QuotaLedgerStore exclusive checkout and stale-handle fencing (#14602).
    #[test]
    fn agent_quota_ledger_store_exclusive_checkout_and_stale_fencing(
        agent_byte in any::<u8>(),
        world in "[a-z]{2,8}",
        budget_calls in 2_u64..=50,
        t0 in 100_u64..=10_000,
    ) {
        let agent = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget_calls,
                program_invocations: 0,
            },
            replenishment: None,
        };
        let one_call = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };

        let mut store = QuotaLedgerStore::new();
        let mut h1 = match store.open(agent, world.clone(), "runner", class.clone(), t0) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("first open failed: {err:?}"))),
        };
        prop_assert!(store.is_checked_out(&agent, &world));

        // Duplicate open while checked out is refused with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent, world.clone(), "runner", class.clone(), t0),
            Err(LedgerCheckedOut {
                agent_key: agent,
                world: world.clone(),
            })
        );

        // Charge on h1, then release without closing (simulating dropped handle recovery).
        prop_assert!(h1.charge(t0 + 1, one_call).is_ok());
        let released = store.release(&agent, &world);
        prop_assert!(released.is_some());
        prop_assert!(!store.is_checked_out(&agent, &world));
        prop_assert!(store.release(&agent, &world).is_none());

        // Re-open mints generation 2; stale h1 close must be ignored and must not clear h2 checkout.
        let mut h2 = match store.open(agent, world.clone(), "runner", class, t0 + 2) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("second open failed: {err:?}"))),
        };
        prop_assert!(h2.charge(t0 + 3, one_call).is_ok());
        prop_assert!(h2.charge(t0 + 4, one_call).is_ok());
        prop_assert!(!store.close(h1));
        prop_assert!(store.is_checked_out(&agent, &world));

        // Closing the current handle h2 succeeds and banks h2's 2 calls.
        prop_assert!(store.close(h2));
        prop_assert!(!store.is_checked_out(&agent, &world));
        prop_assert_eq!(
            store.spend_for_agent(&agent, &world, t0 + 5),
            Some(Quota {
                frames: 0,
                tool_calls: 2,
                program_invocations: 0,
            })
        );
    }

    // 8. agent_quota_ledger: snapshot/restore fidelity and per-role spend aggregation.
    #[test]
    fn agent_quota_ledger_store_snapshot_restore_and_role_totals(
        agents in prop::collection::vec((any::<u8>(), prop::bool::ANY, 0_u64..=10), 1..=6),
        t0 in 1_000_u64..=50_000,
        dt in 0_u64..=500,
    ) {
        let mut store = QuotaLedgerStore::new();
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 100,
            },
            replenishment: Some(Replenishment {
                every_secs: 100,
                amount: Quota {
                    frames: 1,
                    tool_calls: 1,
                    program_invocations: 1,
                },
            }),
        };

        let mut seen = BTreeSet::new();
        for (idx, (agent_byte, is_alpha, calls)) in agents.into_iter().enumerate() {
            let world = format!("w{idx}");
            let agent = [agent_byte; 32];
            if !seen.insert((agent, world.clone())) {
                continue;
            }
            let role = if is_alpha { "alpha" } else { "beta" };
            let mut handle = match store.open(agent, world, role, class.clone(), t0) {
                Ok(h) => h,
                Err(_) => continue,
            };
            let charge = Quota {
                frames: calls,
                tool_calls: calls,
                program_invocations: 0,
            };
            let _ = handle.charge(t0, charge);
            prop_assert!(store.close(handle));
        }

        let now = t0.saturating_add(dt);
        let snapshot = store.ledgers();
        let restored = QuotaLedgerStore::restore(snapshot.clone());

        let mut expected_by_role: BTreeMap<String, Quota> = BTreeMap::new();
        for (agent, world) in &seen {
            prop_assert!(!restored.is_checked_out(agent, world));
            let s_orig = store.spend_for_agent(agent, world, now);
            let s_rest = restored.spend_for_agent(agent, world, now);
            prop_assert_eq!(s_orig, s_rest);
            if let (Some(ledger), Some(spend)) = (restored.get(agent, world), s_rest) {
                // Quota::add is pub(crate) on current main; accumulate
                // field-wise through the public fields instead.
                let entry = expected_by_role.entry(ledger.role().to_owned()).or_default();
                entry.frames += spend.frames;
                entry.tool_calls += spend.tool_calls;
                entry.program_invocations += spend.program_invocations;
            }
        }

        prop_assert_eq!(restored.spend_by_role(now), expected_by_role.clone());
        let mut standalone_ledgers = snapshot;
        prop_assert_eq!(spend_by_role(&mut standalone_ledgers, now), expected_by_role);
    }

    // 9. Cross-module bridge: classified query + Level-5 fetch + agent quota ledger gate.
    #[test]
    fn xmod_classified_fetch_and_agent_quota_gate_bridge(
        graph_byte in any::<u8>(),
        sensitivity in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        allow_graph in any::<bool>(),
        allow_host in any::<bool>(),
        budget_calls in 0_u64..=3,
        ttl in 10_u64..=1_000,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let mut catalogue = HashMap::new();
        catalogue.insert(graph, sensitivity);
        let mut allowed = BTreeSet::new();
        if allow_graph {
            allowed.insert(*graph.as_bytes());
        }
        let authority = StaticAuthority {
            allowed,
            generation: 42,
        };
        let query_policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &catalogue,
            clearance,
            origin,
        };

        let fetch_rules = if allow_host {
            vec![arb_rule("data.example.com", "/v1", 256, Some(ttl))]
        } else {
            Vec::new()
        };
        let fetch_policy = match FetchPolicy::new(fetch_rules) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("fetch policy failed: {err}"))),
        };

        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget_calls,
                program_invocations: 0,
            },
            replenishment: None,
        };
        let mut ledger = AgentQuotaLedger::open([graph_byte; 32], "bridge-world", "fetcher", class, 100);
        let call_cost = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };
        let url = "https://data.example.com/v1/item";

        let graph_ok = query_policy.may_read(&graph);
        let fetch_res = fetch_policy.admit("GET", url);
        let quota_ok = ledger.can_admit(100, call_cost);

        let mut store = RecordingStore::new();
        let composite_ok = if graph_ok {
            if let Ok(rule) = fetch_res {
                if ledger.charge(100, call_cost).is_ok() {
                    store.record(rule, "GET", url, 200, b"payload", 1000).is_ok()
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };

        prop_assert_eq!(composite_ok, graph_ok && fetch_res.is_ok() && quota_ok);
        if composite_ok {
            prop_assert_eq!(ledger.spend_at(100).tool_calls, 1);
            prop_assert_eq!(store.body_count(), 1);
        } else {
            prop_assert_eq!(ledger.spend_at(100).tool_calls, 0);
            prop_assert_eq!(store.body_count(), 0);
        }
    }
}

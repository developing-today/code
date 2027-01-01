//! Defensive offline-replay verification tests for `id_sync::discovery_join`
//! (Refs #15646, #18843).
//!
//! Exercises subscribed-registry isolation and subscription-order preservation,
//! duplicate-registry first-list-wins shadowing, sequence supersession and
//! equal-seq tie-breaking across invite and registry layers, fail-closed
//! rejection of expired/forged/unlisted-in-registry announcements, relay-required
//! route enforcement and disclosure invariants, `FactsState` mismatch/absent/
//! unbound/forged-signature handling under `facts_required`, `SignedWorldFacts`
//! expiry boundary behavior, and fail-closed rejection of `Subject::Program`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};

use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinPlan, JoinRoute, client_resolver, facts_state,
    plan_join, route_for,
};
use id_sync::discovery_resolver::{Layer, Outcome};
use id_sync::registry::{Registry, SignedRegistryList};

const NOW: u64 = 1_763_500_000;
const RELAY_A: &str = "https://relay-a.example";
const RELAY_B: &str = "https://relay-b.example";

fn world_key() -> SigningKey {
    SigningKey::from_bytes(&[17; 32])
}

fn world_id() -> [u8; 32] {
    world_key().verifying_key().to_bytes()
}

fn operator_key() -> SigningKey {
    SigningKey::from_bytes(&[23; 32])
}

fn sign_announcement(
    seq: u64,
    visibility: Visibility,
    relay: Option<&str>,
    expires_at: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = world_key();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: world_id(),
            name: "Anchor".to_owned(),
            description: "offline replay verification world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [31; 32],
                relay: relay.map(str::to_owned),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW - 120,
            expires_at,
            seq,
            facts_hash,
        },
    )
    .expect("sign announcement")
}

fn make_registry(seed: u8, listed: Option<SignedAnnouncement>) -> SignedRegistryList {
    let mut reg = Registry::new(SigningKey::from_bytes(&[seed; 32]), "test-registry")
        .expect("create registry");
    if let Some(ann) = listed {
        reg.include(ann, NOW - 60).expect("include announcement");
    }
    reg.publish(NOW - 30).expect("publish registry")
}

fn make_facts(world: &str, expires_at: Option<u64>) -> SignedWorldFacts {
    let key = operator_key();
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch: 1,
            ruleset: "anchor-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "aa".repeat(32),
            issued_at: NOW - 120,
            expires_at,
        },
        &key,
    )
}

struct EmptyHttp;

impl BridgeHttp for EmptyHttp {
    fn request(
        &mut self,
        _request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        std::future::ready(Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }))
    }
}

fn run_plan(
    config: &ClientDiscoveryConfig,
    fetched: Vec<SignedRegistryList>,
    invite: Option<SignedAnnouncement>,
    facts: Option<SignedWorldFacts>,
    now: u64,
) -> Result<JoinPlan> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build runtime")
        .block_on(plan_join(
            config,
            None,
            fetched,
            &mut EmptyHttp,
            &world_id(),
            invite,
            facts,
            now,
        ))
}

#[test]
fn offline_replay_subscription_order_and_unsubscribed_registry_isolation() {
    let ann_a = sign_announcement(2, Visibility::Listed, Some(RELAY_A), NOW + 3_600, None);
    let ann_b = sign_announcement(2, Visibility::Listed, Some(RELAY_B), NOW + 3_600, None);
    let ann_rogue = sign_announcement(99, Visibility::Listed, Some(RELAY_B), NOW + 3_600, None);

    let reg_a = make_registry(1, Some(ann_a.clone()));
    let reg_b = make_registry(2, Some(ann_b.clone()));
    let reg_unsubscribed = make_registry(3, Some(ann_rogue));

    let mut config = ClientDiscoveryConfig::fresh_self_host();
    config.subscribe(reg_a.list.registry_key);
    config.subscribe(reg_b.list.registry_key);

    // Feed fetched lists in reverse/shuffled order with an unsubscribed high-seq list first.
    let resolver = client_resolver(
        &config,
        None,
        vec![reg_unsubscribed.clone(), reg_b.clone(), reg_a.clone()],
    );
    assert_eq!(resolver.registries().len(), 2);
    assert_eq!(
        resolver.registries()[0].list.registry_key,
        reg_a.list.registry_key
    );
    assert_eq!(
        resolver.registries()[1].list.registry_key,
        reg_b.list.registry_key
    );

    // Unsubscribed seq=99 registry must never supersede subscribed seq=2 registries.
    let plan = run_plan(
        &config,
        vec![reg_unsubscribed, reg_b.clone(), reg_a.clone()],
        None,
        None,
        NOW,
    )
    .expect("plan join");
    // Equal seq (2) on both subscribed registries: arbitrate sorts offers
    // by Layer (discovery_resolver.rs:122), and Layer::Registry orders by
    // registry-key bytes, so reg_b's key ([129, 57, ..], seed 2) precedes
    // reg_a's ([138, 136, ..], seed 1) and wins the tie -- not subscription
    // order (production test on_equal_seq_the_earlier_layer_wins_whatever_
    // the_offer_order, discovery_resolver.rs:609). Subscription order is
    // what resolver.registries() above preserves.
    assert_eq!(
        plan.resolution.layer,
        Layer::Registry(reg_b.list.registry_key)
    );
    assert_eq!(plan.resolution.announcement, ann_b);
}

#[test]
fn offline_replay_duplicate_registry_first_wins_shadowing_behavior() {
    // Documents current client_resolver first-match behavior (position + swap_remove):
    // when fetched contains two lists for the same subscribed registry key, the first
    // entry is retained and the later higher-seq list is dropped.
    let stale = sign_announcement(1, Visibility::Listed, Some(RELAY_A), NOW + 3_600, None);
    let fresh = sign_announcement(9, Visibility::Listed, Some(RELAY_B), NOW + 3_600, None);

    let list_stale = make_registry(4, Some(stale.clone()));
    let list_fresh = make_registry(4, Some(fresh));
    assert_eq!(list_stale.list.registry_key, list_fresh.list.registry_key);

    let config = ClientDiscoveryConfig::hosted_with_curated(list_stale.list.registry_key);
    let resolver = client_resolver(&config, None, vec![list_stale.clone(), list_fresh.clone()]);
    assert_eq!(resolver.registries().len(), 1);
    assert_eq!(resolver.registries()[0], list_stale);

    let plan = run_plan(&config, vec![list_stale, list_fresh], None, None, NOW).expect("plan join");
    assert_eq!(plan.resolution.announcement, stale);
}

#[test]
fn offline_replay_sequence_supersession_and_tie_break_determinism() {
    let ann_seq3 = sign_announcement(3, Visibility::Listed, Some(RELAY_A), NOW + 3_600, None);
    let ann_seq7 = sign_announcement(7, Visibility::Listed, Some(RELAY_B), NOW + 3_600, None);

    // Higher-seq registry supersedes lower-seq invite.
    let reg_high = make_registry(5, Some(ann_seq7.clone()));
    let config = ClientDiscoveryConfig::hosted_with_curated(reg_high.list.registry_key);
    let plan_reg_wins = run_plan(
        &config,
        vec![reg_high.clone()],
        Some(ann_seq3.clone()),
        None,
        NOW,
    )
    .expect("registry supersedes invite");
    assert_eq!(
        plan_reg_wins.resolution.layer,
        Layer::Registry(reg_high.list.registry_key)
    );
    assert_eq!(plan_reg_wins.resolution.announcement, ann_seq7);
    assert_eq!(
        plan_reg_wins.resolution.considered[0],
        (Layer::Invite, Outcome::Superseded { seq: 3 })
    );

    // Higher-seq invite supersedes lower-seq registry.
    let reg_low = make_registry(5, Some(ann_seq3.clone()));
    let plan_invite_wins = run_plan(
        &config,
        vec![reg_low.clone()],
        Some(ann_seq7.clone()),
        None,
        NOW,
    )
    .expect("invite supersedes registry");
    assert_eq!(plan_invite_wins.resolution.layer, Layer::Invite);
    assert_eq!(plan_invite_wins.resolution.announcement, ann_seq7);

    // Equal-seq tie-break prefers Layer::Invite deterministically.
    let plan_tie =
        run_plan(&config, vec![reg_low], Some(ann_seq3.clone()), None, NOW).expect("equal-seq tie");
    assert_eq!(plan_tie.resolution.layer, Layer::Invite);
    assert_eq!(plan_tie.resolution.announcement, ann_seq3);
}

#[test]
fn offline_replay_expired_and_forged_announcements_fail_closed_without_superseding() {
    let valid_low = sign_announcement(2, Visibility::Listed, Some(RELAY_A), NOW + 3_600, None);
    let expired_high = sign_announcement(50, Visibility::Listed, Some(RELAY_B), NOW, None);
    let mut forged_high =
        sign_announcement(60, Visibility::Listed, Some(RELAY_B), NOW + 3_600, None);
    forged_high.signature = [0; 64];

    let reg_valid = make_registry(6, Some(valid_low.clone()));
    let config = ClientDiscoveryConfig::hosted_with_curated(reg_valid.list.registry_key);

    // Expired invite with seq=50 cannot supersede valid registry seq=2.
    let plan_after_expired = run_plan(
        &config,
        vec![reg_valid.clone()],
        Some(expired_high.clone()),
        None,
        NOW,
    )
    .expect("fallback to valid registry on expired invite");
    assert_eq!(plan_after_expired.resolution.announcement, valid_low);
    // An expired announcement that was served is Refused, not Failed:
    // arbitrate maps a check() failure on Offer::Announcement to
    // Outcome::Refused (discovery_resolver.rs:131-132); Failed is only
    // for Offer::Failed (a layer that could not be asked, :129).
    assert!(matches!(
        plan_after_expired.resolution.considered[0].1,
        Outcome::Refused(_)
    ));

    // Forged invite with seq=60 cannot supersede valid registry seq=2.
    let plan_after_forged = run_plan(
        &config,
        vec![reg_valid],
        Some(forged_high.clone()),
        None,
        NOW,
    )
    .expect("fallback to valid registry on forged invite");
    assert_eq!(plan_after_forged.resolution.announcement, valid_low);

    // With no valid layer remaining, expired or forged invites fail closed.
    let empty_cfg = ClientDiscoveryConfig::fresh_self_host();
    assert!(run_plan(&empty_cfg, Vec::new(), Some(expired_high), None, NOW).is_err());
    assert!(run_plan(&empty_cfg, Vec::new(), Some(forged_high), None, NOW).is_err());
}

#[test]
fn offline_replay_relay_required_fail_closed_and_direct_disclosure_invariants() {
    let mut strict = ClientDiscoveryConfig::fresh_self_host();
    strict.relay_required = true;

    let ok_relay = route_for(&strict, Some(RELAY_A)).expect("relay-only route");
    assert_eq!(
        ok_relay,
        JoinRoute::RelayOnly {
            relay: RELAY_A.to_owned(),
        }
    );
    assert!(!ok_relay.opens_direct());
    assert_eq!(ok_relay.disclosure(), RELAY_REQUIRED_DISCLOSURE);

    // Missing relay must fail closed under relay_required.
    let err = route_for(&strict, None).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("relay-required"), "{msg}");

    // Current behavior lockdown: empty relay string is not rejected by route_for.
    let empty_relay = route_for(&strict, Some("")).expect("empty relay currently accepted");
    assert_eq!(
        empty_relay,
        JoinRoute::RelayOnly {
            relay: String::new(),
        }
    );

    // Direct-allowed mode warns about IP exposure regardless of optional relay hint.
    let direct_cfg = ClientDiscoveryConfig::fresh_self_host();
    let direct_no_relay = route_for(&direct_cfg, None).expect("direct without relay");
    assert!(direct_no_relay.opens_direct());
    assert_eq!(direct_no_relay.disclosure(), DIRECT_DISCLOSURE);
    let direct_with_relay = route_for(&direct_cfg, Some(RELAY_A)).expect("direct with relay");
    assert!(direct_with_relay.opens_direct());
    assert_eq!(direct_with_relay.disclosure(), DIRECT_DISCLOSURE);
}

#[test]
fn offline_replay_facts_state_unbound_digest_mismatch_and_forged_signature() {
    let valid_facts = make_facts("Anchor", Some(NOW + 3_600));
    let other_facts = make_facts("Decoy", Some(NOW + 3_600));
    let mut forged_facts = valid_facts.clone();
    forged_facts.signature = [0; 64];

    // 1. Absent facts always yields Absent even when announcement binds a hash.
    let bound_ann = sign_announcement(
        1,
        Visibility::Unlisted,
        Some(RELAY_A),
        NOW + 3_600,
        Some(valid_facts.facts.digest_bytes()),
    );
    let absent = facts_state(&bound_ann.announcement, None);
    assert_eq!(absent, FactsState::Absent);
    assert!(!absent.is_verified());
    assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

    // 2. Announcement without facts_hash + valid signed record yields Mismatched (never Verified).
    let unbound_ann = sign_announcement(1, Visibility::Unlisted, Some(RELAY_A), NOW + 3_600, None);
    let unbound_state = facts_state(&unbound_ann.announcement, Some(&valid_facts));
    assert_eq!(unbound_state, FactsState::Mismatched(valid_facts.clone()));
    assert!(!unbound_state.is_verified());
    assert_eq!(unbound_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);

    // 3. Digest mismatch and forged signature both yield Mismatched.
    assert_eq!(
        facts_state(&bound_ann.announcement, Some(&other_facts)),
        FactsState::Mismatched(other_facts)
    );
    assert_eq!(
        facts_state(&bound_ann.announcement, Some(&forged_facts)),
        FactsState::Mismatched(forged_facts)
    );

    // 4. facts_required rejects unbound announcement even with valid SignedWorldFacts.
    let mut cfg = ClientDiscoveryConfig::fresh_self_host();
    cfg.facts_required = true;
    let err = run_plan(
        &cfg,
        Vec::new(),
        Some(unbound_ann),
        Some(valid_facts.clone()),
        NOW,
    )
    .unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("facts-required"), "{msg}");

    // 5. Bound hash + valid signature succeeds under facts_required.
    let verified = run_plan(
        &cfg,
        Vec::new(),
        Some(bound_ann),
        Some(valid_facts.clone()),
        NOW,
    )
    .expect("verified facts join");
    assert_eq!(verified.facts, FactsState::Verified(valid_facts));
    assert_eq!(verified.facts.disclosure(), FACTS_VERIFIED_DISCLOSURE);
}

#[test]
fn offline_replay_facts_expiry_not_enforced_by_facts_state_lockdown() {
    // Documents current behavior: facts_state checks bound digest + operator signature
    // without comparing SignedWorldFacts::facts.expires_at against now.
    let expired_facts = make_facts("Anchor", Some(NOW - 1));
    let live_invite = sign_announcement(
        1,
        Visibility::Unlisted,
        Some(RELAY_A),
        NOW + 3_600,
        Some(expired_facts.facts.digest_bytes()),
    );
    assert_eq!(
        facts_state(&live_invite.announcement, Some(&expired_facts)),
        FactsState::Verified(expired_facts.clone())
    );

    let mut cfg = ClientDiscoveryConfig::fresh_self_host();
    cfg.facts_required = true;
    let plan = run_plan(
        &cfg,
        Vec::new(),
        Some(live_invite),
        Some(expired_facts),
        NOW,
    )
    .expect("expired facts currently accepted when announcement is live");
    assert!(plan.facts.is_verified());
}

#[test]
fn offline_replay_program_subject_rejected_even_with_valid_signature_and_facts() {
    let valid_facts = make_facts("Anchor", Some(NOW + 3_600));
    let key = world_key();
    let program_ann = SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: world_id(),
            name: "AnchorProgram".to_owned(),
            description: "program subject".to_owned(),
            subject: Subject::Program {
                content_hash: [9; 32],
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash: Some(valid_facts.facts.digest_bytes()),
        },
    )
    .expect("sign program announcement");

    let mut cfg = ClientDiscoveryConfig::fresh_self_host();
    cfg.facts_required = true;
    let err = run_plan(&cfg, Vec::new(), Some(program_ann), Some(valid_facts), NOW).unwrap_err();
    let msg = format!("{err:#}");
    assert!(msg.contains("program"), "{msg}");
}

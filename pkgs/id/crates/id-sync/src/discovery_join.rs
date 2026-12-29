//! The world join path (#15646): a client's discovery settings
//! applied to the resolver and then to the connection.
//!
//! [`crate::discovery_client`] holds the settings and
//! [`crate::discovery_resolver`] finds a world's freshest valid
//! announcement. This module joins the two in the order design #6287
//! §§5–7 sets, so the settings hold at the join itself and not only
//! where they are stored:
//!
//! 1. **Which registries.** Only the registries the client subscribes
//!    to are asked, in the order the operator added them. A fetched
//!    list from any other registry is dropped, so a fresh self-host,
//!    which follows none, resolves from the invite link and pkarr
//!    alone until its operator chooses a registry (§5).
//! 2. **Which layers.** The resolver asks the invite link, then pkarr,
//!    then those registries, and keeps the freshest valid answer
//!    (§6). A private world has no announcement anywhere, so only its
//!    invite link finds it; a registry that lists an unlisted world
//!    anyway is refused by the resolver.
//! 3. **How to connect.** The chosen announcement names the host's
//!    node and, optionally, a relay hint. A client in relay-required
//!    mode connects only through that relay and never opens a direct
//!    connection; a world that publishes no relay cannot be joined in
//!    that mode, and the plan says so rather than falling back (§7).
//! 4. **What the world states about itself.** The announcement may
//!    bind a pre-join facts record by hash (#18843 step 3a, #18908).
//!    The plan states the facts outcome for the record the caller
//!    supplies — verified against the bound hash, present but not
//!    verifying, or absent — with the disclosure the client shows,
//!    including the explicit warning for a join without facts. A
//!    client that requires facts joins only on a verified record;
//!    fetching the record itself is step 3b's transport, not this
//!    module's.

use anyhow::{Result, bail};
use id_caps::world_facts::SignedWorldFacts;

use crate::announcement::{Announcement, SignedAnnouncement, Subject};
use crate::announcement_relay::RelaySinks;
use crate::bridge_http::BridgeHttp;
use crate::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
};
use crate::discovery_resolver::{Resolution, Resolver};
use crate::registry::SignedRegistryList;

/// How the client reaches the world's host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinRoute {
    /// Relay-required mode: only through this relay. The peer sees the
    /// relay's address, never the joiner's.
    RelayOnly {
        /// The relay the world's announcement names.
        relay: String,
    },
    /// Direct connections are allowed. The relay hint, when the world
    /// publishes one, is a fallback. A direct connection exposes the
    /// joiner's IP to the peer, which the client must say in its UI.
    DirectAllowed {
        /// The relay the world's announcement names, if any.
        relay: Option<String>,
    },
}

impl JoinRoute {
    /// Whether this route may open a direct (hole-punched) connection.
    #[must_use]
    pub const fn opens_direct(&self) -> bool {
        matches!(self, Self::DirectAllowed { .. })
    }

    /// The disclosure the client shows for this route: the
    /// relay-required text, or the warning that a direct connection
    /// exposes the joiner's IP to the peer.
    #[must_use]
    pub const fn disclosure(&self) -> &'static str {
        match self {
            Self::RelayOnly { .. } => RELAY_REQUIRED_DISCLOSURE,
            Self::DirectAllowed { .. } => DIRECT_DISCLOSURE,
        }
    }
}

/// The UI disclosure for a route that may connect directly (design §7).
pub const DIRECT_DISCLOSURE: &str = "Direct connections are on: the world's host can see your IP. Turn on relay-required to connect only via relay.";

/// The UI disclosure for a join whose facts record verified against
/// the announcement's bound hash (#18843 step 3a).
pub const FACTS_VERIFIED_DISCLOSURE: &str = "This world's pre-join facts record verified against its announcement: operator, ruleset, exercised capabilities and persistence policy are as stated in the record.";

/// The UI disclosure for a join offered a facts record that does not
/// verify against the announcement (#18843 step 3a): the digest does
/// not equal the bound `facts_hash`, or the operator signature does
/// not verify. The record must not be trusted as this world's facts.
pub const FACTS_MISMATCH_DISCLOSURE: &str = "Warning: the facts record supplied for this world does not verify against its announcement, so it cannot be trusted as this world's facts.";

/// The UI disclosure for a join with no verified facts record
/// (#18843 step 3a): the explicit no-facts warning. The world has
/// stated nothing checkable about its operator, ruleset, exercised
/// capabilities or persistence policy before the join.
pub const FACTS_ABSENT_DISCLOSURE: &str = "Warning: this world publishes no verified pre-join facts. Nothing checkable is known about its operator, ruleset, exercised capabilities or persistence policy before you join.";

/// The pre-join facts outcome of a planned join (#18843 step 3a):
/// what the client can state about the world before connecting,
/// checked against the `facts_hash` the announcement binds (#18908).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactsState {
    /// A record was supplied, its operator signature verifies, and
    /// its digest equals the announcement's `facts_hash`.
    Verified(SignedWorldFacts),
    /// A record was supplied but does not verify against the
    /// announcement: the digest differs from the bound `facts_hash`
    /// (or the announcement binds no hash), or the operator
    /// signature does not verify.
    Mismatched(SignedWorldFacts),
    /// No record was supplied, so nothing about the world is
    /// verified — whether or not the announcement binds a hash.
    Absent,
}

impl FactsState {
    /// Whether the join carries a verified facts record.
    #[must_use]
    pub const fn is_verified(&self) -> bool {
        matches!(self, Self::Verified(_))
    }

    /// The disclosure the client shows for this facts outcome: the
    /// verified statement, or the mismatch / no-facts warning.
    #[must_use]
    pub const fn disclosure(&self) -> &'static str {
        match self {
            Self::Verified(_) => FACTS_VERIFIED_DISCLOSURE,
            Self::Mismatched(_) => FACTS_MISMATCH_DISCLOSURE,
            Self::Absent => FACTS_ABSENT_DISCLOSURE,
        }
    }
}

/// The facts outcome for `announcement` and the record a caller
/// supplies for it, if any (#18843 step 3a). Pure: the record arrives
/// as an input, exactly as [`plan_join`] takes a fetched
/// [`SignedAnnouncement`] invite; how the record travels is step
/// 3b's transport decision, not this function's.
#[must_use]
pub fn facts_state(announcement: &Announcement, facts: Option<&SignedWorldFacts>) -> FactsState {
    let Some(record) = facts else {
        return FactsState::Absent;
    };
    let verified = announcement.facts_hash == Some(record.facts.digest_bytes())
        && record.verify_signature().is_ok();
    if verified {
        FactsState::Verified(record.clone())
    } else {
        FactsState::Mismatched(record.clone())
    }
}

/// Where a join goes: the resolved announcement, the host's node, and
/// the route the client's settings allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinPlan {
    /// The resolver's answer, with every layer's outcome.
    pub resolution: Resolution,
    /// The host's iroh node id, from the announcement.
    pub node_id: [u8; 32],
    /// How to reach it.
    pub route: JoinRoute,
    /// The pre-join facts outcome for the resolved announcement
    /// (#18843 step 3a).
    pub facts: FactsState,
}

/// The resolver a client's settings allow: `pkarr` relays (none skips
/// that layer) and, of the `fetched` registry lists, only those the
/// client subscribes to, in subscription order.
///
/// A list from a registry the client does not follow is dropped, and
/// so is a second list for the same registry; verify each list for
/// its registry key when it is fetched.
#[must_use]
pub fn client_resolver(
    config: &ClientDiscoveryConfig,
    pkarr: Option<RelaySinks>,
    fetched: Vec<SignedRegistryList>,
) -> Resolver {
    let mut fetched = fetched;
    let mut registries = Vec::with_capacity(config.subscribed_registries.len());
    for key in &config.subscribed_registries {
        if let Some(index) = fetched
            .iter()
            .position(|list| list.list.registry_key == *key)
        {
            registries.push(fetched.swap_remove(index));
        }
    }
    Resolver::new(pkarr, registries)
}

/// The route the client's settings allow to an announced endpoint.
///
/// # Errors
///
/// Fails in relay-required mode when the world names no relay, since
/// the only way left would be a direct connection.
pub fn route_for(config: &ClientDiscoveryConfig, relay: Option<&str>) -> Result<JoinRoute> {
    if direct_connections_allowed(config.relay_required) {
        return Ok(JoinRoute::DirectAllowed {
            relay: relay.map(str::to_owned),
        });
    }
    match relay {
        Some(relay) => Ok(JoinRoute::RelayOnly {
            relay: relay.to_owned(),
        }),
        None => bail!(
            "relay-required is on and this world publishes no relay, so joining it would need a direct connection"
        ),
    }
}

/// Plan a join of `world_id` under `config`.
///
/// Resolves through [`client_resolver`] (the invite link's
/// announcement first, if the client holds one), then picks the route
/// with [`route_for`] and the facts outcome with [`facts_state`] for
/// the `facts` record the caller supplies, if any.
///
/// # Errors
///
/// Fails when no allowed layer served a valid announcement, when the
/// announcement names a program rather than a world endpoint, when
/// relay-required mode leaves no route, or when the client requires
/// facts and the supplied record does not verify.
pub async fn plan_join<H: BridgeHttp>(
    config: &ClientDiscoveryConfig,
    pkarr: Option<RelaySinks>,
    fetched: Vec<SignedRegistryList>,
    http: &mut H,
    world_id: &[u8; 32],
    invite: Option<SignedAnnouncement>,
    facts: Option<SignedWorldFacts>,
    now: u64,
) -> Result<JoinPlan> {
    let resolver = client_resolver(config, pkarr, fetched);
    let resolution = resolver.resolve(http, world_id, invite, now).await?;
    let (node_id, route) = match &resolution.announcement.announcement.subject {
        Subject::Endpoint { node_id, relay } => (*node_id, route_for(config, relay.as_deref())?),
        Subject::Program { .. } => {
            bail!("the announcement names a program, not a world to join")
        }
    };
    let facts = facts_state(&resolution.announcement.announcement, facts.as_ref());
    if config.facts_required && !facts.is_verified() {
        bail!(
            "facts-required is on and this world has no verified pre-join facts record: {}",
            facts.disclosure()
        );
    }
    Ok(JoinPlan {
        resolution,
        node_id,
        route,
        facts,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::announcement::{Announcement, Occupancy, Visibility};
    use crate::bridge_http::{HttpRequest, HttpResponse};
    use crate::discovery_resolver::{Layer, Outcome};
    use crate::registry::Registry;

    const NOW: u64 = 1_763_500_000;
    const RELAY: &str = "https://relay.example";

    fn world_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn world_id() -> [u8; 32] {
        world_key().verifying_key().to_bytes()
    }

    fn announced(seq: u64, visibility: Visibility, relay: Option<&str>) -> SignedAnnouncement {
        let key = world_key();
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: world_id(),
                name: "Harbor".to_owned(),
                description: "a quiet world".to_owned(),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: relay.map(str::to_owned),
                },
                occupancy: Occupancy::HasRoom,
                tags: Vec::new(),
                visibility,
                issued_at: NOW - 60,
                expires_at: NOW + 3_600,
                seq,
                facts_hash: None,
            },
        )
        .unwrap()
    }

    fn registry(byte: u8, listed: Option<SignedAnnouncement>) -> SignedRegistryList {
        let mut registry =
            Registry::new(SigningKey::from_bytes(&[byte; 32]), "worlds we like").unwrap();
        if let Some(announcement) = listed {
            registry.include(announcement, NOW - 30).unwrap();
        }
        registry.publish(NOW - 10).unwrap()
    }

    /// Pkarr relays that hold nothing.
    struct EmptyRelays;

    impl BridgeHttp for EmptyRelays {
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

    fn relays() -> RelaySinks {
        RelaySinks::new(["https://pkarr.example"]).unwrap()
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn plan(
        config: &ClientDiscoveryConfig,
        fetched: Vec<SignedRegistryList>,
        invite: Option<SignedAnnouncement>,
    ) -> Result<JoinPlan> {
        plan_with_facts(config, fetched, invite, None)
    }

    fn plan_with_facts(
        config: &ClientDiscoveryConfig,
        fetched: Vec<SignedRegistryList>,
        invite: Option<SignedAnnouncement>,
        facts: Option<SignedWorldFacts>,
    ) -> Result<JoinPlan> {
        block_on(plan_join(
            config,
            Some(relays()),
            fetched,
            &mut EmptyRelays,
            &world_id(),
            invite,
            facts,
            NOW,
        ))
    }

    fn operator_key() -> SigningKey {
        SigningKey::from_bytes(&[11; 32])
    }

    /// A fabricated facts record for the test world, signed by its
    /// operator. Only signature + digest matter to the facts state;
    /// full record validation against a platform declaration is
    /// id-caps' own check, not the join plan's.
    fn facts_record(world: &str) -> SignedWorldFacts {
        use id_caps::declaration::ProviderIdentity;
        use id_caps::world_facts::{
            FACTS_HASH_ALGORITHM, PersistencePolicy, WORLD_FACTS_FORMAT_VERSION, WorldFacts,
        };

        let key = operator_key();
        SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: world.to_owned(),
                operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
                epoch: 1,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: NOW - 60,
                expires_at: None,
            },
            &key,
        )
    }

    fn announced_with_facts_hash(facts_hash: Option<[u8; 32]>) -> SignedAnnouncement {
        let key = world_key();
        SignedAnnouncement::sign(
            &key,
            Announcement {
                facts_hash,
                ..announced(1, Visibility::Unlisted, Some(RELAY)).announcement
            },
        )
        .unwrap()
    }

    #[test]
    fn a_fresh_self_host_follows_no_registry_until_its_operator_chooses_one() {
        let listed = announced(4, Visibility::Listed, Some(RELAY));
        let curated = registry(1, Some(listed.clone()));
        let mut config = ClientDiscoveryConfig::fresh_self_host();

        // The list is at hand, but nothing follows it: only the invite
        // link and pkarr are asked, and neither knows this world.
        let curated_layer = Layer::Registry(curated.list.registry_key).to_string();
        let error = format!(
            "{:#}",
            plan(&config, vec![curated.clone()], None).unwrap_err()
        );
        assert!(error.contains("pkarr"), "{error}");
        assert!(!error.contains(&curated_layer), "{error}");

        config.subscribe(curated.list.registry_key);
        let joined = plan(&config, vec![curated.clone()], None).unwrap();
        assert_eq!(
            joined.resolution.layer,
            Layer::Registry(curated.list.registry_key)
        );
        assert_eq!(joined.resolution.announcement, listed);
        assert_eq!(joined.node_id, [8; 32]);
    }

    #[test]
    fn only_subscribed_registries_are_asked_in_subscription_order() {
        let listed = announced(4, Visibility::Listed, None);
        let followed = registry(2, Some(listed.clone()));
        let ignored = registry(3, Some(listed));
        let config = ClientDiscoveryConfig::hosted_with_curated(followed.list.registry_key);
        let resolver = client_resolver(
            &config,
            None,
            vec![ignored, followed.clone(), followed.clone()],
        );
        assert_eq!(resolver.registries(), std::slice::from_ref(&followed));
    }

    #[test]
    fn a_private_world_is_undiscoverable_by_every_layer() {
        // A private world has no announcement: pkarr has nothing, and
        // an honest registry can't list what was never announced.
        let config =
            ClientDiscoveryConfig::hosted_with_curated(registry(1, None).list.registry_key);
        let error = plan(&config, vec![registry(1, None)], None).unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("pkarr"), "{message}");
        assert!(message.contains("registry"), "{message}");

        // Its invite link carries the announcement, exactly, and that
        // is the one way in.
        let invite = announced(1, Visibility::Unlisted, Some(RELAY));
        let joined = plan(&config, vec![registry(1, None)], Some(invite.clone())).unwrap();
        assert_eq!(joined.resolution.layer, Layer::Invite);
        assert_eq!(joined.resolution.announcement, invite);
    }

    #[test]
    fn a_registry_that_lists_an_unlisted_world_is_refused() {
        // A registry refuses an unlisted announcement at inclusion, so
        // forge the entry into a published list.
        let mut rogue = registry(4, Some(announced(2, Visibility::Listed, None)));
        rogue.list.entries[0].announcement = announced(3, Visibility::Unlisted, None);
        let config = ClientDiscoveryConfig::hosted_with_curated(rogue.list.registry_key);
        let error = plan(&config, vec![rogue.clone()], None).unwrap_err();
        assert!(
            format!("{error:#}").contains("a registry listed a world that is not listed"),
            "{error:#}"
        );
        let browse = crate::discovery_resolver::search(std::slice::from_ref(&rogue), "", NOW);
        assert!(browse.is_empty());
    }

    #[test]
    fn browse_expiry_does_not_disclose_an_invite_or_enable_a_direct_route() {
        let make_world = |seed: u8, visibility, expires_at| {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let mut fields = announced(1, visibility, Some(RELAY)).announcement;
            fields.world_id = key.verifying_key().to_bytes();
            fields.expires_at = expires_at;
            SignedAnnouncement::sign(&key, fields).unwrap()
        };
        let expiry = NOW + 30;
        let invite = make_world(7, Visibility::Unlisted, NOW + 3_600);
        let unlisted = make_world(9, Visibility::Unlisted, NOW + 3_600);
        let listed = make_world(10, Visibility::Listed, expiry);
        let listed_id = listed.announcement.world_id;

        let mut curated = Registry::new(SigningKey::from_bytes(&[1; 32]), "curated").unwrap();
        assert!(curated.include(unlisted, NOW - 30).is_err());
        curated.include(listed, NOW - 30).unwrap();
        let list = curated.publish(NOW - 10).unwrap();
        let mut config = ClientDiscoveryConfig::hosted_with_curated(list.list.registry_key);
        config.relay_required = true;
        let resolver = client_resolver(&config, None, vec![list.clone()]);

        // All three names match the query, but only the live listed
        // world appears. Its exact expiry removes the last browse row.
        let before = crate::discovery_resolver::search(resolver.registries(), "harbor", expiry - 1);
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].announcement.announcement.world_id, listed_id);
        assert!(crate::discovery_resolver::search(resolver.registries(), "", expiry).is_empty());

        let invite_id = invite.announcement.world_id;
        let joined = block_on(plan_join(
            &config,
            None,
            vec![list],
            &mut EmptyRelays,
            &invite_id,
            Some(invite),
            None,
            expiry,
        ))
        .unwrap();
        assert_eq!(joined.resolution.layer, Layer::Invite);
        assert_eq!(
            joined.route,
            JoinRoute::RelayOnly {
                relay: RELAY.to_owned()
            }
        );
        assert!(!joined.route.opens_direct());
    }

    #[test]
    fn relay_required_never_opens_a_direct_connection() {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = true;

        let with_relay = announced(1, Visibility::Unlisted, Some(RELAY));
        let joined = plan(&config, Vec::new(), Some(with_relay)).unwrap();
        assert_eq!(
            joined.route,
            JoinRoute::RelayOnly {
                relay: RELAY.to_owned()
            }
        );
        assert!(!joined.route.opens_direct());
        assert_eq!(joined.route.disclosure(), RELAY_REQUIRED_DISCLOSURE);

        // No relay to go through: the join is refused, not sent direct.
        let no_relay = announced(1, Visibility::Unlisted, None);
        let error = plan(&config, Vec::new(), Some(no_relay.clone())).unwrap_err();
        assert!(error.to_string().contains("relay-required"), "{error:#}");

        // The same world with relay-required off may connect directly,
        // and the client is told what that exposes.
        config.relay_required = false;
        let direct = plan(&config, Vec::new(), Some(no_relay)).unwrap();
        assert_eq!(direct.route, JoinRoute::DirectAllowed { relay: None });
        assert!(direct.route.opens_direct());
        assert!(direct.route.disclosure().contains("IP"));
    }

    #[test]
    fn a_program_announcement_is_not_a_world_to_join() {
        let key = world_key();
        let program = SignedAnnouncement::sign(
            &key,
            Announcement {
                subject: Subject::Program {
                    content_hash: [5; 32],
                },
                ..announced(1, Visibility::Unlisted, None).announcement
            },
        )
        .unwrap();
        let error = plan(
            &ClientDiscoveryConfig::fresh_self_host(),
            Vec::new(),
            Some(program),
        )
        .unwrap_err();
        assert!(error.to_string().contains("program"), "{error:#}");
    }

    #[test]
    fn a_facts_record_matching_the_announced_hash_verifies() {
        let record = facts_record("Harbor");
        let invite = announced_with_facts_hash(Some(record.facts.digest_bytes()));
        let joined = plan_with_facts(
            &ClientDiscoveryConfig::fresh_self_host(),
            Vec::new(),
            Some(invite),
            Some(record.clone()),
        )
        .unwrap();
        assert_eq!(joined.facts, FactsState::Verified(record));
        assert!(joined.facts.is_verified());
        assert_eq!(joined.facts.disclosure(), FACTS_VERIFIED_DISCLOSURE);
    }

    #[test]
    fn a_facts_record_that_does_not_match_the_announced_hash_is_mismatched() {
        let record = facts_record("Harbor");
        let other = facts_record("Other");
        let invite = announced_with_facts_hash(Some(other.facts.digest_bytes()));
        let joined = plan_with_facts(
            &ClientDiscoveryConfig::fresh_self_host(),
            Vec::new(),
            Some(invite),
            Some(record.clone()),
        )
        .unwrap();
        assert_eq!(joined.facts, FactsState::Mismatched(record));
        assert!(!joined.facts.is_verified());
        assert_eq!(joined.facts.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // A record whose operator signature does not verify is a
        // mismatch too, even when its digest matches the hash.
        let mut forged = facts_record("Harbor");
        forged.signature = [0; 64];
        let invite = announced_with_facts_hash(Some(forged.facts.digest_bytes()));
        let joined = plan_with_facts(
            &ClientDiscoveryConfig::fresh_self_host(),
            Vec::new(),
            Some(invite),
            Some(forged.clone()),
        )
        .unwrap();
        assert_eq!(joined.facts, FactsState::Mismatched(forged));
    }

    #[test]
    fn no_facts_record_is_absent_and_carries_the_no_facts_warning() {
        let invite = announced_with_facts_hash(Some(facts_record("Harbor").facts.digest_bytes()));
        let joined = plan(
            &ClientDiscoveryConfig::fresh_self_host(),
            Vec::new(),
            Some(invite),
        )
        .unwrap();
        assert_eq!(joined.facts, FactsState::Absent);
        assert!(
            joined
                .facts
                .disclosure()
                .contains("no verified pre-join facts")
        );
    }

    #[test]
    fn facts_required_joins_only_on_a_verified_record() {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.facts_required = true;

        // Absent: refused, not warned-and-allowed.
        let invite = announced_with_facts_hash(Some(facts_record("Harbor").facts.digest_bytes()));
        let error = plan(&config, Vec::new(), Some(invite.clone())).unwrap_err();
        assert!(error.to_string().contains("facts-required"), "{error:#}");

        // Mismatched: refused too.
        let invite = announced_with_facts_hash(Some(facts_record("Harbor").facts.digest_bytes()));
        let error = plan_with_facts(
            &config,
            Vec::new(),
            Some(invite),
            Some(facts_record("Other")),
        )
        .unwrap_err();
        assert!(error.to_string().contains("facts-required"), "{error:#}");

        // Verified: the join plans.
        let record = facts_record("Harbor");
        let invite = announced_with_facts_hash(Some(record.facts.digest_bytes()));
        let joined = plan_with_facts(&config, Vec::new(), Some(invite), Some(record)).unwrap();
        assert!(joined.facts.is_verified());
    }

    #[test]
    fn every_layer_outcome_is_kept_on_the_plan() {
        let listed = announced(4, Visibility::Listed, Some(RELAY));
        let followed = registry(1, Some(listed));
        let config = ClientDiscoveryConfig::hosted_with_curated(followed.list.registry_key);
        let joined = plan(
            &config,
            vec![followed],
            Some(announced(3, Visibility::Listed, Some(RELAY))),
        )
        .unwrap();
        assert_eq!(
            joined.resolution.considered[0],
            (Layer::Invite, Outcome::Superseded { seq: 3 })
        );
        assert!(matches!(
            joined.resolution.considered[1].1,
            Outcome::Failed(_) | Outcome::Absent
        ));
        assert_eq!(joined.resolution.considered[2].1, Outcome::Chosen);
    }
}

//! Who may pull a world's events from this server (P6.5, decision 11).
//!
//! The policy is a local serving rule. It decides what this server sends, and a peer never sees
//! it. Nothing here goes on the wire, so two servers with different policies still sync.
//!
//! - **Open** (the default): any peer may pull the world's events. That is how sync works today.
//! - **Members**: a peer may pull only while it is a current member of the world. Membership is
//!   read when each session starts, so a removed member is refused on the next pull.
//!
//! A [`PullGate`] binds a policy to one world and to the membership it is checked against. The
//! sync sessions check the gate before any event is sent. A refused peer gets no event, and the
//! refusal is clean. An open gate never reads membership.
//!
//! A gate may also carry the operator block list ([`id_store::event_types::BlockList`], #2245):
//! a peer blocked by key is refused under every policy, and a gate whose world's name is a
//! blocked topic tag serves nothing. The blocks compose with the policy — they only ever
//! narrow it. Without a list attached, a gate behaves exactly as it did before the list
//! existed. The list is read on each check, so a block or an unblock lands on the next
//! session, as a membership removal does.
//!
//! This is a config setting, not a protocol rule. The policy belongs with the world's policy. The
//! server config's `[policy]` table parses it (`id::server_config::ServerConfig::pull_policy`),
//! and `id serve` builds its live event-sync gate from that value
//! (`id::event_sync::gate`); the node's own event store is not a world and has no membership
//! source, so `members` there refuses every pull rather than serving open. Blobs are not
//! governed here. The blob gate (`id::blob_gate`) still requires membership to fetch, whatever
//! this policy says. Authorized pull is advisory: it stops an honest server from serving a
//! non-member. It does not stop re-serving, recall copies, or hide metadata.

use std::sync::Arc;

use iroh_base::EndpointId;

use crate::world_access::WorldAccess;
use id_store::event_types::{BlockList, BlockLookup};

/// Who may pull a world's events from this server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullPolicy {
    /// Any peer may pull. The default, and today's behaviour.
    #[default]
    Open,
    /// Only a current member of the world may pull.
    Members,
}

impl PullPolicy {
    /// Whether `peer` may pull the events of `world`. Only [`PullPolicy::Members`] reads `access`,
    /// and it reads it on each call, so a removal is seen by the next call.
    pub fn admits(self, access: &dyn WorldAccess, world: &str, peer: &EndpointId) -> bool {
        match self {
            Self::Open => true,
            Self::Members => access.is_current_member(world, peer),
        }
    }

    /// Whether this policy allows any peer to pull.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }

    /// Whether this policy restricts pulls to current world members.
    #[must_use]
    pub const fn is_members(self) -> bool {
        matches!(self, Self::Members)
    }

    /// Stable lowercase label for configuration and metrics (`"open"` or `"members"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Members => "members",
        }
    }
}

/// A policy bound to one world, and the membership it is checked against.
#[derive(Clone)]
pub struct PullGate {
    policy: PullPolicy,
    world: String,
    access: Arc<dyn WorldAccess>,
    /// The operator block list, when the gate's owner attached one
    /// ([`PullGate::with_blocks`]). Read on each check.
    blocks: Option<Arc<dyn BlockList>>,
}

impl PullGate {
    /// A gate for `world` under `policy`. `access` answers membership at the time of each check.
    /// No operator block list is attached; [`PullGate::with_blocks`] adds one.
    #[must_use]
    pub fn new<A: WorldAccess>(
        policy: PullPolicy,
        world: impl Into<String>,
        access: Arc<A>,
    ) -> Self {
        Self {
            policy,
            world: world.into(),
            access,
            blocks: None,
        }
    }

    /// Attaches the operator block list (#2245): a peer blocked by key is
    /// refused under every policy, and a gate whose world's name is a
    /// blocked topic tag serves nothing. The list is consulted live, so a
    /// block added after the gate was built is seen by the next check.
    #[must_use]
    pub fn with_blocks(mut self, blocks: Arc<dyn BlockList>) -> Self {
        self.blocks = Some(blocks);
        self
    }

    /// The world this gate serves.
    #[must_use]
    pub fn world(&self) -> &str {
        &self.world
    }

    /// The pull policy configured on this gate.
    #[must_use]
    pub const fn policy(&self) -> PullPolicy {
        self.policy
    }

    /// Whether an operator block list is attached to this gate.
    #[must_use]
    pub fn has_blocks(&self) -> bool {
        self.blocks.is_some()
    }

    /// Whether this gate's world name is currently blocked as a topic tag.
    #[must_use]
    pub fn world_blocked(&self) -> bool {
        self.topic_tag_blocked(self.world.as_bytes())
    }

    /// Whether the operator block list blocks `peer` by key. False when
    /// no list is attached, and false when the lookup cannot answer
    /// (the fail-open bool seam; see [`PullGate::peer_lookup`]).
    #[must_use]
    pub fn peer_blocked(&self, peer: &EndpointId) -> bool {
        self.peer_lookup(peer)
            .is_some_and(|lookup| lookup.is_blocked())
    }

    /// The block list's distinguishing answer for `peer` (#8750):
    /// `None` when no list is attached, otherwise the lookup itself,
    /// with a failed lookup preserved as
    /// [`BlockLookup::Indeterminate`] instead of erased to "not
    /// blocked".
    #[must_use]
    pub fn peer_lookup(&self, peer: &EndpointId) -> Option<BlockLookup> {
        self.blocks
            .as_ref()
            .map(|blocks| blocks.peer_lookup(peer.as_bytes()))
    }

    /// Whether the operator block list blocks this topic tag (raw bytes:
    /// a world name, or a sync topic's hash bytes). False when no list is
    /// attached. Session seams that carry a topic the gate's world does
    /// not name — the `log_sync` handshake — check the tag through here.
    #[must_use]
    pub fn topic_tag_blocked(&self, tag: &[u8]) -> bool {
        self.topic_tag_lookup(tag)
            .is_some_and(|lookup| lookup.is_blocked())
    }

    /// The [`BlockLookup`] form of [`PullGate::topic_tag_blocked`]
    /// (#8750): `None` when no list is attached.
    #[must_use]
    pub fn topic_tag_lookup(&self, tag: &[u8]) -> Option<BlockLookup> {
        self.blocks
            .as_ref()
            .map(|blocks| blocks.topic_tag_lookup(tag))
    }

    /// Whether `peer` may pull this world's events now: not blocked by
    /// key, the world not blocked as a topic tag, and the policy admits
    /// the peer.
    ///
    /// Explicit indeterminate-result policy (#8750): the gate fails
    /// open — a block lookup that cannot answer does not refuse the
    /// pull (availability, as documented on
    /// [`BlockList`](id_store::event_types::BlockList)) — and the
    /// failure is logged for the operator instead of being treated as
    /// a clean "not blocked". Only a definite block refuses here.
    #[must_use]
    pub fn admits(&self, peer: &EndpointId) -> bool {
        for lookup in [
            self.peer_lookup(peer),
            self.topic_tag_lookup(self.world.as_bytes()),
        ] {
            match lookup {
                Some(BlockLookup::Blocked) => return false,
                Some(BlockLookup::Indeterminate(failure)) => {
                    tracing::warn!(
                        "pull gate: block-list lookup failed ({}); failing open",
                        failure.as_str()
                    );
                }
                Some(BlockLookup::Unblocked) | None => {}
            }
        }
        self.policy.admits(self.access.as_ref(), &self.world, peer)
    }
}

impl std::fmt::Debug for PullGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PullGate")
            .field("policy", &self.policy)
            .field("world", &self.world)
            .finish_non_exhaustive()
    }
}

/// A session the pull policy refused. No event was sent.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the pull policy refuses this peer the events of world {0:?}")]
pub struct PullRefused(pub String);

impl PullRefused {
    /// The world name whose pull was refused.
    #[must_use]
    pub fn world(&self) -> &str {
        &self.0
    }
}

/// Fixtures for the pull tests and the session tests: a folded world, and membership a test can
/// change between two checks.
///
/// Step 2b of the crate split (#4405): the fixture folds the same events
/// with the group-projection fold this crate now owns
/// ([`crate::groups::fold`]) and answers membership from the projection
/// directly. It previously folded through the facade's `groups::worlds`
/// and `blob_gate::FoldedWorlds`, which stay in the facade until step 4;
/// the membership the gate checks is the same set either way (the
/// fixture world has no grants, so projection membership is the whole
/// of `holds_here` there).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod testing {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use iroh_base::{EndpointId, SecretKey};
    use iroh_blobs::Hash;
    use p2panda_core::Hash as EventHash;

    use super::{PullGate, PullPolicy};
    use crate::groups::policy::Policy;
    use crate::groups::{Body, Create, Event, Key, MemberOp, Role, Template, fold};
    use crate::world_access::WorldAccess;

    /// The world every fixture names.
    pub(crate) const WORLD: &str = "docs";

    /// The identity with byte `n` repeated, so a test knows the endpoint ID before it dials.
    pub(crate) fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    /// The folded `docs` world: the accounts the group projection lists
    /// as active members.
    #[derive(Debug)]
    pub(crate) struct FoldedWorlds {
        members: BTreeSet<Key>,
    }

    impl WorldAccess for FoldedWorlds {
        fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
            world == WORLD && self.members.contains(requester.as_bytes())
        }

        fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
            Vec::new()
        }
    }

    /// The folded `docs` world, founded by `founder`, which adds `member` as a reader and, when
    /// `removed`, removes them again. Folded as the store folds a world.
    pub(crate) fn docs_world(
        founder: EndpointId,
        member: EndpointId,
        removed: bool,
    ) -> FoldedWorlds {
        let (founder, member) = (*founder.as_bytes(), *member.as_bytes());
        let create = EventHash::digest(b"create");
        let add = EventHash::digest(b"add");
        let remove = EventHash::digest(b"remove");
        let mut events = vec![
            Event {
                id: create,
                author: founder,
                after: Vec::new(),
                group: None,
                at: None,
                body: Body::Create(Create {
                    template: Template::Custom,
                    policy: Policy::default(),
                    members: Vec::new(),
                    admins_on_create: false,
                }),
            },
            Event {
                id: add,
                author: founder,
                after: vec![create],
                group: Some(create),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member,
                    role: Role::Read,
                }),
            },
        ];
        if removed {
            events.push(Event {
                id: remove,
                author: founder,
                after: vec![add],
                group: Some(create),
                at: None,
                body: Body::Member(MemberOp::Remove {
                    member,
                    mode: crate::groups::RemoveMode::Revoke,
                }),
            });
        }
        let projection = fold(&events).expect("the fixture folds");
        let members = projection
            .groups()
            .filter(|(_, group)| group.is_active())
            .flat_map(|(_, group)| group.members.keys().copied())
            .collect();
        FoldedWorlds { members }
    }

    /// Membership that a test can change between two checks, as a removal changes the fold.
    #[derive(Debug)]
    pub(crate) struct Live(Mutex<FoldedWorlds>);

    impl Live {
        pub(crate) fn new(folded: FoldedWorlds) -> Self {
            Self(Mutex::new(folded))
        }

        /// Replaces the membership, as the fold of a newer log does.
        pub(crate) fn set(&self, folded: FoldedWorlds) {
            *self.0.lock().expect("the fixture lock is not poisoned") = folded;
        }
    }

    impl WorldAccess for Live {
        fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
            self.0
                .lock()
                .is_ok_and(|folded| folded.is_current_member(world, requester))
        }

        fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
            self.0
                .lock()
                .map(|folded| folded.worlds_referencing(hash))
                .unwrap_or_default()
        }
    }

    /// `folded` as shared membership that a gate can hold.
    pub(crate) fn live(folded: FoldedWorlds) -> Arc<Live> {
        Arc::new(Live::new(folded))
    }

    /// An operator block list with fixed rows, for the gate tests and the
    /// session tests: the peers and topic tags it names are blocked, and
    /// nothing else is.
    #[derive(Debug, Default)]
    pub(crate) struct StubBlocks {
        /// Blocked endpoint keys.
        pub peers: std::collections::HashSet<[u8; 32]>,
        /// Blocked topic tags, as raw bytes.
        pub topics: std::collections::HashSet<Vec<u8>>,
        /// Blocked IPs, in the text form `BlockList::ip_blocked`
        /// formats them in.
        pub ips: std::collections::HashSet<String>,
    }

    impl id_store::event_types::BlockList for StubBlocks {
        fn is_blocked(&self, kind: id_store::event_types::BlockKind, value: &[u8]) -> bool {
            match kind {
                id_store::event_types::BlockKind::PeerKey => {
                    <[u8; 32]>::try_from(value).is_ok_and(|key| self.peers.contains(&key))
                }
                id_store::event_types::BlockKind::TopicTag => {
                    self.topics.iter().any(|t| t == value)
                }
                id_store::event_types::BlockKind::Ip => {
                    std::str::from_utf8(value).is_ok_and(|text| self.ips.contains(text))
                }
            }
        }
    }

    /// A stub block list naming `peers` by key and `topics` by tag.
    pub(crate) fn stub_blocks(peers: &[[u8; 32]], topics: &[&str]) -> Arc<StubBlocks> {
        Arc::new(StubBlocks {
            peers: peers.iter().copied().collect(),
            topics: topics.iter().map(|t| t.as_bytes().to_vec()).collect(),
            ips: std::collections::HashSet::new(),
        })
    }

    /// A stub block list like [`stub_blocks`], additionally naming
    /// `ips` as blocked.
    pub(crate) fn stub_blocks_with_ips(
        peers: &[[u8; 32]],
        topics: &[&str],
        ips: &[std::net::IpAddr],
    ) -> Arc<StubBlocks> {
        Arc::new(StubBlocks {
            peers: peers.iter().copied().collect(),
            topics: topics.iter().map(|t| t.as_bytes().to_vec()).collect(),
            ips: ips.iter().map(|ip| ip.to_string()).collect(),
        })
    }

    /// An open gate over an empty world. It never reads membership.
    pub(crate) fn open_gate() -> PullGate {
        PullGate::new(
            PullPolicy::Open,
            WORLD,
            live(FoldedWorlds {
                members: BTreeSet::new(),
            }),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::testing::{WORLD, docs_world, key, live};
    use super::*;

    #[test]
    fn test_pull_policy_defaults_to_open() {
        assert_eq!(PullPolicy::default(), PullPolicy::Open);
    }

    /// Open pull admits a stranger: today's behaviour, pinned.
    #[test]
    fn test_pull_policy_open_admits_a_non_member() {
        let gate = PullGate::new(
            PullPolicy::Open,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        );
        assert!(gate.admits(&key(9).public()), "a stranger may pull");
        assert!(gate.admits(&key(2).public()), "a member may pull");
    }

    /// The members option admits a current member, the founder included, and refuses a stranger.
    #[test]
    fn test_pull_policy_members_admits_only_a_current_member() {
        let gate = PullGate::new(
            PullPolicy::Members,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        );
        assert!(gate.admits(&key(2).public()), "a member");
        assert!(gate.admits(&key(1).public()), "the founder is a member too");
        assert!(!gate.admits(&key(9).public()), "a stranger is refused");
    }

    /// The check reads membership when it runs, so a removal lands on the next check.
    #[test]
    fn test_pull_policy_members_refuses_a_removed_member_on_the_next_check() {
        let access = live(docs_world(key(1).public(), key(2).public(), false));
        let gate = PullGate::new(PullPolicy::Members, WORLD, Arc::clone(&access));
        assert!(gate.admits(&key(2).public()), "before the removal");
        access.set(docs_world(key(1).public(), key(2).public(), true));
        assert!(!gate.admits(&key(2).public()), "after the removal");
    }

    /// #2245: a peer blocked by key is refused even under the open
    /// policy, which admits every other peer. The block only narrows.
    #[test]
    fn test_pull_gate_refuses_a_blocked_peer_under_open_policy() {
        let gate = PullGate::new(
            PullPolicy::Open,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        )
        .with_blocks(super::testing::stub_blocks(
            &[*key(9).public().as_bytes()],
            &[],
        ));
        assert!(
            !gate.admits(&key(9).public()),
            "the blocked peer is refused"
        );
        assert!(
            gate.admits(&key(2).public()),
            "an unblocked peer still pulls"
        );
    }

    /// A block list whose lookup never answers (#8750): every check is
    /// indeterminate, as a failed store read is at the real seams.
    #[derive(Debug)]
    struct FailingBlocks;

    impl id_store::event_types::BlockList for FailingBlocks {
        fn is_blocked(&self, _kind: id_store::event_types::BlockKind, _value: &[u8]) -> bool {
            false
        }

        fn lookup(
            &self,
            _kind: id_store::event_types::BlockKind,
            _value: &[u8],
        ) -> id_store::event_types::BlockLookup {
            id_store::event_types::BlockLookup::Indeterminate(
                id_store::event_types::BlockLookupFailure::Storage,
            )
        }
    }

    /// #8750: the gate surfaces a failed lookup as indeterminate —
    /// distinguishable from an ordinary unblocked answer — and its
    /// stated policy fails open: the pull is admitted, the bool seam
    /// reads false, and the failure is logged at the seam.
    #[test]
    fn test_pull_gate_surfaces_an_indeterminate_block_lookup_and_fails_open() {
        let gate = PullGate::new(
            PullPolicy::Open,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        )
        .with_blocks(Arc::new(FailingBlocks));
        assert_eq!(
            gate.peer_lookup(&key(2).public()),
            Some(id_store::event_types::BlockLookup::Indeterminate(
                id_store::event_types::BlockLookupFailure::Storage
            )),
            "a failed lookup must not read as an ordinary unblocked result"
        );
        assert!(
            !gate.peer_blocked(&key(2).public()),
            "the bool seam fails open"
        );
        assert!(
            gate.admits(&key(2).public()),
            "the gate's stated policy fails open"
        );
    }

    /// #2245: a blocked topic tag is not pulled — a gate whose world is a
    /// blocked tag serves nothing, to members included.
    #[test]
    fn test_pull_gate_refuses_every_peer_when_its_world_is_a_blocked_topic_tag() {
        let gate = PullGate::new(
            PullPolicy::Members,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        )
        .with_blocks(super::testing::stub_blocks(&[], &[WORLD]));
        assert!(
            !gate.admits(&key(2).public()),
            "a member of a blocked topic"
        );
        assert!(
            !gate.admits(&key(1).public()),
            "the founder of a blocked topic"
        );
    }

    /// A gate names one world. A member of `docs` is not a member of another world.
    #[test]
    fn test_pull_policy_members_checks_only_the_gates_world() {
        let gate = PullGate::new(
            PullPolicy::Members,
            "other",
            live(docs_world(key(1).public(), key(2).public(), false)),
        );
        assert_eq!(gate.world(), "other");
        assert!(!gate.admits(&key(2).public()));
    }

    #[test]
    fn test_pull_policy_and_gate_introspection_helpers() {
        assert!(PullPolicy::Open.is_open());
        assert!(!PullPolicy::Open.is_members());
        assert_eq!(PullPolicy::Open.as_str(), "open");
        assert!(!PullPolicy::Members.is_open());
        assert!(PullPolicy::Members.is_members());
        assert_eq!(PullPolicy::Members.as_str(), "members");

        let plain = PullGate::new(
            PullPolicy::Members,
            WORLD,
            live(docs_world(key(1).public(), key(2).public(), false)),
        );
        assert_eq!(plain.policy(), PullPolicy::Members);
        assert!(!plain.has_blocks());
        assert!(!plain.world_blocked());

        let blocked = plain.with_blocks(super::testing::stub_blocks(&[], &[WORLD]));
        assert!(blocked.has_blocks());
        assert!(blocked.world_blocked());

        let err = PullRefused(WORLD.to_owned());
        assert_eq!(err.world(), WORLD);
    }
}

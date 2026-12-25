//! The blob gate's folded-worlds adapter.
//!
//! Step 4 of the pkgs/id crate split (#4407) extracted the gate
//! itself — policy, verdicts and provider wiring — into
//! `id_groups::blob_gate`, over the [`WorldAccess`] trait the events
//! layer owns. What stayed in the facade was [`FoldedWorlds`], the
//! `WorldAccess` implementation over the folded worlds, because it
//! folds through [`crate::groups::worlds::Worlds`]: seam 6's bridge
//! file, which the design sends to the worlds crate. Step 5 moves
//! the adapter together with the bridge, here. (`FoldedWorlds`
//! cannot live in `id-groups`: that crate is below this one and
//! must not name world types.)

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, RwLock};

use iroh_base::EndpointId;
use iroh_blobs::Hash;

use id_events::world_access::WorldAccess;

use crate::groups::{Role, worlds::Worlds};

/// [`WorldAccess`] over a full group-log projection or the older per-world folds.
///
/// For a full group-log projection, membership is queried by the exact group hash the world
/// names, so another group's membership or grants cannot leak across worlds. A per-world fold
/// uses [`Worlds::holds_here`], which likewise excludes crossings from another world.
///
/// The reference index maps a blob hash to the worlds that name it. It is built by
/// [`build_reference_index`] from the event store's document references; artifacts are not a
/// source, because they carry SHA-256 hashes, not BLAKE3 blob hashes, and only WASM modules
/// are pinned, without a record of their world. A hash the index does not hold is
/// unreferenced, which refuses it to every requester.
#[derive(Debug)]
pub struct FoldedWorlds {
    membership: FoldedMembership,
    references: HashMap<Hash, BTreeSet<String>>,
}

#[derive(Debug)]
enum FoldedMembership {
    PerWorld(Worlds),
    GroupProjection(crate::groups::Projection),
}

impl FoldedWorlds {
    /// Pairs the folded worlds with a reference index.
    pub const fn new(worlds: Worlds, references: HashMap<Hash, BTreeSet<String>>) -> Self {
        Self {
            membership: FoldedMembership::PerWorld(worlds),
            references,
        }
    }

    /// Pairs a full group-log projection with a reference index.
    ///
    /// Unlike `new`, the projection spans all groups in the group log and therefore preserves
    /// its complete causal graph. Each membership request is limited to the group named by its
    /// world key.
    pub const fn from_group_projection(
        projection: crate::groups::Projection,
        references: HashMap<Hash, BTreeSet<String>>,
    ) -> Self {
        Self {
            membership: FoldedMembership::GroupProjection(projection),
            references,
        }
    }

    /// Number of distinct blob hashes currently tracked in the reference index.
    #[must_use]
    pub fn indexed_blob_count(&self) -> usize {
        self.references.len()
    }

    /// Whether `hash` appears in the reference index for at least one world.
    #[must_use]
    pub fn is_blob_indexed(&self, hash: &Hash) -> bool {
        self.references.contains_key(hash)
    }

    /// Whether this gate is backed by a full group-log projection rather than per-world folds.
    #[must_use]
    pub const fn is_group_projection(&self) -> bool {
        matches!(self.membership, FoldedMembership::GroupProjection(_))
    }
}

impl WorldAccess for FoldedWorlds {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        match &self.membership {
            FoldedMembership::PerWorld(worlds) => {
                worlds.holds_here(world, *requester.as_bytes(), Role::Pull)
            }
            FoldedMembership::GroupProjection(projection) => {
                group_projection_member(projection, world, requester)
            }
        }
    }

    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        self.references
            .get(hash)
            .map(|worlds| worlds.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// The world key a group is indexed under: the hex of its create event's hash, which is the
/// group hash every later event of the group names. A document event's `group` extension is
/// the same hash, so document references and membership folds agree on the key.
pub fn world_key(group: &p2panda_core::Hash) -> String {
    group.to_string()
}

/// Folds group-log events into one projection the gate reads membership from.
///
/// The whole log is folded once, as one causal graph: `GroupLog::record` names the log's
/// global heads as `after`, so an event's dependencies routinely live in another group, and
/// partitioning the log by world hands `fold` dependencies it cannot resolve. Keeping the
/// complete graph also preserves cross-group vetoes and removals, which per-world partitions
/// would silently drop.
///
/// The one projection holds every group. [`group_projection_member`] reads membership for the
/// group the requested world names, so another group's membership cannot leak authority.
///
/// # Errors
///
/// Any error [`crate::groups::fold`] gives for the log.
pub fn fold_group_events(
    events: &[crate::groups::Event],
) -> Result<crate::groups::Projection, crate::groups::FoldError> {
    crate::groups::fold(events)
}

/// Whether `requester` is a current `Pull` member of the group `world` names in the full log.
///
/// A world key is the hex of the group's create event hash (see [`world_key`]), so the global
/// projection can be asked about exactly that group.
#[must_use]
fn group_projection_member(
    projection: &crate::groups::Projection,
    world: &str,
    requester: &EndpointId,
) -> bool {
    let Ok(group_id) = id_groups::groups::log::hash_from_hex(world) else {
        return false;
    };
    let actor = *requester.as_bytes();
    projection.group(&group_id).is_some_and(|group| {
        group.is_active()
            && group
                .members
                .get(&actor)
                .is_some_and(|role| *role >= Role::Pull)
    }) || projection.grants_in_force().any(|grant| {
        grant.group == group_id
            && grant.target.is_none()
            && grant.to == actor
            && grant.scope >= Role::Pull
    })
}

/// The child hashes a blob's bytes name when the blob is a `HashSeq`: the sequence is the
/// raw concatenation of 32-byte hashes, so any other length is not a sequence and names no
/// children.
pub fn hashseq_children(bytes: &[u8]) -> Vec<Hash> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(32) {
        return Vec::new();
    }
    bytes
        .as_chunks::<32>()
        .0
        .iter()
        .map(|chunk| {
            let mut raw = [0u8; 32];
            raw.copy_from_slice(chunk);
            Hash::from_bytes(raw)
        })
        .collect()
}

/// Builds the reference index the gate decides from: blob hash → the worlds that name it.
///
/// `references` pairs each referenced blob with the world that names it (a document event's
/// blob and its group, as [`world_key`] spells it). A document with no group names no
/// world: the caller leaves it out, and its blob stays unreferenced.
///
/// `expand` names the children of a blob that is a `HashSeq` collection. Children are
/// attributed to every world that references the collection, transitively: a member of
/// the world may fetch the collection's contents, not just its sequence blob. The caller
/// decides what counts as a collection (serve expands only a blob whose parsed children
/// are all present in its store, so arbitrary 32-byte-multiple content does not spray
/// references onto hashes nobody stored).
pub fn build_reference_index(
    references: impl IntoIterator<Item = (Hash, String)>,
    expand: impl Fn(&Hash) -> Vec<Hash>,
) -> HashMap<Hash, BTreeSet<String>> {
    let mut index: HashMap<Hash, BTreeSet<String>> = HashMap::new();
    for (hash, world) in references {
        index.entry(hash).or_default().insert(world);
    }
    // Attribute HashSeq children to the referencing worlds, transitively. The worklist
    // holds (hash, world) pairs not yet expanded for that world, so the loop ends when
    // every reachable pair has been expanded once.
    let mut worklist: Vec<(Hash, String)> = index
        .iter()
        .flat_map(|(hash, worlds)| worlds.iter().map(move |world| (*hash, world.clone())))
        .collect();
    let mut expanded: BTreeSet<(Hash, String)> = BTreeSet::new();
    while let Some((hash, world)) = worklist.pop() {
        if !expanded.insert((hash, world.clone())) {
            continue;
        }
        for child in expand(&hash) {
            let worlds = index.entry(child).or_default();
            if worlds.insert(world.clone()) {
                worklist.push((child, world.clone()));
            }
        }
    }
    index
}

/// [`WorldAccess`] whose folded worlds a producer can replace as they change.
///
/// `blob_events` holds one `Arc` for the life of the server; the fold behind it must not
/// be the snapshot from startup, or a removed member would keep fetching and a new
/// document would stay unreferenced until a restart. The producer re-folds and calls
/// [`RefreshingWorlds::refresh`]; each decision then reads the latest fold. A poisoned
/// lock fails closed, like every other gate refusal. Rebuilds install through
/// [`RefreshingWorlds::try_refresh`], so a failed rebuild keeps the last good fold.
#[derive(Debug)]
pub struct RefreshingWorlds {
    inner: RwLock<Arc<FoldedWorlds>>,
}

impl RefreshingWorlds {
    /// Starts from an initial fold.
    pub fn new(initial: FoldedWorlds) -> Self {
        Self {
            inner: RwLock::new(Arc::new(initial)),
        }
    }

    /// A stable snapshot for a multi-step reader such as one GC pass. The
    /// returned fold remains unchanged even if the live gate refreshes later.
    #[must_use]
    pub fn snapshot(&self) -> Option<Arc<FoldedWorlds>> {
        self.inner.read().ok().map(|folded| Arc::clone(&folded))
    }

    /// Replaces the folded worlds every later decision reads.
    pub fn refresh(&self, next: FoldedWorlds) {
        if let Ok(mut current) = self.inner.write() {
            *current = Arc::new(next);
        }
    }

    /// Installs a rebuilt fold, or keeps the current one when the rebuild
    /// failed (#13821).
    ///
    /// A rebuild reads live sources — the group log, the event store — and
    /// any of those reads can fail transiently. The fold the gate already
    /// holds is the last one built from a complete read, so a failed rebuild
    /// must not replace it: the error goes back to the caller to log, and
    /// every later decision keeps reading the previous fold until a rebuild
    /// succeeds.
    ///
    /// # Errors
    ///
    /// Returns the rebuild error `E` unchanged without modifying the active fold.
    pub fn try_refresh<E>(&self, rebuilt: Result<FoldedWorlds, E>) -> Result<(), E> {
        match rebuilt {
            Ok(next) => {
                self.refresh(next);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Number of distinct blob hashes in the active fold's reference index (0 on poisoned lock).
    #[must_use]
    pub fn indexed_blob_count(&self) -> usize {
        self.inner
            .read()
            .map_or(0, |folded| folded.indexed_blob_count())
    }

    /// Whether `hash` is currently indexed in the active fold (false on poisoned lock).
    #[must_use]
    pub fn is_blob_indexed(&self, hash: &Hash) -> bool {
        self.inner
            .read()
            .is_ok_and(|folded| folded.is_blob_indexed(hash))
    }

    /// Whether the active fold uses a full group-log projection (false on poisoned lock).
    #[must_use]
    pub fn is_group_projection(&self) -> bool {
        self.inner
            .read()
            .is_ok_and(|folded| folded.is_group_projection())
    }
}

impl WorldAccess for RefreshingWorlds {
    fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
        self.inner
            .read()
            .is_ok_and(|folded| folded.is_current_member(world, requester))
    }

    fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
        self.inner
            .read()
            .map(|folded| folded.worlds_referencing(hash))
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    use iroh_base::SecretKey;

    use super::*;
    use crate::groups::policy::Policy;
    use crate::groups::{Body, Create, Event, MemberOp, Template, worlds::Worlds};
    use id_groups::blob_gate::{BlobPolicy, Request, decide};

    fn id(n: u8) -> EndpointId {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn blob(n: u8) -> Hash {
        Hash::from_bytes([n; 32])
    }

    #[test]
    fn test_blob_gate_snapshot_stays_stable_during_refresh() {
        let hash = blob(9);
        let gate = RefreshingWorlds::new(FoldedWorlds::new(
            Worlds::empty(),
            HashMap::from([(hash, BTreeSet::from(["world-a".to_owned()]))]),
        ));
        let before = gate.snapshot().unwrap();

        gate.refresh(FoldedWorlds::new(Worlds::empty(), HashMap::new()));

        assert_eq!(before.worlds_referencing(&hash), vec!["world-a".to_owned()]);
        assert!(gate.worlds_referencing(&hash).is_empty());
    }

    /// The world `docs`, founded by `founder`, which adds `member` as a reader and, when
    /// `removed`, removes them again. Folded as the store folds a world.
    fn folded(founder: EndpointId, member: EndpointId, removed: bool) -> Worlds {
        let (founder, member) = (*founder.as_bytes(), *member.as_bytes());
        let create = p2panda_core::Hash::digest(b"create");
        let add = p2panda_core::Hash::digest(b"add");
        let remove = p2panda_core::Hash::digest(b"remove");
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
        let worlds = BTreeMap::from([("docs".to_owned(), events)]);
        Worlds::fold(&worlds, BTreeMap::new()).unwrap()
    }

    /// The folded `docs` world, with `hash` indexed as named by `docs`.
    fn gate(worlds: Worlds, hash: Hash) -> FoldedWorlds {
        let refs = HashMap::from([(hash, BTreeSet::from(["docs".to_owned()]))]);
        FoldedWorlds::new(worlds, refs)
    }

    #[test]
    fn folded_membership_admits_a_member_and_refuses_a_stranger() {
        let g = gate(folded(id(1), id(2), false), blob(9));
        let p = BlobPolicy::default();
        assert!(decide(&g, &p, &id(2), &blob(9), Request::Fetch));
        // The founder is Admin, so is a member too.
        assert!(decide(&g, &p, &id(1), &blob(9), Request::Fetch));
        assert!(!decide(&g, &p, &id(3), &blob(9), Request::Fetch));
    }

    #[test]
    fn a_removed_member_loses_fetch_on_the_folded_world() {
        let g = gate(folded(id(1), id(2), true), blob(9));
        assert!(!decide(
            &g,
            &BlobPolicy::default(),
            &id(2),
            &blob(9),
            Request::Fetch
        ));
    }

    #[test]
    fn an_unindexed_blob_is_refused_even_to_a_member() {
        let g = gate(folded(id(1), id(2), false), blob(9));
        let p = BlobPolicy::default().with_observe();
        assert!(!decide(&g, &p, &id(2), &blob(5), Request::Fetch));
        assert!(!decide(&g, &p, &id(2), &blob(5), Request::Observe));
    }

    #[test]
    fn observe_over_the_folded_world_follows_the_policy() {
        let g = gate(folded(id(1), id(2), false), blob(9));
        assert!(!decide(
            &g,
            &BlobPolicy::default(),
            &id(2),
            &blob(9),
            Request::Observe
        ));
        let p = BlobPolicy::default().with_observe();
        assert!(decide(&g, &p, &id(2), &blob(9), Request::Observe));
    }

    /// `GroupLog::record` names the log's global heads as `after`, so a group created after
    /// another names the first group's events. Fold the complete graph and still keep each
    /// group's membership isolated.
    #[test]
    fn fold_group_events_tolerates_cross_world_causality() {
        fn create() -> Body {
            Body::Create(Create {
                template: Template::Custom,
                policy: Policy::default(),
                members: Vec::new(),
                admins_on_create: false,
            })
        }
        let founder = *id(1).as_bytes();
        let member_a = *id(2).as_bytes();
        let member_b = *id(3).as_bytes();
        let create_a = p2panda_core::Hash::digest(b"create-a");
        let add_a = p2panda_core::Hash::digest(b"add-a");
        let create_b = p2panda_core::Hash::digest(b"create-b");
        let add_b = p2panda_core::Hash::digest(b"add-b");
        let events = vec![
            Event {
                id: create_a,
                author: founder,
                after: Vec::new(),
                group: None,
                at: None,
                body: create(),
            },
            Event {
                id: add_a,
                author: founder,
                after: vec![create_a],
                group: Some(create_a),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member: member_a,
                    role: Role::Read,
                }),
            },
            Event {
                id: create_b,
                author: founder,
                after: vec![create_a, add_a],
                group: None,
                at: None,
                body: create(),
            },
            Event {
                id: add_b,
                author: founder,
                after: vec![create_b, add_a],
                group: Some(create_b),
                at: None,
                body: Body::Member(MemberOp::Add {
                    member: member_b,
                    role: Role::Read,
                }),
            },
        ];
        let projection = fold_group_events(&events).expect("cross-world causality must fold");
        let (key_a, key_b) = (world_key(&create_a), world_key(&create_b));
        let folded = FoldedWorlds::from_group_projection(projection, HashMap::new());
        assert!(folded.is_current_member(&key_a, &id(2)));
        assert!(!folded.is_current_member(&key_a, &id(3)));
        assert!(folded.is_current_member(&key_b, &id(3)));
        assert!(!folded.is_current_member(&key_b, &id(2)));
    }

    use p2panda_core::Hash as PandaHash;

    #[test]
    fn reference_index_attributes_hashseq_children_transitively() {
        // world "w" references the sequence blob 1; 1 names 2 and 3; 2 names 4.
        let children: HashMap<Hash, Vec<Hash>> =
            HashMap::from([(blob(1), vec![blob(2), blob(3)]), (blob(2), vec![blob(4)])]);
        let index = build_reference_index([(blob(1), "w".to_owned())], |hash| {
            children.get(hash).cloned().unwrap_or_default()
        });
        for hash in [blob(1), blob(2), blob(3), blob(4)] {
            assert_eq!(
                index.get(&hash).map(|w| w.contains("w")),
                Some(true),
                "{hash} must be referenced by w"
            );
        }
        assert!(!index.contains_key(&blob(9)), "unrelated hash stays out");
    }

    #[test]
    fn hashseq_children_parses_concatenated_hashes() {
        let mut bytes = blob(5).as_bytes().to_vec();
        bytes.extend_from_slice(blob(6).as_bytes());
        assert_eq!(hashseq_children(&bytes), vec![blob(5), blob(6)]);
        assert!(hashseq_children(&bytes[..33]).is_empty(), "ragged length");
        assert!(hashseq_children(&[]).is_empty(), "empty names nothing");
    }

    /// A group log for one world: founder creates it, adds `member`, then removes them
    /// when `removed`. Returns the events and the world key the fold gives them.
    fn group_events(member: EndpointId, removed: bool) -> (Vec<Event>, String) {
        let founder = *id(1).as_bytes();
        let member_key = *member.as_bytes();
        let create = PandaHash::digest(b"gate-create");
        let add = PandaHash::digest(b"gate-add");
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
                    member: member_key,
                    role: crate::groups::Role::Read,
                }),
            },
        ];
        if removed {
            events.push(Event {
                id: PandaHash::digest(b"gate-remove"),
                author: founder,
                after: vec![add],
                group: Some(create),
                at: None,
                body: Body::Member(MemberOp::Remove {
                    member: member_key,
                    mode: crate::groups::RemoveMode::Revoke,
                }),
            });
        }
        (events, world_key(&create))
    }

    #[test]
    fn folded_group_log_gates_fetch_and_refresh_revokes_it() {
        let member = id(2);
        let (events, world) = group_events(member, false);
        let projection = fold_group_events(&events).expect("the log folds");
        let index = build_reference_index([(blob(7), world.clone())], |_| Vec::new());
        let gate = RefreshingWorlds::new(FoldedWorlds::from_group_projection(projection, index));
        let policy = BlobPolicy::default();
        assert!(
            decide(&gate, &policy, &member, &blob(7), Request::Fetch),
            "a current member fetches a referenced blob"
        );
        assert!(
            !decide(&gate, &policy, &id(3), &blob(7), Request::Fetch),
            "a non-member is refused"
        );
        assert!(
            !decide(&gate, &policy, &member, &blob(8), Request::Fetch),
            "an unreferenced blob is refused even to a member"
        );

        // The member is removed; a refreshed fold must revoke the fetch at once.
        let (events, world) = group_events(member, true);
        let projection = fold_group_events(&events).expect("the log folds");
        let index = build_reference_index([(blob(7), world)], |_| Vec::new());
        gate.refresh(FoldedWorlds::from_group_projection(projection, index));
        assert!(
            !decide(&gate, &policy, &member, &blob(7), Request::Fetch),
            "a removed member loses fetch on the next request"
        );
        let _ = BTreeMap::<String, String>::new();
    }

    #[test]
    fn failed_rebuild_keeps_the_previous_fold_until_a_successful_one() {
        let member = id(2);
        let (events, world) = group_events(member, false);
        let projection = fold_group_events(&events).expect("the log folds");
        let index = build_reference_index([(blob(7), world.clone())], |_| Vec::new());
        let gate = RefreshingWorlds::new(FoldedWorlds::from_group_projection(projection, index));
        let policy = BlobPolicy::default();
        assert!(
            decide(&gate, &policy, &member, &blob(7), Request::Fetch),
            "a current member fetches a referenced blob"
        );

        // Every step serve's rebuild can fail at — opening the group log,
        // folding it, reading the document references — reaches the gate as
        // an `Err`; the previous fold must stay in force through each one
        // (#13821).
        for step in [
            "cannot open group log",
            "group log does not fold",
            "cannot read document references",
        ] {
            let failed: Result<FoldedWorlds, &str> = Err(step);
            assert!(gate.try_refresh(failed).is_err(), "the failure surfaces");
            assert!(
                decide(&gate, &policy, &member, &blob(7), Request::Fetch),
                "a rebuild failing at {step} keeps the previous membership in force"
            );
        }

        // A later successful rebuild that removes the member revokes the
        // fetch, exactly as a direct refresh does.
        let (events, world) = group_events(member, true);
        let projection = fold_group_events(&events).expect("the log folds");
        let index = build_reference_index([(blob(7), world)], |_| Vec::new());
        let rebuilt: Result<FoldedWorlds, &str> =
            Ok(FoldedWorlds::from_group_projection(projection, index));
        gate.try_refresh(rebuilt)
            .expect("a successful rebuild installs");
        assert!(
            !decide(&gate, &policy, &member, &blob(7), Request::Fetch),
            "a removed member loses fetch once a rebuild succeeds"
        );
    }

    #[test]
    fn folded_and_refreshing_worlds_introspection_helpers() {
        let per_world = gate(folded(id(1), id(2), false), blob(9));
        assert!(!per_world.is_group_projection());
        assert_eq!(per_world.indexed_blob_count(), 1);
        assert!(per_world.is_blob_indexed(&blob(9)));
        assert!(!per_world.is_blob_indexed(&blob(5)));

        let (events, world) = group_events(id(2), false);
        let projection = fold_group_events(&events).expect("the log folds");
        let index = build_reference_index([(blob(7), world.clone())], |_| Vec::new());
        let refreshing =
            RefreshingWorlds::new(FoldedWorlds::from_group_projection(projection, index));
        assert!(refreshing.is_group_projection());
        assert_eq!(refreshing.indexed_blob_count(), 1);
        assert!(refreshing.is_blob_indexed(&blob(7)));
        assert!(!refreshing.is_blob_indexed(&blob(8)));

        let next_projection = fold_group_events(&events).expect("the log folds");
        let next_index = build_reference_index(
            [(blob(7), world.clone()), (blob(8), world)],
            |_| Vec::new(),
        );
        refreshing.refresh(FoldedWorlds::from_group_projection(
            next_projection,
            next_index,
        ));
        assert_eq!(refreshing.indexed_blob_count(), 2);
        assert!(refreshing.is_blob_indexed(&blob(8)));
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use std::collections::{BTreeSet, HashMap};

    use proptest::prelude::*;

    use super::*;

    fn synthetic_hash(idx: u8) -> Hash {
        Hash::from_bytes([idx; 32])
    }

    proptest! {
        #[test]
        fn hashseq_children_parses_exact_32_byte_chunks_and_rejects_ragged_or_empty(
            bytes in prop::collection::vec(any::<u8>(), 0..256),
        ) {
            let children = hashseq_children(&bytes);
            if bytes.is_empty() || !bytes.len().is_multiple_of(32) {
                prop_assert!(children.is_empty());
            } else {
                prop_assert_eq!(children.len(), bytes.len() / 32);
                let mut reassembled = Vec::with_capacity(bytes.len());
                for h in children {
                    reassembled.extend_from_slice(h.as_bytes());
                }
                prop_assert_eq!(reassembled, bytes);
            }
        }

        #[test]
        fn build_reference_index_is_transitive_and_cycle_safe(
            seeds in prop::collection::vec((0u8..8u8, 0u8..4u8), 0..16),
            edges in prop::collection::vec((0u8..8u8, 0u8..8u8), 0..20),
        ) {
            let mut adj: HashMap<Hash, Vec<Hash>> = HashMap::new();
            for &(u, v) in &edges {
                adj.entry(synthetic_hash(u))
                    .or_default()
                    .push(synthetic_hash(v));
            }
            let seed_refs: Vec<(Hash, String)> = seeds
                .iter()
                .map(|&(h, w)| (synthetic_hash(h), format!("world-{w}")))
                .collect();

            let index = build_reference_index(seed_refs.clone(), |h| {
                adj.get(h).cloned().unwrap_or_default()
            });

            // Every seeded (hash, world) must appear in the index.
            for (h, w) in &seed_refs {
                prop_assert!(index.get(h).is_some_and(|set| set.contains(w)));
            }
            // Fixpoint: for every edge u -> v, every world referencing u also references v.
            for &(u, v) in &edges {
                let hu = synthetic_hash(u);
                let hv = synthetic_hash(v);
                if let Some(u_worlds) = index.get(&hu) {
                    let v_worlds = index.get(&hv);
                    for w in u_worlds {
                        prop_assert!(v_worlds.is_some_and(|set| set.contains(w)));
                    }
                }
            }
            // An unreferenced node (idx 99) never appears in the index.
            prop_assert!(!index.contains_key(&synthetic_hash(99)));
        }

        #[test]
        fn refreshing_worlds_snapshot_isolation_and_try_refresh_atomicity(
            initial_id in any::<u8>(),
            next_id in any::<u8>(),
            world_a in "[a-z][a-z0-9_-]{0,12}",
            world_b in "[a-z][a-z0-9_-]{0,12}",
        ) {
            prop_assume!(initial_id != next_id);
            let h_init = synthetic_hash(initial_id);
            let h_next = synthetic_hash(next_id);

            let gate = RefreshingWorlds::new(FoldedWorlds::new(
                Worlds::empty(),
                HashMap::from([(h_init, BTreeSet::from([world_a.clone()]))]),
            ));
            let snap = gate.snapshot().unwrap();
            prop_assert_eq!(snap.worlds_referencing(&h_init), vec![world_a.clone()]);

            // Failed rebuild keeps previous fold intact.
            let failed: Result<FoldedWorlds, &str> = Err("transient io error");
            prop_assert!(gate.try_refresh(failed).is_err());
            prop_assert_eq!(gate.worlds_referencing(&h_init), vec![world_a.clone()]);
            prop_assert!(gate.worlds_referencing(&h_next).is_empty());

            // Successful rebuild swaps live fold while prior snapshot stays isolated.
            let rebuilt: Result<FoldedWorlds, &str> = Ok(FoldedWorlds::new(
                Worlds::empty(),
                HashMap::from([(h_next, BTreeSet::from([world_b.clone()]))]),
            ));
            prop_assert!(gate.try_refresh(rebuilt).is_ok());
            prop_assert_eq!(gate.worlds_referencing(&h_next), vec![world_b]);
            prop_assert!(gate.worlds_referencing(&h_init).is_empty());
            prop_assert_eq!(snap.worlds_referencing(&h_init), vec![world_a]);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use std::collections::{BTreeSet, HashMap, VecDeque};

    use proptest::prelude::*;

    use super::*;
    use crate::groups::worlds::Worlds;

    fn node_hash(id: u8) -> Hash {
        Hash::from_bytes([id; 32])
    }

    proptest! {
        #[test]
        fn hashseq_children_parses_exact_32_byte_chunks_and_rejects_ragged_or_empty(
            bytes in proptest::collection::vec(any::<u8>(), 0..=160),
        ) {
            let parsed = hashseq_children(&bytes);
            if bytes.is_empty() || bytes.len() % 32 != 0 {
                prop_assert!(parsed.is_empty());
            } else {
                let expected: Vec<Hash> = bytes
                    .chunks_exact(32)
                    .map(|chunk| {
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(chunk);
                        Hash::from_bytes(arr)
                    })
                    .collect();
                prop_assert_eq!(parsed, expected);
            }
        }

        #[test]
        fn build_reference_index_matches_transitive_closure_with_cycles_and_isolation(
            edges in proptest::collection::vec((0u8..8, 0u8..8), 0..=24),
            roots in proptest::collection::vec((0u8..8, 0u8..3), 0..=12),
        ) {
            let mut adj: HashMap<Hash, Vec<Hash>> = HashMap::new();
            for (src, dst) in &edges {
                adj.entry(node_hash(*src)).or_default().push(node_hash(*dst));
            }
            let root_pairs: Vec<(Hash, String)> = roots
                .iter()
                .map(|(node, world)| (node_hash(*node), format!("world-{world}")))
                .collect();

            let actual = build_reference_index(root_pairs.clone(), |h| {
                adj.get(h).cloned().unwrap_or_default()
            });

            // Independent BFS reference closure per (root, world).
            let mut expected: HashMap<Hash, BTreeSet<String>> = HashMap::new();
            for (root_hash, world) in &root_pairs {
                let mut seen: BTreeSet<Hash> = BTreeSet::new();
                let mut queue: VecDeque<Hash> = VecDeque::new();
                seen.insert(*root_hash);
                queue.push_back(*root_hash);
                while let Some(cur) = queue.pop_front() {
                    expected.entry(cur).or_default().insert(world.clone());
                    if let Some(children) = adj.get(&cur) {
                        for child in children {
                            if seen.insert(*child) {
                                queue.push_back(*child);
                            }
                        }
                    }
                }
            }

            prop_assert_eq!(&actual, &expected);

            // Idempotence: feeding the closure back into build_reference_index is a fixed point.
            let flattened: Vec<(Hash, String)> = actual
                .iter()
                .flat_map(|(h, worlds)| worlds.iter().map(move |w| (*h, w.clone())))
                .collect();
            let reindexed = build_reference_index(flattened, |h| {
                adj.get(h).cloned().unwrap_or_default()
            });
            prop_assert_eq!(reindexed, expected);
        }

        #[test]
        fn refreshing_worlds_preserves_snapshots_and_ignores_failed_rebuilds(
            initial_nodes in proptest::collection::btree_set(0u8..10, 0..=6),
            next_nodes in proptest::collection::btree_set(0u8..10, 0..=6),
            probe in 0u8..10,
        ) {
            let initial_refs: HashMap<Hash, BTreeSet<String>> = initial_nodes
                .iter()
                .map(|n| (node_hash(*n), BTreeSet::from(["world-a".to_owned()])))
                .collect();
            let next_refs: HashMap<Hash, BTreeSet<String>> = next_nodes
                .iter()
                .map(|n| (node_hash(*n), BTreeSet::from(["world-b".to_owned()])))
                .collect();

            let gate = RefreshingWorlds::new(FoldedWorlds::new(Worlds::empty(), initial_refs));
            let snap = gate.snapshot().expect("unpoisoned lock returns snapshot");
            let probe_hash = node_hash(probe);

            let failed: Result<FoldedWorlds, &str> = Err("transient rebuild failure");
            prop_assert_eq!(gate.try_refresh(failed), Err("transient rebuild failure"));
            prop_assert_eq!(
                gate.worlds_referencing(&probe_hash),
                snap.worlds_referencing(&probe_hash)
            );

            let ok_rebuild: Result<FoldedWorlds, &str> =
                Ok(FoldedWorlds::new(Worlds::empty(), next_refs));
            prop_assert_eq!(gate.try_refresh(ok_rebuild), Ok(()));

            let expected_initial = if initial_nodes.contains(&probe) {
                vec!["world-a".to_owned()]
            } else {
                Vec::new()
            };
            let expected_next = if next_nodes.contains(&probe) {
                vec!["world-b".to_owned()]
            } else {
                Vec::new()
            };
            prop_assert_eq!(snap.worlds_referencing(&probe_hash), expected_initial);
            prop_assert_eq!(gate.worlds_referencing(&probe_hash), expected_next);
        }
    }
}

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

//! Ord key invariant property tests (#24887): the custom `Ord`
//! key types the id graph keeps in `BTreeMap` / `BTreeSet`
//! structures must satisfy the full `Ord` contract —
//!
//! - Eq consistency: `a.cmp(&b) == Ordering::Equal` if and only
//!   if `a == b` (a `BTreeMap` treats cmp-equal keys as the same
//!   key, so a cmp that projects away a field `Eq` can see would
//!   silently merge distinct keys);
//! - antisymmetry: `cmp(a, b) == cmp(b, a).reverse()`;
//! - transitivity over triples;
//! - the induced `BTreeSet` / `BTreeMap` behaviour: no two
//!   Eq-distinct keys collapse, iteration is sorted, and lookups
//!   round-trip.
//!
//! Oracle: the `std::cmp::Ord` contract ("the ordering must be a
//! total order, and `Eq` must be consistent with it") that
//! `BTreeMap` / `BTreeSet` document as their correctness
//! precondition.
//!
//! The prime suspect under test is `BlobLineageEdge`, whose
//! hand-written `cmp` compares a PROJECTION of each endpoint —
//! `(profile tag, digest)` — rather than the `EnvelopeId` itself,
//! plus the derived-`Ord` edge kind. The projection is
//! Eq-consistent today only because `ContentId` is exactly
//! `{profile, digest}` and `HashProfile::tag` is injective over
//! the closed profile set; these properties pin that, so a future
//! profile variant, a new `ContentId` field, or a new edge-kind
//! field breaks a test instead of corrupting a lineage index.
//! Generators deliberately draw from small pools so that equal,
//! prefix-, and collision-shaped cases actually occur.
//!
//! `ArrayAddress` is covered for its set/map behaviour only: its
//! order itself is already pinned against independent references
//! by the `array_order` module (S4.25–S4.28).
//!
//! Serializer audit (the issue's second half): the manifest /
//! config serializers in this crate that emit deterministic
//! output already key on `BTreeMap` (e.g. `append_list`
//! attributes, `array_shorthand` registries); the remaining
//! `HashMap` uses are runtime state (abuse counters, discovery
//! peer tables, board-view indices) whose iteration order never
//! reaches a serialized form, so no HashMap-to-BTreeMap switch is
//! owed. Recorded on #24887.

use id_core::array_address::ArrayAddress;
use id_core::graph::blob_object::{BlobLineageEdge, BlobLineageKind};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use proptest::prelude::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

fn arb_profile() -> impl Strategy<Value = HashProfile> {
    prop_oneof![
        Just(HashProfile::RawBlake3_256),
        Just(HashProfile::AtlasChunkSha256Utf8),
    ]
}

/// Digests from a tiny pool: distinct seeds give distinct digests,
/// and collisions are common enough to exercise the Equal paths.
fn arb_digest() -> impl Strategy<Value = [u8; 32]> {
    (0u8..4).prop_map(|seed| {
        let mut digest = [0u8; 32];
        digest[0] = seed;
        digest[31] = seed.wrapping_mul(7);
        digest
    })
}

fn arb_content_id() -> impl Strategy<Value = ContentId> {
    (arb_profile(), arb_digest()).prop_map(|(profile, digest)| ContentId::new(profile, digest))
}

fn arb_kind() -> impl Strategy<Value = BlobLineageKind> {
    prop_oneof![
        Just(BlobLineageKind::Succeeds),
        (0u8..3, 0u64..3, 0u8..2).prop_map(|(recipe, version, revision)| {
            BlobLineageKind::DerivesFrom {
                transform_recipe_id: format!("recipe-{recipe}"),
                transform_version: version,
                producer_revision: format!("rev-{revision}"),
            }
        }),
        (0u64..3).prop_map(|max| BlobLineageKind::ThumbnailOf {
            max_decode_bytes: max,
        }),
        prop_oneof![Just("en"), Just("es")].prop_map(|language| BlobLineageKind::CaptionFor {
            language: language.to_string(),
        }),
    ]
}

fn arb_edge() -> impl Strategy<Value = BlobLineageEdge> {
    (arb_content_id(), arb_content_id(), arb_kind()).prop_map(|(from, to, kind)| {
        BlobLineageEdge {
            from: EnvelopeId::from_content_id(from),
            to: EnvelopeId::from_content_id(to),
            kind,
        }
    })
}

fn arb_address() -> impl Strategy<Value = ArrayAddress> {
    proptest::collection::vec(
        prop_oneof![
            Just(None),
            proptest::collection::vec(0u8..3, 0..3).prop_map(Some),
        ],
        0..4,
    )
    .prop_map(ArrayAddress::new)
}

proptest! {
    /// Eq consistency of the projection cmp: the property the
    /// whole lineage index rests on.
    #[test]
    fn blob_lineage_edge_cmp_is_eq_consistent(
        a in arb_edge(),
        b in arb_edge(),
    ) {
        prop_assert_eq!(a.cmp(&b) == Ordering::Equal, a == b);
        prop_assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
    }

    #[test]
    fn blob_lineage_edge_cmp_is_antisymmetric(
        a in arb_edge(),
        b in arb_edge(),
    ) {
        prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
        prop_assert_eq!(a.cmp(&a), Ordering::Equal);
    }

    #[test]
    fn blob_lineage_edge_cmp_is_transitive(
        a in arb_edge(),
        b in arb_edge(),
        c in arb_edge(),
    ) {
        if a <= b && b <= c {
            prop_assert!(a <= c, "transitivity: {a:?} <= {b:?} <= {c:?} but not a <= c");
        }
        if a == b && b == c {
            prop_assert!(a == c);
        }
    }

    /// The BTreeSet the graph code relies on: cardinality matches
    /// the HashSet (no Eq-distinct edge collapses into another),
    /// iteration comes out sorted, and every member is found.
    #[test]
    fn blob_lineage_edge_btree_set_matches_hash_set(
        edges in proptest::collection::vec(arb_edge(), 0..24),
    ) {
        let hash_set: HashSet<BlobLineageEdge> = edges.iter().cloned().collect();
        let btree_set: BTreeSet<BlobLineageEdge> = edges.iter().cloned().collect();
        prop_assert_eq!(btree_set.len(), hash_set.len());
        let ordered: Vec<&BlobLineageEdge> = btree_set.iter().collect();
        for pair in ordered.windows(2) {
            prop_assert!(pair[0] < pair[1], "BTreeSet iteration not strictly sorted");
        }
        for edge in &hash_set {
            prop_assert!(btree_set.contains(edge), "inserted edge not found: {edge:?}");
        }
    }

    /// BTreeMap keyed by the edge: insert / lookup / overwrite
    /// behave exactly as Eq says they should.
    #[test]
    fn blob_lineage_edge_btree_map_round_trips(
        edges in proptest::collection::vec(arb_edge(), 0..24),
    ) {
        let mut map: BTreeMap<BlobLineageEdge, usize> = BTreeMap::new();
        for (index, edge) in edges.iter().enumerate() {
            map.insert(edge.clone(), index);
        }
        let distinct: HashSet<&BlobLineageEdge> = edges.iter().collect();
        prop_assert_eq!(map.len(), distinct.len());
        for edge in &distinct {
            prop_assert!(map.contains_key(edge), "key lost: {edge:?}");
        }
    }

    #[test]
    fn array_address_cmp_is_eq_consistent_and_antisymmetric(
        a in arb_address(),
        b in arb_address(),
    ) {
        prop_assert_eq!(a.cmp(&b) == Ordering::Equal, a == b);
        prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
    }

    #[test]
    fn array_address_cmp_is_transitive(
        a in arb_address(),
        b in arb_address(),
        c in arb_address(),
    ) {
        if a <= b && b <= c {
            prop_assert!(a <= c);
        }
    }

    #[test]
    fn array_address_btree_set_matches_hash_set(
        addresses in proptest::collection::vec(arb_address(), 0..24),
    ) {
        let hash_set: HashSet<ArrayAddress> = addresses.iter().cloned().collect();
        let btree_set: BTreeSet<ArrayAddress> = addresses.iter().cloned().collect();
        prop_assert_eq!(btree_set.len(), hash_set.len());
        let ordered: Vec<&ArrayAddress> = btree_set.iter().collect();
        for pair in ordered.windows(2) {
            prop_assert!(pair[0] < pair[1], "BTreeSet iteration not strictly sorted");
        }
    }
}

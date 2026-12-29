//! Property-based audit suite for `id_sync::federation::slices::b09_anti_entropy`
//! (`Refs #4406`, `Refs #25105`, `Refs #10262`).
//!
//! Covers:
//! - Domain-separated SHA-256 `object_digest()` exact specification conformance,
//!   determinism, and sensitivity to object ID and version-set membership.
//! - `Inventory` accounting (`object_count`, `version_count`, `is_empty`, `contains`,
//!   `summary`) against backing `BTreeMap` sets.
//! - `diverged_objects()` and `divergence()` irreflexivity, mirror antisymmetry,
//!   strict ascending ordering, disjoint missing sets, and helper counts.
//! - End-to-end `Replica::produce()` + `reconcile()` convergence in a shared scope
//!   with quiet idempotence on a second reconciliation round.
//! - Scope withholding (`Exclusion::OutsideScope`) and permanent remote refusal
//!   memory (`refused()` / `refused_by_remote`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::{Exclusion, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{
    INVENTORY_DOMAIN, Inventory, Replica, diverged_objects, divergence, object_digest, reconcile,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn tagged_id(tag: u8, salt: u8) -> [u8; 32] {
    let mut out = [0_u8; 32];
    out[0] = tag;
    out[1] = salt;
    out[31] = tag.wrapping_mul(29) ^ salt;
    out
}

fn arb_small_id() -> impl Strategy<Value = [u8; 32]> {
    (0_u8..10_u8).prop_map(|tag| tagged_id(tag, 0xA5))
}

fn arb_inventory_map() -> impl Strategy<Value = BTreeMap<[u8; 32], BTreeSet<[u8; 32]>>> {
    prop::collection::btree_map(
        arb_small_id(),
        prop::collection::btree_set((0_u8..16_u8).prop_map(|v| tagged_id(v, 0x3C)), 1..=6),
        0..=6,
    )
}

fn spec_object_digest(object_id: &[u8; 32], versions: &BTreeSet<[u8; 32]>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(INVENTORY_DOMAIN);
    hasher.update(object_id);
    let count = u64::try_from(versions.len()).unwrap_or(u64::MAX);
    hasher.update(count.to_be_bytes());
    for ev in versions {
        hasher.update(ev);
    }
    hasher.finalize().into()
}

fn make_auth(sk: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn make_replica(name: &str, domain: &str, auths: Vec<SignerAuthorization>) -> Replica {
    let freshness = FreshnessWindow {
        max_age: 10_000,
        max_future_skew: 60,
    };
    let store = ConflictStore::new(auths, freshness, RetentionPolicy { retain_for: 10_000 });
    Replica::new(name, domain, store)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn object_digest_matches_domain_separated_sha256_spec_and_is_sensitive(
        obj_a in prop::array::uniform32(any::<u8>()),
        obj_b in prop::array::uniform32(any::<u8>()),
        versions in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 0..=8),
        extra in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(INVENTORY_DOMAIN, b"id-sync/b09-inventory/v1");

        let d1 = object_digest(&obj_a, &versions);
        let d2 = object_digest(&obj_a, &versions);
        prop_assert_eq!(d1, d2);
        prop_assert_eq!(d1, spec_object_digest(&obj_a, &versions));

        if obj_a != obj_b {
            prop_assert_ne!(d1, object_digest(&obj_b, &versions));
        }
        if !versions.contains(&extra) {
            let mut extended = versions.clone();
            extended.insert(extra);
            prop_assert_ne!(d1, object_digest(&obj_a, &extended));
        }
    }

    #[test]
    fn inventory_counts_summary_and_contains_are_consistent(
        map in arb_inventory_map(),
        probe in (0_u8..20_u8).prop_map(|v| tagged_id(v, 0x3C)),
    ) {
        let expected_objects = map.len();
        let expected_versions: usize = map.values().map(BTreeSet::len).sum();
        let expected_contains = map.values().any(|s| s.contains(&probe));

        let inv = Inventory::from_object_versions(map.clone());
        prop_assert_eq!(inv.object_count(), expected_objects);
        prop_assert_eq!(inv.version_count(), expected_versions);
        prop_assert_eq!(inv.is_empty(), expected_objects == 0);
        prop_assert_eq!(inv.contains(&probe), expected_contains);

        let summary = inv.summary();
        prop_assert_eq!(summary.len(), expected_objects);
        for (obj, vers) in &map {
            prop_assert_eq!(inv.versions(obj), Some(vers));
            prop_assert_eq!(summary.get(obj).copied(), Some(object_digest(obj, vers)));
        }
    }

    #[test]
    fn diverged_objects_and_divergence_are_irreflexive_antisymmetric_and_sorted(
        map_a in arb_inventory_map(),
        map_b in arb_inventory_map(),
    ) {
        let inv_a = Inventory::from_object_versions(map_a);
        let inv_b = Inventory::from_object_versions(map_b);

        // Irreflexive on identical inventories.
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());
        prop_assert!(divergence(&inv_a, &inv_a).is_empty());

        // diverged_objects is symmetric and strictly ascending.
        let objs_ab = diverged_objects(&inv_a.summary(), &inv_b.summary());
        let objs_ba = diverged_objects(&inv_b.summary(), &inv_a.summary());
        prop_assert_eq!(&objs_ab, &objs_ba);
        for pair in objs_ab.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // divergence mirrors missing_local <-> missing_remote and matches diverged_objects.
        let diff_ab = divergence(&inv_a, &inv_b);
        let diff_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(diff_ab.len(), objs_ab.len());
        prop_assert_eq!(diff_ab.len(), diff_ba.len());

        for (ab, ba) in diff_ab.iter().zip(diff_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
            prop_assert_eq!(
                ab.missing_count(),
                ab.missing_local.len() + ab.missing_remote.len()
            );
            // is_symmetric is equal missing counts on both sides
            // (b09_anti_entropy.rs:185-187), not both-sides-nonempty.
            prop_assert_eq!(
                ab.is_symmetric(),
                ab.missing_local.len() == ab.missing_remote.len()
            );
            // Missing sets for the same object are strictly disjoint.
            prop_assert!(ab.missing_local.iter().all(|v| !ab.missing_remote.contains(v)));
        }
    }

    #[test]
    fn reconcile_converges_shared_scope_and_is_quiet_on_repeat(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        obj_a in 1_u8..5_u8,
        obj_b in 5_u8..9_u8,
        body_a in prop::collection::vec(any::<u8>(), 1..32),
        body_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);

        let scope = "sync/shared";
        let domain = "fleet-1";
        let now = 1_000_u64;
        let auths = vec![
            make_auth(&sk_a, "alice", &[scope]),
            make_auth(&sk_b, "bob", &[scope]),
        ];

        let mut rep_a = make_replica("replica-a", domain, auths.clone());
        let mut rep_b = make_replica("replica-b", domain, auths);

        let hdr_a = VersionHeader {
            object_id: tagged_id(obj_a, 1),
            resolves: None,
            parents: Vec::new(),
            body: body_a,
        };
        let hdr_b = VersionHeader {
            object_id: tagged_id(obj_b, 2),
            resolves: None,
            parents: Vec::new(),
            body: body_b,
        };

        let ev_a = tagged_id(obj_a, 0x11);
        let ev_b = tagged_id(obj_b, 0x22);
        let env_a = sign_envelope(&sk_a, "alice", scope, &hdr_a.encode(), ev_a, now);
        let env_b = sign_envelope(&sk_b, "bob", scope, &hdr_b.encode(), ev_b, now);

        prop_assert!(rep_a.produce(&env_a, now).is_ok());
        prop_assert!(rep_b.produce(&env_b, now).is_ok());

        let cfg = SyncScopeConfig::new(scope, domain);
        let ex1 = reconcile(&mut rep_a, &mut rep_b, &cfg, now);
        prop_assert_eq!(ex1.total_sent(), 2);
        prop_assert_eq!(ex1.total_withheld(), 0);
        prop_assert_eq!(ex1.forward.accepted_count(), 1);
        prop_assert_eq!(ex1.backward.accepted_count(), 1);
        prop_assert_eq!(ex1.forward.rejected_count(), 0);
        prop_assert_eq!(ex1.backward.rejected_count(), 0);
        prop_assert_eq!(rep_a.inventory(), rep_b.inventory());
        prop_assert!(rep_a.inventory().contains(&ev_a));
        prop_assert!(rep_a.inventory().contains(&ev_b));

        // Second reconciliation round must be completely quiet.
        let ex2 = reconcile(&mut rep_a, &mut rep_b, &cfg, now + 1);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert_eq!(ex2.diverged_object_count(), 0);
    }

    #[test]
    fn reconcile_withholds_out_of_scope_and_remembers_refusals(
        seed_ok in prop::array::uniform32(any::<u8>()),
        seed_rogue in prop::array::uniform32(any::<u8>()),
        body in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(seed_ok != seed_rogue);
        let sk_ok = SigningKey::from_bytes(&seed_ok);
        let sk_rogue = SigningKey::from_bytes(&seed_rogue);

        let shared = "sync/shared";
        let private = "sync/private";
        let domain = "fleet-1";
        let now = 2_000_u64;

        // Replica A trusts both `alice` (shared + private) and `rogue` (shared);
        // Replica B only trusts `alice` (shared).
        let mut rep_a = make_replica(
            "replica-a",
            domain,
            vec![
                make_auth(&sk_ok, "alice", &[shared, private]),
                make_auth(&sk_rogue, "rogue", &[shared]),
            ],
        );
        let mut rep_b = make_replica(
            "replica-b",
            domain,
            vec![make_auth(&sk_ok, "alice", &[shared])],
        );

        let hdr_priv = VersionHeader {
            object_id: tagged_id(1, 0xEE),
            resolves: None,
            parents: Vec::new(),
            body: body.clone(),
        };
        let hdr_rogue = VersionHeader {
            object_id: tagged_id(2, 0xFF),
            resolves: None,
            parents: Vec::new(),
            body,
        };
        let ev_priv = tagged_id(1, 0x41);
        let ev_rogue = tagged_id(2, 0x42);

        let env_priv = sign_envelope(&sk_ok, "alice", private, &hdr_priv.encode(), ev_priv, now);
        let env_rogue = sign_envelope(&sk_rogue, "rogue", shared, &hdr_rogue.encode(), ev_rogue, now);

        prop_assert!(rep_a.produce(&env_priv, now).is_ok());
        prop_assert!(rep_a.produce(&env_rogue, now).is_ok());
        prop_assert_eq!(rep_a.kept_count(), 2);

        let cfg = SyncScopeConfig::new(shared, domain);
        let ex1 = reconcile(&mut rep_a, &mut rep_b, &cfg, now);

        // Private-scope version is withheld with Exclusion::OutsideScope.
        prop_assert!(ex1
            .forward
            .offer
            .withheld
            .contains(&(ev_priv, Exclusion::OutsideScope)));
        prop_assert!(!rep_b.inventory().contains(&ev_priv));

        // Rogue version was sent once and refused by replica B's ingest gate.
        prop_assert_eq!(&ex1.forward.offer.send, &vec![ev_rogue]);
        prop_assert_eq!(ex1.forward.rejected_count(), 1);
        prop_assert_eq!(rep_b.refused_count(), 1);
        prop_assert!(rep_b.refused().contains_key(&ev_rogue));

        // Subsequent round remembers the refusal and never re-sends ev_rogue.
        let ex2 = reconcile(&mut rep_a, &mut rep_b, &cfg, now + 1);
        prop_assert!(ex2.is_quiet());
        prop_assert!(ex2.forward.offer.refused_by_remote.contains(&ev_rogue));
        prop_assert!(ex2
            .forward
            .offer
            .withheld
            .contains(&(ev_priv, Exclusion::OutsideScope)));
    }
}

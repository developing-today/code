//! Property-based audit suite for `id_sync::federation::slices::b28_takeover_response`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Server enrollment, key rotation, and fail-closed `DuplicateServer` /
//!   `UnknownServer` error paths, plus `Cause`, `Window`, and `Refusal` labels.
//! - `declare()` validation (`UnknownServer`, `NoKeys`, `KeyNotInLineage`,
//!   `SuspicionAfterDetection`, `DuplicateIncident`).
//! - `IncidentKind::KeyCompromise`: revokes only leaked keys, preserves healthy
//!   rotated keys, keeps `hostile_incident_count() == 0`, and partitions
//!   `BlastRadius` into `Window::Prior` vs `Window::Suspect`.
//! - `IncidentKind::ServerTakeover` and `IncidentKind::Undetermined`: marks
//!   server hostile (`Cause::server_hostile()`), disables peer, and blocks
//!   subsequent admission via `Refusal`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn vk(seed: [u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(&seed).verifying_key().to_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn enroll_rotate_and_error_paths_enforce_uniqueness_and_lineage(
        seed1 in prop::array::uniform32(any::<u8>()),
        seed2 in prop::array::uniform32(any::<u8>()),
        t0 in 10_u64..1_000_u64,
        dt in 1_u64..500_u64,
    ) {
        let k1 = vk(seed1);
        let k2 = vk(seed2);
        prop_assume!(k1 != k2);

        prop_assert!(!Cause::KeyCompromise.server_hostile());
        prop_assert!(Cause::ServerTakeover.server_hostile());
        prop_assert!(Cause::Indeterminate.server_hostile());
        prop_assert_eq!(Cause::KeyCompromise.label(), "key_compromise");
        prop_assert_eq!(Cause::ServerTakeover.label(), "server_takeover");
        prop_assert_eq!(Cause::Indeterminate.label(), "indeterminate");
        prop_assert_eq!(Window::Prior.label(), "prior");
        prop_assert_eq!(Window::Suspect.label(), "suspect");
        prop_assert_eq!(Refusal::RevokedKey.label(), "revoked_key");
        prop_assert_eq!(Refusal::DisabledPeer.label(), "disabled_peer");
        prop_assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled("srv-a"));

        prop_assert_eq!(resp.enroll_server("srv-a", k1, t0), Ok(()));
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled("srv-a"));
        prop_assert!(resp.lineage("srv-a").is_some());

        // DuplicateServer fails closed.
        prop_assert_eq!(
            resp.enroll_server("srv-a", k2, t0 + 1),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );

        // Rotate on unknown server fails closed.
        prop_assert_eq!(
            resp.rotate("srv-missing", k2, t0 + dt, 10),
            Err(TakeoverError::UnknownServer("srv-missing".to_owned()))
        );

        // Valid rotation succeeds.
        prop_assert_eq!(resp.rotate("srv-a", k2, t0 + dt, 10), Ok(()));
    }

    #[test]
    fn declare_rejects_invalid_declarations_fail_closed(
        seed1 in prop::array::uniform32(any::<u8>()),
        seed_foreign in prop::array::uniform32(any::<u8>()),
        t0 in 100_u64..1_000_u64,
    ) {
        let k1 = vk(seed1);
        let k_foreign = vk(seed_foreign);
        prop_assume!(k1 != k_foreign);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.enroll_server("srv-a", k1, t0), Ok(()));

        // UnknownServer
        let d_unknown = Declaration {
            incident_id: "inc-u".to_owned(),
            server: "srv-none".to_owned(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: t0,
        };
        prop_assert_eq!(
            resp.declare(d_unknown, t0 + 10),
            Err(TakeoverError::UnknownServer("srv-none".to_owned()))
        );

        // NoKeys
        let d_nokeys = Declaration {
            incident_id: "inc-nk".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::new(),
            },
            suspected_from: t0,
        };
        prop_assert_eq!(resp.declare(d_nokeys, t0 + 10), Err(TakeoverError::NoKeys));

        // KeyNotInLineage
        let d_foreign = Declaration {
            incident_id: "inc-fk".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([k_foreign]),
            },
            suspected_from: t0,
        };
        prop_assert_eq!(
            resp.declare(d_foreign, t0 + 10),
            Err(TakeoverError::KeyNotInLineage(k_foreign))
        );

        // SuspicionAfterDetection
        let d_future = Declaration {
            incident_id: "inc-fut".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: t0 + 50,
        };
        prop_assert_eq!(
            resp.declare(d_future, t0 + 10),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // DuplicateIncident after a valid declaration
        let d_ok = Declaration {
            incident_id: "inc-1".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([k1]),
            },
            suspected_from: t0,
        };
        prop_assert!(resp.declare(d_ok.clone(), t0 + 10).is_ok());
        prop_assert_eq!(
            resp.declare(d_ok, t0 + 11),
            Err(TakeoverError::DuplicateIncident("inc-1".to_owned()))
        );
    }

    #[test]
    fn key_compromise_revokes_only_leaked_key_and_partitions_blast_radius(
        seed1 in prop::array::uniform32(any::<u8>()),
        seed2 in prop::array::uniform32(any::<u8>()),
        obj_prior in prop::array::uniform32(any::<u8>()),
        obj_suspect in prop::array::uniform32(any::<u8>()),
        t0 in 100_u64..1_000_u64,
    ) {
        let k1 = vk(seed1);
        let k2 = vk(seed2);
        prop_assume!(k1 != k2);
        prop_assume!(obj_prior != obj_suspect);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.enroll_server("srv-a", k1, t0), Ok(()));
        prop_assert_eq!(resp.rotate("srv-a", k2, t0 + 5, 100), Ok(()));

        // Admit one record before suspected_from and one at/after suspected_from using k1.
        prop_assert_eq!(
            resp.admit("rec-prior", obj_prior, k1, "srv-a", t0 + 10, None, b"p".to_vec()),
            Ok(())
        );
        prop_assert_eq!(
            resp.admit("rec-suspect", obj_suspect, k1, "srv-a", t0 + 30, None, b"s".to_vec()),
            Ok(())
        );

        let decl = Declaration {
            incident_id: "inc-kc".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([k1]),
            },
            suspected_from: t0 + 20,
        };
        let br_res = resp.declare(decl, t0 + 40);
        prop_assert!(br_res.is_ok());
        if let Ok(br) = br_res {
            prop_assert_eq!(br.cause, Cause::KeyCompromise);
            prop_assert!(!br.is_empty());
            prop_assert_eq!(br.record_count(), 2);
            prop_assert_eq!(br.object_count(), 2);
            prop_assert_eq!(br.count_in_window(Window::Prior), 1);
            prop_assert_eq!(br.count_in_window(Window::Suspect), 1);
            prop_assert!(br.in_window(Window::Prior).contains("rec-prior"));
            prop_assert!(br.in_window(Window::Suspect).contains("rec-suspect"));
            prop_assert_eq!(
                br.count_in_window(Window::Prior) + br.count_in_window(Window::Suspect),
                br.record_count()
            );
        }

        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert!(resp.incident("inc-kc").is_some());
        prop_assert!(resp.blast_radius("inc-kc").is_some());

        // Compromised key k1 is refused; uncompromised rotated key k2 stays allowed.
        prop_assert_eq!(resp.decision(&k1, "srv-a", t0 + 45), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-a", t0 + 45), Ok(()));
    }

    #[test]
    fn server_takeover_and_undetermined_disable_peer_and_block_admission(
        seed1 in prop::array::uniform32(any::<u8>()),
        seed2 in prop::array::uniform32(any::<u8>()),
        obj_id in prop::array::uniform32(any::<u8>()),
        t0 in 100_u64..1_000_u64,
        undetermined in any::<bool>(),
    ) {
        let k1 = vk(seed1);
        let k2 = vk(seed2);
        prop_assume!(k1 != k2);

        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.enroll_server("srv-h", k1, t0), Ok(()));
        prop_assert_eq!(resp.rotate("srv-h", k2, t0 + 5, 100), Ok(()));

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };

        let decl = Declaration {
            incident_id: "inc-hostile".to_owned(),
            server: "srv-h".to_owned(),
            kind,
            suspected_from: t0,
        };
        let br_res = resp.declare(decl, t0 + 20);
        prop_assert!(br_res.is_ok());
        if let Ok(br) = br_res {
            prop_assert_eq!(br.cause, expected_cause);
        }

        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        if let Some(inc) = resp.incident("inc-hostile") {
            prop_assert!(inc.peer_disabled);
            prop_assert!(inc.touches(&k1, "srv-h"));
            prop_assert!(inc.touches(&k2, "srv-h"));
        }

        // Subsequent admission from the hostile server is refused.
        prop_assert!(matches!(
            resp.admit("rec-new", obj_id, k2, "srv-h", t0 + 25, None, b"x".to_vec()),
            Err(TakeoverError::Refused(_))
        ));
    }
}

//! Property-based edge-case tests for `id_worlds::world_session::preflight`.
//!
//! Exercises `WorldService::preflight_manifest` determinism, canonical JSON
//! round-trip parity (`WorldPreflightManifest::from_canonical_json`),
//! distinctness across world IDs, and absence of secret-key leakage.

use id_caps::session_synth::WorldPreflightManifest;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `WorldService::preflight_manifest` is deterministic for any valid world
    /// ID and produces a non-empty BLAKE3 hex digest and RFC 9110 ETag.
    #[test]
    fn preflight_manifest_is_deterministic_for_same_world_id(
        world_name in arb_world_id(),
        world_id in arb_world_id(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            prop_assert!(false, "tokio runtime build should succeed");
            return Ok(());
        };

        let res = rt.block_on(async {
            let core = WorldCore::new(&world_name, WorldLimits::default())?;
            let svc = WorldService::new(WorldHandle::spawn(core), None);
            let m1 = svc.preflight_manifest(&world_id).await?;
            let m2 = svc.preflight_manifest(&world_id).await?;
            Ok::<(String, String, String, String), anyhow::Error>((
                m1.manifest_digest_hex().to_owned(),
                m2.manifest_digest_hex().to_owned(),
                m1.etag(),
                m2.etag(),
            ))
        });

        prop_assert!(res.is_ok(), "preflight_manifest failed");
        if let Ok((d1, d2, e1, e2)) = res {
            prop_assert_eq!(d1.len(), 64);
            prop_assert_eq!(&d1, &d2);
            prop_assert!(!e1.is_empty());
            prop_assert_eq!(&e1, &e2);
        }
    }

    /// Serializing a `WorldPreflightManifest` to JSON and parsing it back via
    /// `WorldPreflightManifest::from_canonical_json` preserves both the
    /// manifest digest and ETag, and never leaks `"seed"`.
    #[test]
    fn preflight_manifest_canonical_json_roundtrip_preserves_digest_and_omits_seed(
        world_name in arb_world_id(),
        world_id in arb_world_id(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            prop_assert!(false, "tokio runtime build should succeed");
            return Ok(());
        };

        let res = rt.block_on(async {
            let core = WorldCore::new(&world_name, WorldLimits::default())?;
            let svc = WorldService::new(WorldHandle::spawn(core), Some("admin-secret".to_owned()));
            let manifest = svc.preflight_manifest(&world_id).await?;
            let json_str = serde_json::to_string(&manifest)?;
            let parsed =
                WorldPreflightManifest::from_canonical_json(&json_str, &PROVIDER_REGISTRY)?;
            Ok::<(String, String, String, String, String), anyhow::Error>((
                manifest.manifest_digest_hex().to_owned(),
                parsed.manifest_digest_hex().to_owned(),
                manifest.etag(),
                parsed.etag(),
                json_str,
            ))
        });

        prop_assert!(res.is_ok(), "preflight manifest round-trip failed");
        if let Ok((d1, d2, e1, e2, json_str)) = res {
            prop_assert_eq!(d1, d2);
            prop_assert_eq!(e1, e2);
            prop_assert!(!json_str.contains("\"seed\""));
            prop_assert!(!json_str.contains("admin-secret"));
        }
    }

    /// Distinct `world_id` arguments to `WorldService::preflight_manifest`
    /// produce distinct content-addressed manifest digests and ETags.
    #[test]
    fn preflight_manifest_distinct_world_ids_produce_distinct_digests(
        id_a in arb_world_id(),
        id_b in arb_world_id(),
    ) {
        prop_assume!(id_a != id_b);
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            prop_assert!(false, "tokio runtime build should succeed");
            return Ok(());
        };

        let res = rt.block_on(async {
            let core = WorldCore::new("arena", WorldLimits::default())?;
            let svc = WorldService::new(WorldHandle::spawn(core), None);
            let ma = svc.preflight_manifest(&id_a).await?;
            let mb = svc.preflight_manifest(&id_b).await?;
            Ok::<(String, String, String, String), anyhow::Error>((
                ma.manifest_digest_hex().to_owned(),
                mb.manifest_digest_hex().to_owned(),
                ma.etag(),
                mb.etag(),
            ))
        });

        prop_assert!(res.is_ok(), "preflight_manifest failed");
        if let Ok((da, db, ea, eb)) = res {
            prop_assert_ne!(da, db);
            prop_assert_ne!(ea, eb);
        }
    }
}

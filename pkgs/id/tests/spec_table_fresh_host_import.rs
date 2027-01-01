//! Spec-derived test table for `id_core::fresh_host_import` (Refs #20793, #20785).
//!
//! Covers:
//! - `chain_entry_name` zero-padded 20-digit formatting.
//! - `plan_fresh_host_import` happy path: head tracking, negotiated required +
//!   offered optional capabilities, and declined unoffered optional capabilities.
//! - Deterministic refusal precedence table:
//!   `MissingManifest`, `BadManifest`, `EmptyChain`, `ChainBroken`,
//!   `ChainEntryMissing`, `ChainDigestMismatch`, `MissingCapabilities`,
//!   `NeedsForbiddenHost` (exact host and subdomain match).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::fresh_host_import::{
    ChainLink, FreshImportRefusal, HostProfile, PORTABLE_MANIFEST_ENTRY, PortableManifest,
    chain_entry_name, plan_fresh_host_import,
};
use id_core::idbundle::IdBundleV1;

fn b3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn pack_bundle(manifest: &PortableManifest, extra_entries: Vec<(String, Vec<u8>)>) -> IdBundleV1 {
    let Ok(manifest_bytes) = serde_json::to_vec(manifest) else {
        panic!("manifest serialize");
    };
    let mut raw = vec![(
        PORTABLE_MANIFEST_ENTRY.to_owned(),
        "application/json".to_owned(),
        manifest_bytes,
    )];
    for (name, bytes) in extra_entries {
        raw.push((name, "application/octet-stream".to_owned(), bytes));
    }
    let Ok(bundle) = IdBundleV1::pack("bundle-alpha", "author-1", raw) else {
        panic!("IdBundleV1::pack must succeed");
    };
    bundle
}

#[test]
fn chain_entry_name_and_happy_path_negotiation() {
    assert_eq!(chain_entry_name(0), "chain/00000000000000000000");
    assert_eq!(chain_entry_name(42), "chain/00000000000000000042");

    let link0_bytes = b"genesis-link-payload".to_vec();
    let link1_bytes = b"second-link-payload".to_vec();
    let d0 = b3_hex(&link0_bytes);
    let d1 = b3_hex(&link1_bytes);

    let manifest = PortableManifest {
        chain: vec![
            ChainLink {
                seq: 0,
                prev: None,
                digest: d0.clone(),
            },
            ChainLink {
                seq: 1,
                prev: Some(d0),
                digest: d1.clone(),
            },
        ],
        required_capabilities: set_of(&["storage", "sync"]),
        optional_capabilities: set_of(&["search", "relay"]),
        service_endpoints: vec!["https://selfhosted.example/id".to_owned()],
    };
    let bundle = pack_bundle(
        &manifest,
        vec![
            (chain_entry_name(0), link0_bytes),
            (chain_entry_name(1), link1_bytes),
        ],
    );
    let host = HostProfile {
        offered: set_of(&["storage", "sync", "search"]),
        forbidden_hosts: set_of(&["backstop.invalid"]),
    };

    let Ok(plan) = plan_fresh_host_import(&bundle, &host) else {
        panic!("valid portable bundle must plan cleanly");
    };
    assert_eq!(plan.bundle_id, "bundle-alpha");
    assert_eq!(plan.head_seq, 1);
    assert_eq!(plan.head_digest, d1);
    assert_eq!(plan.negotiated, set_of(&["storage", "sync", "search"]));
    assert_eq!(plan.declined, set_of(&["relay"]));
}

#[test]
fn fresh_host_import_refusal_table() {
    let host_full = HostProfile {
        offered: set_of(&["storage", "sync"]),
        forbidden_hosts: set_of(&["backstop.invalid"]),
    };

    // 1. MissingManifest.
    let Ok(no_manifest) = IdBundleV1::pack(
        "b-no-manifest",
        "author",
        vec![(
            "other.txt".to_owned(),
            "text/plain".to_owned(),
            b"hi".to_vec(),
        )],
    ) else {
        panic!("pack");
    };
    assert_eq!(
        plan_fresh_host_import(&no_manifest, &host_full),
        Err(FreshImportRefusal::MissingManifest)
    );

    // 2. BadManifest.
    let Ok(bad_manifest) = IdBundleV1::pack(
        "b-bad-manifest",
        "author",
        vec![(
            PORTABLE_MANIFEST_ENTRY.to_owned(),
            "application/json".to_owned(),
            b"{not-json".to_vec(),
        )],
    ) else {
        panic!("pack");
    };
    assert!(matches!(
        plan_fresh_host_import(&bad_manifest, &host_full),
        Err(FreshImportRefusal::BadManifest(_))
    ));

    // 3. EmptyChain.
    let empty_bundle = pack_bundle(&PortableManifest::default(), Vec::new());
    assert_eq!(
        plan_fresh_host_import(&empty_bundle, &host_full),
        Err(FreshImportRefusal::EmptyChain)
    );

    // 4. ChainBroken (seq 0 with non-None prev).
    let link0_bytes = b"link-0".to_vec();
    let d0 = b3_hex(&link0_bytes);
    let broken_manifest = PortableManifest {
        chain: vec![ChainLink {
            seq: 0,
            prev: Some("0".repeat(64)),
            digest: d0.clone(),
        }],
        ..PortableManifest::default()
    };
    let broken_bundle = pack_bundle(
        &broken_manifest,
        vec![(chain_entry_name(0), link0_bytes.clone())],
    );
    assert_eq!(
        plan_fresh_host_import(&broken_bundle, &host_full),
        Err(FreshImportRefusal::ChainBroken { seq: 0 })
    );

    // 5. ChainEntryMissing.
    let missing_entry_manifest = PortableManifest {
        chain: vec![ChainLink {
            seq: 0,
            prev: None,
            digest: d0.clone(),
        }],
        ..PortableManifest::default()
    };
    let missing_entry_bundle = pack_bundle(&missing_entry_manifest, Vec::new());
    assert_eq!(
        plan_fresh_host_import(&missing_entry_bundle, &host_full),
        Err(FreshImportRefusal::ChainEntryMissing { seq: 0 })
    );

    // 6. ChainDigestMismatch.
    let mismatch_manifest = PortableManifest {
        chain: vec![ChainLink {
            seq: 0,
            prev: None,
            digest: "f".repeat(64),
        }],
        ..PortableManifest::default()
    };
    let mismatch_bundle = pack_bundle(
        &mismatch_manifest,
        vec![(chain_entry_name(0), link0_bytes.clone())],
    );
    assert_eq!(
        plan_fresh_host_import(&mismatch_bundle, &host_full),
        Err(FreshImportRefusal::ChainDigestMismatch { seq: 0 })
    );

    // 7. MissingCapabilities (sorted).
    let cap_manifest = PortableManifest {
        chain: vec![ChainLink {
            seq: 0,
            prev: None,
            digest: d0.clone(),
        }],
        required_capabilities: set_of(&["storage", "zebra", "alpha"]),
        ..PortableManifest::default()
    };
    let cap_bundle = pack_bundle(
        &cap_manifest,
        vec![(chain_entry_name(0), link0_bytes.clone())],
    );
    assert_eq!(
        plan_fresh_host_import(&cap_bundle, &host_full),
        Err(FreshImportRefusal::MissingCapabilities {
            missing: vec!["alpha".to_owned(), "zebra".to_owned()],
        })
    );

    // 8. NeedsForbiddenHost (subdomain match).
    let forbidden_manifest = PortableManifest {
        chain: vec![ChainLink {
            seq: 0,
            prev: None,
            digest: d0,
        }],
        service_endpoints: vec!["https://api.backstop.invalid:8443/v1".to_owned()],
        ..PortableManifest::default()
    };
    let forbidden_bundle = pack_bundle(
        &forbidden_manifest,
        vec![(chain_entry_name(0), link0_bytes)],
    );
    assert_eq!(
        plan_fresh_host_import(&forbidden_bundle, &host_full),
        Err(FreshImportRefusal::NeedsForbiddenHost {
            endpoint: "https://api.backstop.invalid:8443/v1".to_owned(),
            host: "backstop.invalid".to_owned(),
        })
    );
}

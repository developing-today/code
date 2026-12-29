//! Integration regression tests for `id_core::fresh_host_import` (Refs #22124).

use std::collections::BTreeSet;

use anyhow::Result;
use id_core::fresh_host_import::{
    ChainLink, FreshImportRefusal, HostProfile, PORTABLE_MANIFEST_ENTRY, PortableManifest,
    chain_entry_name, plan_fresh_host_import,
};
use id_core::idbundle::IdBundleV1;

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn build_links(payloads: &[&[u8]]) -> Vec<ChainLink> {
    let mut links = Vec::new();
    for (seq, payload) in payloads.iter().enumerate() {
        let prev = links.last().map(|l: &ChainLink| l.digest.clone());
        links.push(ChainLink {
            seq: seq as u64,
            prev,
            digest: blake3::hash(payload).to_hex().to_string(),
        });
    }
    links
}

fn pack_bundle(payloads: &[&[u8]], manifest: &PortableManifest) -> Result<IdBundleV1> {
    let mut entries: Vec<(String, String, Vec<u8>)> = payloads
        .iter()
        .enumerate()
        .map(|(seq, payload)| {
            (
                chain_entry_name(seq as u64),
                String::from("application/octet-stream"),
                payload.to_vec(),
            )
        })
        .collect();
    entries.push((
        PORTABLE_MANIFEST_ENTRY.to_owned(),
        String::from("application/json"),
        serde_json::to_vec(manifest)?,
    ));
    Ok(IdBundleV1::pack("world-2314z", "author-1", entries)?)
}

#[test]
fn valid_bundle_negotiates_capabilities_and_records_head() -> Result<()> {
    let payloads: [&[u8]; 2] = [b"genesis-block", b"second-block"];
    let links = build_links(&payloads);
    let expected_head_digest = links[1].digest.clone();

    let manifest = PortableManifest {
        chain: links,
        required_capabilities: str_set(&["store.read", "net.serve"]),
        optional_capabilities: str_set(&["search.index", "media.thumb"]),
        service_endpoints: vec![String::from("https://node.independent.example/world")],
    };
    let bundle = pack_bundle(&payloads, &manifest)?;

    let host = HostProfile {
        offered: str_set(&["store.read", "net.serve", "search.index"]),
        forbidden_hosts: str_set(&["backstop.central.example"]),
    };

    let plan = plan_fresh_host_import(&bundle, &host)?;
    assert_eq!(plan.bundle_id, "world-2314z");
    assert_eq!(plan.head_seq, 1);
    assert_eq!(plan.head_digest, expected_head_digest);
    assert_eq!(
        plan.negotiated,
        str_set(&["store.read", "net.serve", "search.index"])
    );
    assert_eq!(plan.declined, str_set(&["media.thumb"]));
    Ok(())
}

#[test]
fn fresh_host_import_refuses_broken_chain_missing_caps_and_forbidden_hosts() -> Result<()> {
    let payloads: [&[u8]; 2] = [b"genesis", b"next"];

    // 1. Empty chain refused.
    let empty_manifest = PortableManifest::default();
    let empty_bundle = pack_bundle(&[], &empty_manifest)?;
    assert_eq!(
        plan_fresh_host_import(&empty_bundle, &HostProfile::default()),
        Err(FreshImportRefusal::EmptyChain)
    );

    // 2. Digest mismatch refused.
    let mut bad_links = build_links(&payloads);
    bad_links[1].digest = blake3::hash(b"wrong-bytes").to_hex().to_string();
    let bad_manifest = PortableManifest {
        chain: bad_links,
        ..PortableManifest::default()
    };
    let bad_bundle = pack_bundle(&payloads, &bad_manifest)?;
    assert_eq!(
        plan_fresh_host_import(&bad_bundle, &HostProfile::default()),
        Err(FreshImportRefusal::ChainDigestMismatch { seq: 1 })
    );

    // 3. Missing required capability refused.
    let cap_manifest = PortableManifest {
        chain: build_links(&payloads),
        required_capabilities: str_set(&["store.read", "crypto.hsm"]),
        ..PortableManifest::default()
    };
    let cap_bundle = pack_bundle(&payloads, &cap_manifest)?;
    let partial_host = HostProfile {
        offered: str_set(&["store.read"]),
        forbidden_hosts: BTreeSet::new(),
    };
    assert_eq!(
        plan_fresh_host_import(&cap_bundle, &partial_host),
        Err(FreshImportRefusal::MissingCapabilities {
            missing: vec![String::from("crypto.hsm")],
        })
    );

    // 4. Subdomain of a forbidden host is refused.
    let forbidden_manifest = PortableManifest {
        chain: build_links(&payloads),
        service_endpoints: vec![String::from(
            "https://api.backstop.central.example:443/sync",
        )],
        ..PortableManifest::default()
    };
    let forbidden_bundle = pack_bundle(&payloads, &forbidden_manifest)?;
    let strict_host = HostProfile {
        offered: BTreeSet::new(),
        forbidden_hosts: str_set(&["backstop.central.example"]),
    };
    assert_eq!(
        plan_fresh_host_import(&forbidden_bundle, &strict_host),
        Err(FreshImportRefusal::NeedsForbiddenHost {
            endpoint: String::from("https://api.backstop.central.example:443/sync"),
            host: String::from("backstop.central.example"),
        })
    );
    Ok(())
}

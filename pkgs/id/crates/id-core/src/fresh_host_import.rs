//! Fresh-host import plan for portable state (IDEA-0071, #22124).
//!
//! A host that has never seen this state before must be able to import a
//! portable [`IdBundleV1`], verify its chain, settle which capabilities it
//! will serve, and do all of that without contacting a privileged backstop.
//! [`plan_fresh_host_import`] is the pure gate in front of that import: it
//! reads only the bundle and the host's own profile, so the same bundle gives
//! the same verdict on every independent host with the same profile.
//!
//! The bundle carries a manifest entry at [`PORTABLE_MANIFEST_ENTRY`] and one
//! entry per chain link at [`chain_entry_name`]. The manifest lists the links;
//! each link's digest is checked against its entry's BLAKE3 digest, so the
//! chain is verified from the bundle's own content rather than from the
//! manifest's word.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::idbundle::{IdBundleError, IdBundleV1};

/// Bundle entry that holds the [`PortableManifest`] as JSON.
pub const PORTABLE_MANIFEST_ENTRY: &str = "portable/manifest.json";

/// Bundle entry name for the chain link with sequence number `seq`.
#[must_use]
pub fn chain_entry_name(seq: u64) -> String {
    format!("chain/{seq:020}")
}

/// One link of the portable state's hash chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainLink {
    /// Position in the chain, starting at 0.
    pub seq: u64,
    /// Digest of the previous link; `None` only for the first link.
    pub prev: Option<String>,
    /// BLAKE3 digest of this link's bundle entry.
    pub digest: String,
}

/// What the portable state needs from a host that serves it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableManifest {
    /// The chain links, oldest first.
    pub chain: Vec<ChainLink>,
    /// Capabilities a host must offer to serve this state at all.
    pub required_capabilities: BTreeSet<String>,
    /// Capabilities the state can use but can be served without.
    pub optional_capabilities: BTreeSet<String>,
    /// Endpoints the state names for serving peers (URLs or bare hosts).
    pub service_endpoints: Vec<String>,
}

/// The importing host's own profile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostProfile {
    /// Capabilities this host offers.
    pub offered: BTreeSet<String>,
    /// Hosts this import must never depend on, such as a hosted backstop.
    /// A subdomain of a listed host counts as that host.
    pub forbidden_hosts: BTreeSet<String>,
}

/// A fresh host's verdict that it can import and serve the bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreshHostPlan {
    /// The bundle's logical id.
    pub bundle_id: String,
    /// Sequence number of the chain head.
    pub head_seq: u64,
    /// Digest of the chain head.
    pub head_digest: String,
    /// Capabilities the host will serve: every required one plus the optional
    /// ones it offers.
    pub negotiated: BTreeSet<String>,
    /// Optional capabilities the host does not offer, served degraded.
    pub declined: BTreeSet<String>,
}

/// Why a fresh host refuses to import the bundle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FreshImportRefusal {
    /// The bundle itself failed verification.
    #[error("bundle failed verification: {0}")]
    Bundle(#[from] IdBundleError),
    /// The bundle has no portable manifest entry.
    #[error("bundle has no {PORTABLE_MANIFEST_ENTRY} entry")]
    MissingManifest,
    /// The manifest entry is not a valid manifest.
    #[error("portable manifest is invalid: {0}")]
    BadManifest(String),
    /// The manifest lists no chain links.
    #[error("portable manifest has an empty chain")]
    EmptyChain,
    /// A link is out of order or does not point at the link before it.
    #[error("chain is broken at link {seq}")]
    ChainBroken {
        /// The first link that does not follow its predecessor.
        seq: u64,
    },
    /// A link names no bundle entry.
    #[error("chain link {seq} has no bundle entry")]
    ChainEntryMissing {
        /// The link without an entry.
        seq: u64,
    },
    /// A link's digest is not its entry's digest.
    #[error("chain link {seq} does not match its bundle entry")]
    ChainDigestMismatch {
        /// The link whose digest disagrees.
        seq: u64,
    },
    /// The host lacks capabilities the state requires.
    #[error("host lacks required capabilities: {}", missing.join(", "))]
    MissingCapabilities {
        /// Required capabilities the host does not offer, sorted.
        missing: Vec<String>,
    },
    /// The state names an endpoint on a forbidden host.
    #[error("service endpoint {endpoint} depends on forbidden host {host}")]
    NeedsForbiddenHost {
        /// The endpoint as the manifest wrote it.
        endpoint: String,
        /// The forbidden host it falls under.
        host: String,
    },
}

/// Decide whether a fresh host can import and serve `bundle`.
///
/// The checks run in a fixed order: bundle integrity, manifest, chain order,
/// chain content, capabilities, then forbidden hosts. Nothing is written; a
/// caller imports with [`IdBundleV1::import_atomic_into`] only after this
/// returns `Ok`.
///
/// # Errors
///
/// Returns the first [`FreshImportRefusal`] the bundle hits.
pub fn plan_fresh_host_import(
    bundle: &IdBundleV1,
    host: &HostProfile,
) -> Result<FreshHostPlan, FreshImportRefusal> {
    bundle.verify()?;
    let manifest_entry = bundle
        .entries
        .iter()
        .find(|entry| entry.name == PORTABLE_MANIFEST_ENTRY)
        .ok_or(FreshImportRefusal::MissingManifest)?;
    let manifest: PortableManifest = serde_json::from_slice(&manifest_entry.bytes)
        .map_err(|err| FreshImportRefusal::BadManifest(err.to_string()))?;

    let head = check_chain(bundle, &manifest.chain)?;

    let missing: Vec<String> = manifest
        .required_capabilities
        .difference(&host.offered)
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(FreshImportRefusal::MissingCapabilities { missing });
    }

    for endpoint in &manifest.service_endpoints {
        let endpoint_host = endpoint_host(endpoint);
        if let Some(forbidden) = host
            .forbidden_hosts
            .iter()
            .find(|forbidden| host_matches(&endpoint_host, forbidden))
        {
            return Err(FreshImportRefusal::NeedsForbiddenHost {
                endpoint: endpoint.clone(),
                host: forbidden.clone(),
            });
        }
    }

    let offered_optional: BTreeSet<String> = manifest
        .optional_capabilities
        .intersection(&host.offered)
        .cloned()
        .collect();
    let declined = manifest
        .optional_capabilities
        .difference(&host.offered)
        .cloned()
        .collect();
    let negotiated = manifest
        .required_capabilities
        .union(&offered_optional)
        .cloned()
        .collect();

    Ok(FreshHostPlan {
        bundle_id: bundle.bundle_id.clone(),
        head_seq: head.seq,
        head_digest: head.digest.clone(),
        negotiated,
        declined,
    })
}

fn check_chain<'a>(
    bundle: &IdBundleV1,
    chain: &'a [ChainLink],
) -> Result<&'a ChainLink, FreshImportRefusal> {
    let mut previous: Option<&ChainLink> = None;
    for link in chain {
        let follows = match previous {
            None => link.seq == 0 && link.prev.is_none(),
            Some(before) => {
                link.seq == before.seq + 1 && link.prev.as_deref() == Some(before.digest.as_str())
            }
        };
        if !follows {
            return Err(FreshImportRefusal::ChainBroken { seq: link.seq });
        }
        let name = chain_entry_name(link.seq);
        let entry = bundle
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or(FreshImportRefusal::ChainEntryMissing { seq: link.seq })?;
        if entry.blake3 != link.digest {
            return Err(FreshImportRefusal::ChainDigestMismatch { seq: link.seq });
        }
        previous = Some(link);
    }
    previous.ok_or(FreshImportRefusal::EmptyChain)
}

/// The lowercase host of an endpoint: the scheme, user info, port, path,
/// query and a trailing dot are dropped.
fn endpoint_host(endpoint: &str) -> String {
    let rest = endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// Whether `host` is `forbidden` or one of its subdomains.
fn host_matches(host: &str, forbidden: &str) -> bool {
    let forbidden = forbidden.trim_end_matches('.').to_ascii_lowercase();
    if forbidden.is_empty() {
        return false;
    }
    host == forbidden
        || host
            .strip_suffix(forbidden.as_str())
            .is_some_and(|prefix| prefix.ends_with('.'))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;

    fn digest(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    fn links(payloads: &[&[u8]]) -> Vec<ChainLink> {
        let mut out: Vec<ChainLink> = Vec::new();
        for (seq, payload) in payloads.iter().enumerate() {
            let prev = out.last().map(|link| link.digest.clone());
            out.push(ChainLink {
                seq: seq as u64,
                prev,
                digest: digest(payload),
            });
        }
        out
    }

    fn bundle_with(payloads: &[&[u8]], manifest: &PortableManifest) -> IdBundleV1 {
        let mut entries: Vec<(String, String, Vec<u8>)> = payloads
            .iter()
            .enumerate()
            .map(|(seq, payload)| {
                (
                    chain_entry_name(seq as u64),
                    "application/octet-stream".to_owned(),
                    payload.to_vec(),
                )
            })
            .collect();
        entries.push((
            PORTABLE_MANIFEST_ENTRY.to_owned(),
            "application/json".to_owned(),
            serde_json::to_vec(manifest).expect("manifest serializes"),
        ));
        IdBundleV1::pack("world-1", "author", entries).expect("bundle packs")
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    const PAYLOADS: [&[u8]; 3] = [b"genesis", b"second", b"third"];

    fn manifest() -> PortableManifest {
        PortableManifest {
            chain: links(&PAYLOADS),
            required_capabilities: set(&["store.read", "net.serve"]),
            optional_capabilities: set(&["media.thumbnails", "search.index"]),
            service_endpoints: vec!["https://node.example.org:8443/world".to_owned()],
        }
    }

    fn host() -> HostProfile {
        HostProfile {
            offered: set(&["store.read", "net.serve", "search.index"]),
            forbidden_hosts: set(&["backstop.example.com"]),
        }
    }

    #[test]
    fn fresh_host_plans_import_and_negotiates_capabilities() {
        let bundle = bundle_with(&PAYLOADS, &manifest());
        let plan = plan_fresh_host_import(&bundle, &host()).expect("plan");
        assert_eq!(plan.bundle_id, "world-1");
        assert_eq!(plan.head_seq, 2);
        assert_eq!(plan.head_digest, digest(b"third"));
        assert_eq!(
            plan.negotiated,
            set(&["net.serve", "search.index", "store.read"])
        );
        assert_eq!(plan.declined, set(&["media.thumbnails"]));
    }

    #[test]
    fn tampered_bundle_is_refused_before_anything_else() {
        let mut bundle = bundle_with(&PAYLOADS, &manifest());
        bundle.entries[0].bytes = b"forged".to_vec();
        assert!(matches!(
            plan_fresh_host_import(&bundle, &host()),
            Err(FreshImportRefusal::Bundle(_))
        ));
    }

    #[test]
    fn missing_or_invalid_manifest_is_refused() {
        let entries = vec![(
            chain_entry_name(0),
            "application/octet-stream".to_owned(),
            b"genesis".to_vec(),
        )];
        let bare = IdBundleV1::pack("world-1", "author", entries).expect("bundle packs");
        assert_eq!(
            plan_fresh_host_import(&bare, &host()),
            Err(FreshImportRefusal::MissingManifest)
        );

        let entries = vec![(
            PORTABLE_MANIFEST_ENTRY.to_owned(),
            "application/json".to_owned(),
            b"{not json".to_vec(),
        )];
        let garbled = IdBundleV1::pack("world-1", "author", entries).expect("bundle packs");
        assert!(matches!(
            plan_fresh_host_import(&garbled, &host()),
            Err(FreshImportRefusal::BadManifest(_))
        ));

        let empty = PortableManifest::default();
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&[], &empty), &host()),
            Err(FreshImportRefusal::EmptyChain)
        );
    }

    #[test]
    fn chain_gaps_and_wrong_parents_are_refused() {
        let mut gap = manifest();
        gap.chain[2].seq = 3;
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&PAYLOADS, &gap), &host()),
            Err(FreshImportRefusal::ChainBroken { seq: 3 })
        );

        let mut wrong_parent = manifest();
        wrong_parent.chain[1].prev = Some(digest(b"elsewhere"));
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&PAYLOADS, &wrong_parent), &host()),
            Err(FreshImportRefusal::ChainBroken { seq: 1 })
        );

        let mut rooted_twice = manifest();
        rooted_twice.chain[0].prev = Some(digest(b"before"));
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&PAYLOADS, &rooted_twice), &host()),
            Err(FreshImportRefusal::ChainBroken { seq: 0 })
        );
    }

    #[test]
    fn chain_is_checked_against_bundle_content() {
        let longer = PortableManifest {
            chain: links(&[b"genesis", b"second", b"third", b"fourth"]),
            ..manifest()
        };
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&PAYLOADS, &longer), &host()),
            Err(FreshImportRefusal::ChainEntryMissing { seq: 3 })
        );

        let other = PortableManifest {
            chain: links(&[b"genesis", b"rewritten", b"third"]),
            ..manifest()
        };
        assert_eq!(
            plan_fresh_host_import(&bundle_with(&PAYLOADS, &other), &host()),
            Err(FreshImportRefusal::ChainDigestMismatch { seq: 1 })
        );
    }

    #[test]
    fn missing_required_capabilities_are_listed() {
        let bundle = bundle_with(&PAYLOADS, &manifest());
        let thin = HostProfile {
            offered: set(&["search.index"]),
            ..host()
        };
        assert_eq!(
            plan_fresh_host_import(&bundle, &thin),
            Err(FreshImportRefusal::MissingCapabilities {
                missing: vec!["net.serve".to_owned(), "store.read".to_owned()],
            })
        );
    }

    #[test]
    fn endpoints_on_a_forbidden_host_or_its_subdomains_are_refused() {
        for endpoint in [
            "https://backstop.example.com/relay",
            "wss://eu.Backstop.Example.com.:443/ws",
            "backstop.example.com",
            "https://user@relay.backstop.example.com?x=1",
        ] {
            let tied = PortableManifest {
                service_endpoints: vec![endpoint.to_owned()],
                ..manifest()
            };
            assert_eq!(
                plan_fresh_host_import(&bundle_with(&PAYLOADS, &tied), &host()),
                Err(FreshImportRefusal::NeedsForbiddenHost {
                    endpoint: endpoint.to_owned(),
                    host: "backstop.example.com".to_owned(),
                }),
                "{endpoint}"
            );
        }
    }

    #[test]
    fn lookalike_hosts_are_not_forbidden() {
        let free = PortableManifest {
            service_endpoints: vec![
                "https://notbackstop.example.com/".to_owned(),
                "https://backstop.example.com.evil.test/".to_owned(),
                "https://[2001:db8::1]:8443/".to_owned(),
            ],
            ..manifest()
        };
        assert!(plan_fresh_host_import(&bundle_with(&PAYLOADS, &free), &host()).is_ok());
    }

    #[test]
    fn same_bundle_gives_same_plan_on_independent_hosts() {
        let bundle = bundle_with(&PAYLOADS, &manifest());
        let first = plan_fresh_host_import(&bundle, &host()).expect("plan");
        let reread = IdBundleV1::from_bytes_verified(&bundle.to_bytes().expect("bytes"))
            .expect("round trip");
        let second = plan_fresh_host_import(&reread, &host()).expect("plan");
        assert_eq!(first, second);
    }

    #[test]
    fn fresh_host_import_types_reject_unknown_fields() {
        let link = ChainLink {
            seq: 0,
            prev: None,
            digest: digest(b"seed"),
        };
        let mut link_val = serde_json::to_value(&link).expect("serialize link");
        link_val
            .as_object_mut()
            .expect("link object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ChainLink>(link_val).is_err());

        let mut manifest_val =
            serde_json::to_value(manifest()).expect("serialize manifest");
        manifest_val
            .as_object_mut()
            .expect("manifest object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PortableManifest>(manifest_val).is_err());
    }
}

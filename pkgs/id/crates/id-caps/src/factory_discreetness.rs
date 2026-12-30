//! Factory Discreetness pre-flight verification and Sense-Key
//! attenuation (#21477, IDEA-0544).
//!
//! A KeyKOS-style *discreet factory* may be handed sensitive private
//! user data only after it is proven that the receiving app cannot
//! spirit that data away: the app must hold zero exfiltration
//! capabilities and zero state-writing capabilities in the closure it
//! can actually reach. This module is that pre-flight proof, built on
//! the existing used-capability machinery (#10923): a certified
//! [`UsedCaps`] scan of the app's static call-graph closure, paired
//! with the capability set its signed manifest declares.
//!
//! [`verify_factory_discreetness`] proves all of the following, and
//! refuses with a named reason otherwise:
//!
//! 1. The scan is *certified* and not partial, and it reached no
//!    dynamically computed capability name (`<unknown>`): an
//!    uncertified or dynamic closure proves nothing, in either
//!    direction.
//! 2. Everything the closure uses is declared in the manifest
//!    (`used − declared` is empty): a discreet factory holds no
//!    undeclared capability.
//! 3. The closure contains zero [`ImpurityKind::ExternalIo`] and zero
//!    [`ImpurityKind::StateWrite`] capabilities — the two impurity
//!    classes that could move private data out of the factory or
//!    persist it somewhere the user did not agree to. Pure
//!    capabilities and read-only ambient reads do not break
//!    discreetness: they cannot carry data away.
//!
//! The proof is a *pre-flight* result over a scan and a declaration;
//! it does not re-scan sources and it does not certify anything the
//! underlying scan did not certify.
//!
//! # Sense-Key attenuation
//!
//! A *sense key* is the read-only shadow of a sensory capability:
//! everything an app can reach through a sensory (ambient-read) path
//! must stay reachable only in read-only form. [`sense_key_projection`]
//! projects a purity partition onto the set of capabilities a sense
//! key may carry: the pure capabilities and the ambient reads. A
//! reached capability of any other impurity kind — state write,
//! external I/O, a cross-app bridge, or an unclassifiable name —
//! cannot be attenuated to a sense key, so the projection refuses
//! and names it, rather than widening the key.

use std::collections::BTreeSet;
use std::fmt;

use crate::used_caps::{PurityPartition, UsedCaps};
use crate::world_caps::ImpurityKind;

/// A completed Factory Discreetness proof: the exact sets that were
/// checked, so a caller can record what the proof covered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscreetnessProof {
    /// Every capability the certified closure uses.
    pub used: BTreeSet<String>,
    /// The manifest's declared capability set the closure was
    /// checked against.
    pub declared: BTreeSet<String>,
    /// The used capabilities that read ambient state but cannot
    /// write or exfiltrate; discreetness tolerates them.
    pub ambient_reads: BTreeSet<String>,
}

/// Why a Factory Discreetness proof was refused. Every variant names
/// the evidence, so a refusal can be recorded verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscreetnessRefusal {
    /// The used-capability scan is not certified, is partial, or
    /// reached a dynamically computed capability name: no proof can
    /// rest on it.
    UncertifiedScan,
    /// The closure uses capabilities the manifest does not declare.
    UndeclaredUse {
        /// `used − declared`, sorted.
        undeclared: BTreeSet<String>,
    },
    /// The closure reaches exfiltration capabilities
    /// ([`ImpurityKind::ExternalIo`]).
    ExfiltrationReachable {
        /// The offending capability names, sorted.
        capabilities: BTreeSet<String>,
    },
    /// The closure reaches state-writing capabilities
    /// ([`ImpurityKind::StateWrite`]).
    StateWriteReachable {
        /// The offending capability names, sorted.
        capabilities: BTreeSet<String>,
    },
}

impl fmt::Display for DiscreetnessRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UncertifiedScan => write!(
                f,
                "used-capability scan is not a certified, complete, static closure"
            ),
            Self::UndeclaredUse { undeclared } => write!(
                f,
                "closure uses undeclared capabilities: {}",
                undeclared
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::ExfiltrationReachable { capabilities } => write!(
                f,
                "closure reaches exfiltration (ExternalIo) capabilities: {}",
                capabilities
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::StateWriteReachable { capabilities } => write!(
                f,
                "closure reaches state-writing (StateWrite) capabilities: {}",
                capabilities
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl std::error::Error for DiscreetnessRefusal {}

/// Verify the Factory Discreetness precondition for handing an
/// untrusted app sensitive private data: a certified, complete,
/// static [`UsedCaps`] closure, fully declared by the app's manifest,
/// reaching zero exfiltration and zero state-writing capabilities.
///
/// The checks run in the order documented on the module: scan quality
/// first (an unsound scan proves nothing), declaration pairing
/// second, impurity classes last.
pub fn verify_factory_discreetness(
    used: &UsedCaps,
    declared: &BTreeSet<String>,
) -> Result<DiscreetnessProof, DiscreetnessRefusal> {
    let pairing = used.pair_with_declared(declared);
    if !used.certified() || used.partial() || pairing.unknown_use {
        return Err(DiscreetnessRefusal::UncertifiedScan);
    }
    if !pairing.under_declared.is_empty() {
        return Err(DiscreetnessRefusal::UndeclaredUse {
            undeclared: pairing.under_declared,
        });
    }
    let partition = used.partition_by_purity();
    let by_kind = |kind: ImpurityKind| -> BTreeSet<String> {
        partition
            .impurities
            .iter()
            .filter(|(_, reached_kind)| **reached_kind == kind)
            .map(|(name, _)| name.clone())
            .collect()
    };
    let unknown = by_kind(ImpurityKind::Unknown);
    if !unknown.is_empty() {
        return Err(DiscreetnessRefusal::UncertifiedScan);
    }
    let mut exfiltration = by_kind(ImpurityKind::ExternalIo);
    exfiltration.extend(by_kind(ImpurityKind::CrossAppBridge));
    if !exfiltration.is_empty() {
        return Err(DiscreetnessRefusal::ExfiltrationReachable {
            capabilities: exfiltration,
        });
    }
    let state_write = by_kind(ImpurityKind::StateWrite);
    if !state_write.is_empty() {
        return Err(DiscreetnessRefusal::StateWriteReachable {
            capabilities: state_write,
        });
    }
    Ok(DiscreetnessProof {
        used: used.used().clone(),
        declared: declared.clone(),
        ambient_reads: by_kind(ImpurityKind::AmbientRead),
    })
}

/// The read-only set a sense key may carry, projected from a purity
/// partition: pure capabilities plus ambient reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenseKeyProjection {
    /// Capabilities the sense key carries in read-only form.
    pub read_only: BTreeSet<String>,
}

/// Why a sense-key projection was refused: a reached capability
/// cannot be attenuated to read-only form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SenseKeyRefusal {
    /// The capability that cannot be attenuated.
    pub capability: String,
    /// Its impurity kind: anything other than pure or ambient-read.
    pub kind: ImpurityKind,
}

impl fmt::Display for SenseKeyRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "capability {} ({:?}) cannot be attenuated to a read-only sense key",
            self.capability, self.kind
        )
    }
}

impl std::error::Error for SenseKeyRefusal {}

/// Project a purity partition onto the capabilities a sense key may
/// carry. Everything reached through the sensory path stays
/// read-only: pure capabilities and ambient reads project through;
/// the first reached capability of any other impurity kind refuses
/// the whole projection (a sense key is never widened to cover it).
pub fn sense_key_projection(
    partition: &PurityPartition,
) -> Result<SenseKeyProjection, SenseKeyRefusal> {
    for (name, kind) in &partition.impurities {
        if *kind != ImpurityKind::AmbientRead {
            return Err(SenseKeyRefusal {
                capability: name.clone(),
                kind: *kind,
            });
        }
    }
    for name in &partition.used_impure {
        if !partition.impurities.contains_key(name) {
            return Err(SenseKeyRefusal {
                capability: name.clone(),
                kind: ImpurityKind::Unknown,
            });
        }
    }
    let mut read_only = partition.used_pure.clone();
    read_only.extend(partition.used_impure.iter().cloned());
    Ok(SenseKeyProjection { read_only })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn names(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn scan(used: &[&str], certified: bool) -> UsedCaps {
        UsedCaps::new_analyzer(
            names(used),
            certified,
            names(&["main.init", "main.wants"]),
            false,
            BTreeSet::new(),
        )
        .unwrap()
    }

    #[test]
    fn pure_and_ambient_read_closure_is_discreet() {
        // `layout.self` is pure; `fs.sandbox.read` is an ambient read.
        // Neither can exfiltrate or write state.
        let used = scan(&["layout.self", "fs.sandbox.read"], true);
        let proof = verify_factory_discreetness(&used, &names(&["layout.self", "fs.sandbox.read"]))
            .unwrap();
        assert_eq!(proof.used, names(&["layout.self", "fs.sandbox.read"]));
        assert_eq!(proof.ambient_reads, names(&["fs.sandbox.read"]));
    }

    #[test]
    fn uncertified_scan_proves_nothing() {
        let used = scan(&["layout.self"], false);
        assert_eq!(
            verify_factory_discreetness(&used, &names(&["layout.self"])),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );
    }

    #[test]
    fn undeclared_use_is_refused_and_named() {
        let used = scan(&["layout.self", "embed.slot"], true);
        assert_eq!(
            verify_factory_discreetness(&used, &names(&["layout.self"])),
            Err(DiscreetnessRefusal::UndeclaredUse {
                undeclared: names(&["embed.slot"]),
            })
        );
    }

    #[test]
    fn exfiltration_in_the_closure_is_refused_and_named() {
        // `exec.python` is ExternalIo in the catalog's purity table.
        let used = scan(&["layout.self", "exec.python"], true);
        assert_eq!(
            verify_factory_discreetness(&used, &names(&["layout.self", "exec.python"])),
            Err(DiscreetnessRefusal::ExfiltrationReachable {
                capabilities: names(&["exec.python"]),
            })
        );
    }

    #[test]
    fn state_write_in_the_closure_is_refused_and_named() {
        // `kv.set` is StateWrite in the catalog's purity table.
        let used = scan(&["layout.self", "kv.set"], true);
        assert_eq!(
            verify_factory_discreetness(&used, &names(&["layout.self", "kv.set"])),
            Err(DiscreetnessRefusal::StateWriteReachable {
                capabilities: names(&["kv.set"]),
            })
        );
    }

    #[test]
    fn sense_key_projects_pure_and_ambient_reads() {
        let used = scan(&["layout.self", "layout.inspect.page"], true);
        let projection = sense_key_projection(&used.partition_by_purity()).unwrap();
        assert_eq!(
            projection.read_only,
            names(&["layout.self", "layout.inspect.page"])
        );
    }

    #[test]
    fn sense_key_refuses_a_state_write_it_cannot_attenuate() {
        // `chat.say` is StateWrite: a sense key must never carry it.
        let used = scan(&["chat.say"], true);
        let refusal = sense_key_projection(&used.partition_by_purity()).unwrap_err();
        assert_eq!(refusal.capability, "chat.say");
        assert_eq!(refusal.kind, ImpurityKind::StateWrite);
    }

    #[test]
    fn cross_app_bridge_and_unknown_capabilities_are_refused_by_discreetness() {
        // `portal.send` is CrossAppBridge and can exfiltrate private data across app boundaries.
        let bridge = scan(&["layout.self", "portal.send"], true);
        assert_eq!(
            verify_factory_discreetness(&bridge, &names(&["layout.self", "portal.send"])),
            Err(DiscreetnessRefusal::ExfiltrationReachable {
                capabilities: names(&["portal.send"]),
            })
        );

        // An unknown capability fails closed as UncertifiedScan. Current
        // production represents a dynamically computed (unclassifiable)
        // reached name as `<unknown>` and only admits it on an uncertified
        // scan (`UsedCaps::new_analyzer` rejects unregistered names and
        // certified `<unknown>` records outright).
        let unknown = scan(&["layout.self", "<unknown>"], false);
        assert_eq!(
            verify_factory_discreetness(&unknown, &names(&["layout.self", "<unknown>"])),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );
    }

    #[test]
    fn sense_key_refuses_cross_app_bridge_and_unclassified_used_impure() {
        let bridge = scan(&["ipc.call"], true);
        let refusal = sense_key_projection(&bridge.partition_by_purity()).unwrap_err();
        assert_eq!(refusal.capability, "ipc.call");
        assert_eq!(refusal.kind, ImpurityKind::CrossAppBridge);

        let mut forged = scan(&["layout.self"], true).partition_by_purity();
        forged.used_impure.insert("unclassified.cap".to_owned());
        let forged_refusal = sense_key_projection(&forged).unwrap_err();
        assert_eq!(forged_refusal.capability, "unclassified.cap");
        assert_eq!(forged_refusal.kind, ImpurityKind::Unknown);
    }
}

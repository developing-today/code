//! Typed requests and the bundle manifest schema (spec §7.1).
//!
//! The CLI parses flags into these requests; the engine consumes
//! them. Nothing in the engine reads argv, the environment, or a
//! config file — in particular, **signer sources are explicit
//! request fields** (§24.3): an issuer or leaf creation request
//! cannot even be constructed without naming the directory that
//! holds the signing keys.

use crate::algorithm::AlgorithmId;
use crate::graph::CrossSigningMode;
use crate::timeparse::Rfc3339;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The manifest schema id written into every bundle (§7.1:
/// schema-versioned `manifest.json` is the canonical record).
pub const MANIFEST_SCHEMA: &str = "fleet-cert-manifest/v1";

/// An explicitly passed signer source (§24.3): the directory holding
/// a CA bundle's private keys (its `private/keys` directory, or an
/// external store directory named at creation time). Root/issuer
/// signing operations take this as a required argument — there is
/// no ambient key discovery anywhere in this crate.
#[derive(Debug, Clone)]
pub struct SignerSource {
    pub key_dir: PathBuf,
}

/// `cert root create` (§§6.2, 24.3).
#[derive(Debug, Clone)]
pub struct RootCreateRequest {
    /// Set name (sugar slice, 2026-12-14): the human name of the
    /// root SET this bundle belongs to. `None` keeps the historical
    /// behavior (the manifest name is derived from the organization
    /// and generation). When set, the manifest records it as the
    /// set identity (`name`/`slug` become the set name/slug) and
    /// `new-intermediate`/`new-leaf` resolve the set by it.
    pub set_name: Option<String>,
    /// Base domain for the set (sugar slice): recorded in the set
    /// manifest as `base_domain`; the publish host default and the
    /// future AIA/CDP base derive from it. `None` = the manifest
    /// carries no base domain (historical bundles).
    pub base_domain: Option<String>,
    pub organization: String,
    pub country: String,
    pub algorithms: Vec<AlgorithmId>,
    pub generation: u32,
    /// Partition label (`A`); a root set has one partition per
    /// generation in this slice.
    pub partition: String,
    pub cross_signing: CrossSigningMode,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// Root cross-certificate not-after (`--cross-not-after` /
    /// `--cross-valid-for`): `None` = the design cap
    /// `min(not_after, not_before + 15y)`; an explicit value past
    /// the cap is refused by the engine (#9163).
    pub cross_not_after: Option<Rfc3339>,
    /// The §24.1(1) explicit opt-in for legacy-gated algorithms.
    pub allow_legacy_root_strength: bool,
    /// Where private keys go: `None` = the bundle's own
    /// `private/keys`; `Some(dir)` = that external store directory
    /// (recorded in the manifest as a location class, never synced).
    pub private_store: Option<PathBuf>,
}

/// Issuer set purpose (§24.4): drives CN/OU derivation, EKU-less CA
/// profile, and (for web) optional permitted-DNS name constraints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssuerPurpose {
    General,
    WebServer,
}

impl IssuerPurpose {
    pub fn parse(input: &str) -> crate::Result<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "general" | "base" => Ok(IssuerPurpose::General),
            "web" | "web-server" | "webserver" => Ok(IssuerPurpose::WebServer),
            other => Err(crate::CertError::usage(format!(
                "unknown issuer purpose '{other}' (general | web-server)"
            ))),
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            IssuerPurpose::General => "general",
            IssuerPurpose::WebServer => "web-server",
        }
    }
}

/// `cert issuer create` (§§6.2, 24.4, 24.5).
#[derive(Debug, Clone)]
pub struct IssuerCreateRequest {
    /// The root bundle directory (public material + manifest).
    pub root_bundle: PathBuf,
    /// REQUIRED explicit signer source for the root keys (§24.3).
    pub root_signer: SignerSource,
    pub name: String,
    pub purpose: IssuerPurpose,
    pub ou: Option<String>,
    /// (algorithm, partition) key slots to create — resolved from
    /// the `--algorithms` × `--partitions` grammar by the caller
    /// ([`resolve_slots`]).
    pub slots: Vec<(AlgorithmId, String)>,
    pub cross_signing: CrossSigningMode,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    pub allow_legacy_root_strength: bool,
    /// Permitted DNS name constraints (web purpose, §24.4).
    pub permitted_dns: Vec<String>,
    pub private_store: Option<PathBuf>,
}

/// `cert leaf issue` (§§6.2, 24.6).
#[derive(Debug, Clone)]
pub struct LeafIssueRequest {
    /// The issuer bundle directory.
    pub issuer_bundle: PathBuf,
    /// REQUIRED explicit signer source for the issuer key (§24.3).
    pub issuer_signer: SignerSource,
    /// Leaf profile name (see [`crate::profile`]).
    pub profile: String,
    /// Delivery name (directory + manifest identity).
    pub name: String,
    pub common_name: Option<String>,
    pub dns_names: Vec<String>,
    /// IP address SANs (the broker profiles require a tailnet IP).
    pub ip_addresses: Vec<std::net::IpAddr>,
    /// A PKCS#10 CSR (PEM or DER) carrying a key generated on the
    /// subject's host. When set, the leaf certifies that key and no
    /// private key is generated or written; the CSR's own subject,
    /// SANs and extensions are ignored in favour of the request and
    /// the profile. The `broker-*` profiles require it.
    pub csr: Option<PathBuf>,
    /// Subject key algorithm; `None` = the profile's key algorithm.
    pub key_algorithm: Option<AlgorithmId>,
    /// Which issuer key signs: (algorithm, partition). `None` =
    /// (the leaf key algorithm if the profile's is a CA-supported
    /// pairing, else the first slot), partition A.
    pub issuer_algorithm: Option<AlgorithmId>,
    pub issuer_partition: Option<String>,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    pub private_store: Option<PathBuf>,
}

/// Resolve the `--algorithms` × `--partitions` grammar into key
/// slots (§24.4):
/// - partitions given → Cartesian product (the documented default:
///   `--algorithms ed25519,p256 --partitions A,B` gives every
///   algorithm both partitions);
/// - partitions omitted + a repeated algorithm in the list → the
///   repeats take successive partitions in input order
///   (`rsa,rsa,ed25519` → RSA A, RSA B, Ed25519 A);
/// - partitions omitted, no repeats → partition A for each.
pub fn resolve_slots(
    algorithms: &[AlgorithmId],
    partitions: Option<&[String]>,
) -> crate::Result<Vec<(AlgorithmId, String)>> {
    use std::collections::BTreeMap;
    match partitions {
        Some(parts) => {
            let mut out = Vec::new();
            for algo in algorithms {
                for part in parts {
                    let slot = (*algo, part.to_ascii_lowercase());
                    if out.contains(&slot) {
                        return Err(crate::CertError::usage(format!(
                            "duplicate issuer slot {} partition {}",
                            algo.name(),
                            part
                        )));
                    }
                    out.push(slot);
                }
            }
            Ok(out)
        }
        None => {
            let mut counts: BTreeMap<AlgorithmId, usize> = BTreeMap::new();
            let mut out = Vec::new();
            for algo in algorithms {
                let idx = counts.entry(*algo).or_insert(0);
                let part = crate::naming::partition_label(*idx);
                *idx += 1;
                out.push((*algo, part));
            }
            Ok(out)
        }
    }
}

/// The kind of a bundle (§7.1 `bundle_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BundleType {
    RootSet,
    IssuerSet,
    Leaf,
    /// A §3.5 trust-store install bundle: the program roots,
    /// repackaged for distribution to trust consumers (BT-2,
    /// #14400). Carries no key material, ever.
    Trust,
}

impl BundleType {
    pub fn as_str(&self) -> &'static str {
        match self {
            BundleType::RootSet => "root-set",
            BundleType::IssuerSet => "issuer-set",
            BundleType::Leaf => "leaf",
            BundleType::Trust => "trust",
        }
    }
}

/// One certificate in a bundle (§7.1 per-certificate record).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CertRecord {
    /// `root` | `root-cross` | `issuer` | `leaf`.
    pub role: String,
    /// Subject key algorithm.
    pub algorithm: AlgorithmId,
    /// Signing key algorithm (`None` = self-signed).
    pub signer_algorithm: Option<AlgorithmId>,
    /// Partition label (lowercase) of the subject key.
    pub partition: String,
    /// The variant a chain builder should prefer for this key.
    #[serde(default)]
    pub primary: bool,
    pub subject_dn: String,
    pub issuer_dn: String,
    pub serial_hex: String,
    pub ski_hex: String,
    pub aki_hex: String,
    pub fingerprint_sha256: String,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    pub is_ca: bool,
    pub path_len: Option<u8>,
    /// Bundle-relative PEM path.
    pub cert_path: String,
    /// Bundle-relative PKCS#8 path when the key lives in the bundle;
    /// `None` when the key lives in an external store.
    pub key_path: Option<String>,
}

/// One file in a bundle's index (§7.1 file index with checksums).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub path: String,
    pub kind: String,
    pub sha256: String,
    pub bytes: u64,
    /// `public` | `private` (§7.1 visibility).
    pub visibility: String,
}

/// A reference to a parent bundle (§7.1 `parent_refs`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParentRef {
    pub bundle_type: BundleType,
    pub bundle_id: String,
    pub name: String,
    /// SHA-256 fingerprints of the parent's anchor certificates.
    pub anchor_fingerprints: Vec<String>,
}

/// Which role a `fleet cert revoke` verb targets (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RevokeTarget {
    /// A leaf delivery: its `leaf` certificate is revoked.
    Leaf,
    /// An issuer set: every CA certificate in it is revoked.
    Issuer,
    /// A root set: every CA certificate in it (cross-certificates
    /// included) is revoked.
    Root,
}

impl RevokeTarget {
    pub fn parse(input: &str) -> crate::Result<Self> {
        match input.trim().to_ascii_lowercase().as_str() {
            "leaf" => Ok(RevokeTarget::Leaf),
            "issuer" => Ok(RevokeTarget::Issuer),
            "root" => Ok(RevokeTarget::Root),
            other => Err(crate::CertError::usage(format!(
                "unknown revoke target '{other}' (leaf | issuer | root)"
            ))),
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            RevokeTarget::Leaf => "leaf",
            RevokeTarget::Issuer => "issuer",
            RevokeTarget::Root => "root",
        }
    }
}

/// One revocation record (§6.1/§8: `revocations/` in the bundle
/// manifest). Records carry no secret: the subject certificate is
/// identified by its SHA-256 fingerprint, and the time the
/// revocation takes effect is explicit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevocationRecord {
    pub schema: String,
    /// What was revoked (`leaf` | `issuer` | `root`).
    pub target: String,
    /// Ready for reason-code use with CRLs (§14 follow-up).
    pub reason: String,
    pub revoked_at: Rfc3339,
    /// Label of the certificate in the bundle (`leaf`, `issuer`, ...).
    pub cert_role: String,
    pub subject_dn: String,
    pub serial_hex: String,
    pub fingerprint_sha256: String,
    pub algorithm: AlgorithmId,
    pub partition: String,
    /// Bundle-relative path of the revocation record itself.
    pub path: String,
}

/// The record-file schema id inside `revocations/`.
pub const REVOCATION_SCHEMA: &str = "fleet-cert-revocation/v1";

/// Reason codes accepted by `fleet cert revoke` (RFC 5280 §5.3.1
/// subset; `unspecified` is the default).
pub const REVOCATION_REASONS: &[&str] = &[
    "unspecified",
    "key-compromise",
    "ca-compromise",
    "affiliation-changed",
    "superseded",
    "cessation-of-operation",
    "privilege-withdrawn",
];

/// The canonical bundle manifest (§7.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub schema: String,
    pub bundle_id: String,
    pub bundle_type: BundleType,
    pub bundle_version: u32,
    pub name: String,
    pub slug: String,
    pub organization: String,
    pub country: String,
    pub purpose: Option<String>,
    pub generation: u32,
    /// Certificate revision within one key generation (§5.2 renew):
    /// a renewal reissues on the same keys and moves this to r2, r3,
    /// .. while `generation` stays put, so a renewed bundle never
    /// reads as a key rotation. 1 (and absent from the JSON) for a
    /// bundle that renews nothing.
    #[serde(default = "first_revision", skip_serializing_if = "is_first_revision")]
    pub revision: u32,
    /// The bundle id this bundle renews (the §5.2 predecessor trace).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<String>,
    pub created_at: Rfc3339,
    /// fleet-cert crate version that created the bundle.
    pub engine_version: String,
    pub parent: Option<ParentRef>,
    /// `bundle-private` | `external-store` | `host-local` (§7.1: the
    /// manifest records the custody class, never a secret value;
    /// `host-local` is a CSR-issued leaf whose key never left the
    /// subject's host).
    pub key_location: String,
    pub cross_signing: Option<String>,
    /// Base domain of the set this bundle belongs to (sugar slice,
    /// 2026-12-14): recorded on the ROOT SET manifest by
    /// `root create --domain` / `new-set --domain`; issuer and leaf
    /// manifests inherit it from their parent manifest at creation.
    /// Absent on bundles created before the sugar slice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_domain: Option<String>,
    pub certificates: Vec<CertRecord>,
    #[serde(default)]
    pub revocations: Vec<RevocationRecord>,
    pub files: Vec<FileRecord>,
    pub warnings: Vec<String>,
}

fn first_revision() -> u32 {
    1
}

fn is_first_revision(revision: &u32) -> bool {
    *revision == 1
}

/// `cert issuer renew` (§5.2): reissue every certificate of an
/// issuer set on the keys it already has. Renewal is key reuse, so
/// the request carries the explicit opt-in the spec requires; the
/// issuer keys are never regenerated, and only the root keys sign.
#[derive(Debug, Clone)]
pub struct IssuerRenewRequest {
    /// The issuer set being renewed (its manifest, public
    /// certificates and, for bundle-private custody, its keys).
    pub issuer_bundle: PathBuf,
    /// The root set the issuer set chains to.
    pub root_bundle: PathBuf,
    /// REQUIRED explicit signer source for the root keys (§24.3).
    pub root_signer: SignerSource,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// The §5.2 opt-in: renewal reissues on the same keys, which
    /// policy allows only when asked for in so many words.
    pub allow_key_reuse: bool,
}

/// `cert root renew` (§5.2): reissue every certificate of a root set
/// (the self-signed roots and the root-level cross-certificates) on
/// the keys it already has.
#[derive(Debug, Clone)]
pub struct RootRenewRequest {
    pub root_bundle: PathBuf,
    /// REQUIRED explicit signer source for the root keys (§24.3).
    pub root_signer: SignerSource,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// Cross-certificate not-after for the reissued crosses;
    /// `None` = the 15y design cap (#9163).
    pub cross_not_after: Option<Rfc3339>,
    /// The §5.2 key-reuse opt-in; renewal refuses without it.
    pub allow_key_reuse: bool,
}

/// `cert root rotate` (§5.2): a new root set with new keys, in the
/// next key generation, with the predecessor's algorithms, partition,
/// organization and cross-signing mode.
#[derive(Debug, Clone)]
pub struct RootRotateRequest {
    pub root_bundle: PathBuf,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// Cross-certificate not-after for the new generation's
    /// crosses; `None` = the 15y design cap (#9163).
    pub cross_not_after: Option<Rfc3339>,
    /// The §24.1(1) opt-in, needed again for a set with legacy roots.
    pub allow_legacy_root_strength: bool,
    /// Where the new keys go: `None` = the new bundle's own
    /// `private/keys`; `Some(dir)` = that external store directory.
    pub private_store: Option<PathBuf>,
}

/// `cert issuer rotate` (§5.2): a new key per slot of an issuer set,
/// in the next key generation, under the same root set.
#[derive(Debug, Clone)]
pub struct IssuerRotateRequest {
    /// The issuer set whose keys are replaced.
    pub issuer_bundle: PathBuf,
    /// The root set the issuer set chains to.
    pub root_bundle: PathBuf,
    /// REQUIRED explicit signer source for the root keys (§24.3).
    pub root_signer: SignerSource,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// The §24.1(1) opt-in, needed again for a set with legacy slots.
    pub allow_legacy_root_strength: bool,
    /// Where the new keys go: `None` = the new bundle's own
    /// `private/keys`; `Some(dir)` = that external store directory.
    pub private_store: Option<PathBuf>,
    /// When `root_bundle` is a rotation of the issuer set's root set:
    /// that predecessor root set, whose roots then also certify each
    /// new issuer key directly, so relying parties that still trust
    /// only the old roots validate the new leaves (the overlap).
    pub overlap_root_bundle: Option<PathBuf>,
    /// REQUIRED with `overlap_root_bundle`: the signer source for the
    /// predecessor root keys (§24.3).
    pub overlap_root_signer: Option<SignerSource>,
}

/// `cert leaf renew` (§5.2): reissue a leaf on the key it already
/// has. The profile, subject and SANs come from the leaf bundle; the
/// issuer key comes only from the explicit signer source (§24.3).
#[derive(Debug, Clone)]
pub struct LeafRenewRequest {
    /// The leaf bundle being renewed.
    pub leaf_bundle: PathBuf,
    /// The issuer set holding the issuer key that signed the leaf
    /// (the original set or a renewal of it).
    pub issuer_bundle: PathBuf,
    /// REQUIRED explicit signer source for the issuer key (§24.3).
    pub issuer_signer: SignerSource,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// The §5.2 key-reuse opt-in, as for issuer renew.
    pub allow_key_reuse: bool,
}

/// `cert leaf rotate` (§5.2): a new key for a leaf, in the next key
/// generation, with the same profile, subject, names and issuer slot
/// (algorithm and partition). The issuer set may be the original, a
/// renewal or a rotation of it.
#[derive(Debug, Clone)]
pub struct LeafRotateRequest {
    /// The leaf bundle whose key is replaced.
    pub leaf_bundle: PathBuf,
    /// The issuer set that signs the new leaf.
    pub issuer_bundle: PathBuf,
    /// REQUIRED explicit signer source for the issuer key (§24.3).
    pub issuer_signer: SignerSource,
    pub not_before: Rfc3339,
    pub not_after: Rfc3339,
    /// A CSR carrying the new key generated on the subject's host;
    /// required for leaves issued from a CSR (the broker profiles).
    pub csr: Option<PathBuf>,
    /// Where a generated key goes, as for leaf issue.
    pub private_store: Option<PathBuf>,
}

/// `cert publish plan` (§4.4): read-only publication rendering.
/// Never touches live endpoints; `host` is the proposed
/// distribution host (§4.1) and `dns_target` the optional operator
/// IP that makes the DNS record executable.
#[derive(Debug, Clone)]
pub struct PublishPlanRequest {
    pub bundle: PathBuf,
    pub host: String,
    pub dns_target: Option<String>,
}

/// `cert publish verify` (§4.4/§24.7): read-only mirror check of a
/// local published directory against the bundle manifest.
#[derive(Debug, Clone)]
pub struct PublishVerifyRequest {
    pub bundle: PathBuf,
    pub published_dir: PathBuf,
    pub host: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_cartesian_and_zipped() {
        let algos = [AlgorithmId::Ed25519, AlgorithmId::P256];
        let parts = vec!["a".to_string(), "b".to_string()];
        let slots = resolve_slots(&algos, Some(&parts)).unwrap();
        assert_eq!(slots.len(), 4);
        // Zipped repeats: rsa,rsa,ed25519 → A, B, A (§24.4).
        let algos = [
            AlgorithmId::Rsa4096,
            AlgorithmId::Rsa4096,
            AlgorithmId::Ed25519,
        ];
        let slots = resolve_slots(&algos, None).unwrap();
        assert_eq!(
            slots,
            vec![
                (AlgorithmId::Rsa4096, "a".to_string()),
                (AlgorithmId::Rsa4096, "b".to_string()),
                (AlgorithmId::Ed25519, "a".to_string()),
            ]
        );
    }
}

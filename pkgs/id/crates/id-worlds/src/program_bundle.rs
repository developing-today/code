//! Signed program bundles: one file that carries a program anywhere
//! (#8280; design of record `doc/2026-11-10T21-24-00Z_design_id_program_ecosystem/`,
//! decisions D1-D3).
//!
//! A bundle holds the payload (the program), a manifest stating the D1
//! identity (author key, name, version, content hash), the F12.7 ABI
//! descriptor, fork lineage, and Ed25519 signatures by the author (two required, one optional):
//!
//! - the **bundle signature** over the exact manifest bytes and the payload,
//!   so neither can change without breaking provenance (D2, D3: lineage is
//!   structural, not a removable courtesy field);
//! - the **module signature**, the F12.17 world-module signature over the
//!   payload ([`module_signing_message`]), so a sideloaded bundle installs
//!   into a world that keeps a publisher trust list without a second signing
//!   step; and
//! - the optional **release proof signature**, which binds the exact manifest
//!   bytes and SHA-256 of the installed payload for browser-side preflight.
//!
//! Everything here is a pure function over bytes: export, verify and fork
//! need no server, registry or network (invariant 1, "sideloading always
//! works"). `WorldService::install_bundle` (under the `sandbox` feature)
//! sideloads a verified bundle into a world and records its provenance.
//!
//! # File layout
//!
//! ```text
//! BUNDLE_MAGIC
//! u32 little-endian manifest length | manifest JSON
//! u32 little-endian seal length     | seal JSON
//! payload bytes (the rest of the file)
//! ```
//!
//! The manifest is signed as the exact bytes in the file, so verification
//! never depends on re-serialising it. Both JSON segments refuse duplicated
//! keys (#8794) and unknown fields.

use std::collections::BTreeSet;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Deserializer, Serialize, de};
use sha2::{Digest, Sha256};

use crate::world_session::{
    MAX_WORLD_MODULE_BYTES, ModuleSignature, decode_hex, encode_hex, module_hash,
    module_signing_message,
};

/// The first bytes of every bundle file.
pub const BUNDLE_MAGIC: &[u8] = b"developing-today/id-program-bundle/v1\n";

/// Domain separator for the bundle signature. The signed message is this
/// prefix, the BLAKE3 digest of the exact manifest bytes, then the BLAKE3
/// digest of the payload.
const BUNDLE_SIGNING_DOMAIN: &[u8] = b"developing-today/id-program-bundle/v1\0";
/// Browser-verifiable signature over the exact manifest and SHA-256 of the
/// installed module bytes. The ordinary bundle signature remains the server
/// verifier's BLAKE3-based record; this signature lets the browser bind the
/// same signed declaration to fetched bytes without trusting the host hash.
const RELEASE_PROOF_SIGNING_DOMAIN: &[u8] = b"developing-today/id-program-release-proof/v1\0";

/// Largest manifest segment accepted, in bytes.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// Largest seal segment accepted, in bytes. Two required hex signatures,
/// an optional release proof signature, and their field names fit in far less.
const MAX_SEAL_BYTES: usize = 1024;

/// Most ancestors a lineage may name. A fork of a fork carries the whole
/// chain (D3), so this bounds the manifest, not how often a program may be
/// forked in practice.
pub const MAX_LINEAGE_DEPTH: usize = 256;

/// Longest program name, in bytes.
pub const MAX_NAME_BYTES: usize = 128;

/// Longest licence statement, in bytes.
pub const MAX_LICENCE_BYTES: usize = 4096;

/// Longest discovery description, in bytes.
pub const MAX_DESCRIPTION_BYTES: usize = 4096;

/// Longest signed author changelog, in bytes (#8546, design v2 §6).
pub const MAX_CHANGELOG_BYTES: usize = 4096;

/// Most categories one manifest may assert.
pub const MAX_CATEGORIES: usize = 8;

/// Longest category, in bytes. A category is lower-case ASCII letters,
/// digits and `-`, so it reads the same in every registry's taxonomy.
pub const MAX_CATEGORY_BYTES: usize = 64;

/// The guest ABI family programs target today (F12.7, `examples/roc-world/ABI.md`).
pub const PLAZA_ABI_FAMILY: &str = "plaza";

/// The guest ABI version programs target today; `plaza_abi_version` returns it.
pub const PLAZA_ABI_VERSION: u32 = 1;

/// The compiler dialect of the pinned guest/library profile (IDEA-0010,
/// #22064): Roc source compiled for the plaza platform.
pub const PLAZA_COMPILER_DIALECT: &str = "roc-v1";

/// Guest ABI value returned by `plaza_compiler_dialect_version` for
/// [`PLAZA_COMPILER_DIALECT`].
pub const PLAZA_COMPILER_DIALECT_VERSION: u32 = 1;

/// The state codec of the pinned guest/library profile (IDEA-0010,
/// #22064): `plaza_snapshot` bytes are UTF-8 text, per
/// `examples/roc-world/ABI.md`.
pub const PLAZA_STATE_CODEC: &str = "utf8-text-v1";

/// Pre-v2 tagged JSON viewer identity reserved for future viewer-scoped
/// Plaza projection entrypoints (`examples/roc-world/ABI.md`). Plaza ABI v1
/// has no viewer-scoped projection exports; defining this wire value does
/// not enable or negotiate ABI v2.
///
/// This is a projection selector, not an authentication witness: callers must
/// derive it from the authenticated world session before calling a guest.
/// The explicit tagged JSON shape keeps the wire contract independent of Roc's
/// internal tag representation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Viewer {
    /// A participant seat identified by its world participant id.
    Seat { pid: u64 },
    /// A participant acting under an app-defined role.
    Role { pid: u64, role: String },
    /// A live spectator projection.
    Spectator,
    /// A public archive projection, which may have different disclosure rules
    /// from a live spectator.
    PublicArchive,
}

// Custom Deserialize avoids serde's silent ignoring of unknown fields on unit
// variants of internally tagged enums (serde-rs/serde#1703).
impl<'de> Deserialize<'de> for Viewer {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Kind,
            Pid,
            Role,
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Kind {
            Seat,
            Role,
            Spectator,
            PublicArchive,
        }

        struct ViewerVisitor;

        impl<'de> de::Visitor<'de> for ViewerVisitor {
            type Value = Viewer;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a tagged Viewer object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let mut kind: Option<Kind> = None;
                let mut pid: Option<u64> = None;
                let mut role: Option<String> = None;

                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Kind => {
                            if kind.is_some() {
                                return Err(de::Error::duplicate_field("kind"));
                            }
                            kind = Some(map.next_value::<Kind>()?);
                        }
                        Field::Pid => {
                            if pid.is_some() {
                                return Err(de::Error::duplicate_field("pid"));
                            }
                            pid = Some(map.next_value::<u64>()?);
                        }
                        Field::Role => {
                            if role.is_some() {
                                return Err(de::Error::duplicate_field("role"));
                            }
                            role = Some(map.next_value::<String>()?);
                        }
                    }
                }

                match kind.ok_or_else(|| de::Error::missing_field("kind"))? {
                    Kind::Seat => {
                        if role.is_some() {
                            return Err(de::Error::unknown_field("role", &["kind", "pid"]));
                        }
                        Ok(Viewer::Seat {
                            pid: pid.ok_or_else(|| de::Error::missing_field("pid"))?,
                        })
                    }
                    Kind::Role => Ok(Viewer::Role {
                        pid: pid.ok_or_else(|| de::Error::missing_field("pid"))?,
                        role: role.ok_or_else(|| de::Error::missing_field("role"))?,
                    }),
                    Kind::Spectator => {
                        if pid.is_some() {
                            return Err(de::Error::unknown_field("pid", &["kind"]));
                        }
                        if role.is_some() {
                            return Err(de::Error::unknown_field("role", &["kind"]));
                        }
                        Ok(Viewer::Spectator)
                    }
                    Kind::PublicArchive => {
                        if pid.is_some() {
                            return Err(de::Error::unknown_field("pid", &["kind"]));
                        }
                        if role.is_some() {
                            return Err(de::Error::unknown_field("role", &["kind"]));
                        }
                        Ok(Viewer::PublicArchive)
                    }
                }
            }
        }

        deserializer.deserialize_map(ViewerVisitor)
    }
}

/// Guest ABI value returned by `plaza_state_codec_version` for
/// [`PLAZA_STATE_CODEC`].
pub const PLAZA_STATE_CODEC_VERSION: u32 = 1;

/// A program's portable identity (D1): author key, per-author name, the
/// author's version claim, and the content hash that is the fact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramIdentity {
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// The program's name, scoped to its author.
    pub name: String,
    /// The author's monotonic version for this name.
    pub version: u64,
    /// BLAKE3 of the payload, lower-case hex (the world install hash).
    pub content_hash: String,
}

impl ProgramIdentity {
    /// The update channel is the author's program name; version and content
    /// hash identify a particular release, not a different channel.
    #[must_use]
    pub fn same_channel(&self, other: &Self) -> bool {
        self.author == other.author && self.name == other.name
    }
}

/// The F12.7 guest ABI a payload targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbiDescriptor {
    /// The ABI family, `plaza` today.
    pub family: String,
    /// The ABI version within the family.
    pub version: u32,
}

impl AbiDescriptor {
    /// The descriptor for the ABI every current world hosts.
    #[must_use]
    pub fn plaza_v1() -> Self {
        Self {
            family: PLAZA_ABI_FAMILY.to_owned(),
            version: PLAZA_ABI_VERSION,
        }
    }
}

/// The named guest/library profile a payload was built for (IDEA-0010,
/// #22064): the compiler dialect and state codec that, together with the
/// manifest's [`AbiDescriptor`] and D1 identity, pin what this build
/// hosts. A bundle that states no profile is a legacy bundle, admitted
/// under the recorded legacy profile — the same rule as a guest without
/// the `plaza_abi_version` getter. A bundle that states a profile this
/// build does not host is refused at the profile check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestProfile {
    /// The compiler dialect the payload was compiled from.
    pub compiler_dialect: String,
    /// The codec `plaza_snapshot` bytes are written in: the replay codec.
    pub state_codec: String,
}

impl GuestProfile {
    /// The profile every current guest targets: Roc source compiled for
    /// the plaza platform, with UTF-8 snapshot text as the state codec
    /// (`examples/roc-world/ABI.md`).
    #[must_use]
    pub fn plaza_v1() -> Self {
        Self {
            compiler_dialect: PLAZA_COMPILER_DIALECT.to_owned(),
            state_codec: PLAZA_STATE_CODEC.to_owned(),
        }
    }
}

/// The signed statement a bundle makes about its payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// The program's name, scoped to its author.
    pub name: String,
    /// The author's monotonic version for this name.
    pub version: u64,
    /// BLAKE3 of the payload, lower-case hex.
    pub content_hash: String,
    /// SHA-256 of the same payload, for clients that can verify the release
    /// proof with Web Crypto but do not ship a BLAKE3 implementation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_sha256: Option<String>,
    /// The guest ABI the payload targets.
    pub abi: AbiDescriptor,
    /// Every ancestor this program was forked from, oldest first; empty for
    /// an original. The last entry is the direct parent.
    pub lineage: Vec<ProgramIdentity>,
    /// The author's licence statement, recorded but not adjudicated (D3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    /// Discovery metadata: the author's description, signed with the
    /// manifest, so a registry may index it but never alter it (v2 §1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Author speech: optional signed changelog for this release (#8546,
    /// design v2 §6). Covered by the bundle signature over raw manifest
    /// bytes so any alteration breaks verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    /// Discovery metadata: the author's categories, signed with the
    /// manifest. An operator's own tags are a separate overlay (v3 G2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// The `http.fetch` sources this program declares it may fetch
    /// from (#18746), signed with the manifest: host entries in the
    /// operator allowlist's exact-match form, each with an optional
    /// capture lifetime. A fetch is admitted only when a declared
    /// source and the operator allowlist both admit it, so the
    /// declaration narrows — never widens — what an operator grants.
    /// Absent (the default) means the program declares no set and the
    /// allowlist alone decides, as before #18746.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub http_fetch_sources: Vec<crate::world_caps::HttpFetchSource>,
    /// The purity level this program declares for itself (#18744),
    /// signed with the manifest: the input classes a fresh re-run
    /// needs and whether the program has outward effects. Absent (the
    /// default) declares nothing and no level check applies. A present
    /// declaration is checked against the level derived from the
    /// program's used-capability scan by [`check_declared_level`] at
    /// install, and a declaration that does not cover the derived
    /// level refuses the install.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<id_caps::app_level::DeclaredLevel>,
    /// Optional, derived capability declaration for connect-time disclosure.
    /// Missing means the release is unknown to the browser and must be held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability_release: Option<CapabilityReleaseDeclaration>,
    /// The named guest/library profile this program was built for
    /// (IDEA-0010, #22064), signed with the manifest: the compiler
    /// dialect and state codec, pinned alongside the ABI descriptor
    /// and the D1 identity. Absent (the default) states no profile and
    /// the bundle is admitted as a legacy bundle; a stated profile that
    /// differs from [`GuestProfile::plaza_v1`] refuses the install at
    /// the profile check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<GuestProfile>,
}

/// Authoritative release inputs. `requested` comes from the signed program
/// build declaration; the platform bound is always derived from the shipped
/// provider registry, never supplied by the caller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityReleaseInputs {
    /// Names requested by the program release.
    pub requested: BTreeSet<String>,
    /// Names the release marks optional.
    pub optional: BTreeSet<String>,
}

/// Signed, versioned capability declaration for one immutable bundle module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityReleaseDeclaration {
    /// Module content identity this declaration describes.
    #[serde(rename = "module_hash")]
    pub release_identity: String,
    /// Version of the class table used to derive `message_set`.
    pub table_version: u32,
    /// Named provider profile whose complete bound is embedded below.
    pub platform_profile: String,
    /// Requested provider names from the release build metadata.
    pub requested: Vec<String>,
    /// Full platform provider bound, generated from the shipped provider table.
    pub platform_bound: Vec<String>,
    /// Requested names excluded from disclosure as optional.
    pub optional: Vec<String>,
    /// Sorted maximal class ids derived from requested ∪ platform_bound.
    pub message_set: Vec<String>,
}

impl BundleManifest {
    /// This program's own D1 identity.
    #[must_use]
    pub fn identity(&self) -> ProgramIdentity {
        ProgramIdentity {
            author: self.author.clone(),
            name: self.name.clone(),
            version: self.version,
            content_hash: self.content_hash.clone(),
        }
    }

    /// The direct parent, if this program is a fork.
    #[must_use]
    pub fn parent(&self) -> Option<&ProgramIdentity> {
        self.lineage.last()
    }
}

/// The two signatures a bundle carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seal {
    bundle_signature: String,
    module_signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    release_proof_signature: Option<String>,
}

/// What the author states when exporting or forking a program.
#[derive(Clone, Copy, Debug)]
pub struct ProgramSpec<'a> {
    /// The program's name, scoped to the signing author.
    pub name: &'a str,
    /// The signing author's version for this name.
    pub version: u64,
    /// An optional licence statement.
    pub licence: Option<&'a str>,
    /// An optional discovery description.
    pub description: Option<&'a str>,
    /// Discovery categories, each lower-case ASCII letters, digits and `-`.
    pub categories: &'a [&'a str],
    /// The `http.fetch` sources the author declares for this program
    /// (#18746 authoring plumbing): carried into the signed manifest
    /// exactly as stated and checked there by
    /// `check_http_fetch_sources`, so an author can make the
    /// declaration the manifest field has carried since the first
    /// slice. Empty (the common case) declares no set, and the
    /// operator allowlist alone decides admission.
    pub http_fetch_sources: &'a [crate::world_caps::HttpFetchSource],
    /// The purity level the author declares for this program
    /// (#18744 authoring plumbing): carried into the signed manifest
    /// exactly as stated and checked there by
    /// [`check_declared_level`] against the used-capability scan at
    /// install. `None` (the common case) declares no level.
    pub level: Option<&'a id_caps::app_level::DeclaredLevel>,
}

/// The check a bundle failed. Every refusal names exactly one.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BundleError {
    /// The file is not a well-formed bundle container.
    #[error("bundle refused at the framing check: {0}")]
    Framing(&'static str),
    /// The manifest or seal is malformed or states an invalid field.
    #[error("bundle refused at the manifest check: {0}")]
    Manifest(String),
    /// The manifest names an ABI this build does not host.
    #[error("bundle refused at the abi check: {0}")]
    Abi(String),
    /// The manifest states a guest/library profile this build does not host.
    #[error("bundle refused at the profile check: {0}")]
    Profile(String),
    /// The fork lineage is malformed.
    #[error("bundle refused at the lineage check: {0}")]
    Lineage(String),
    /// The payload is empty or too large.
    #[error("bundle refused at the payload check: {0}")]
    Payload(String),
    /// The payload's BLAKE3 hash differs from the manifest's content hash.
    #[error(
        "bundle refused at the content_hash check: the payload hashes to {actual}, the manifest states {stated}"
    )]
    ContentHash {
        /// The hash the manifest states.
        stated: String,
        /// The hash of the payload in the file.
        actual: String,
    },
    /// The manifest's declared level does not cover the level derived
    /// from the program's used-capability scan (#18744).
    #[error("bundle refused at the declared_level check: {0}")]
    DeclaredLevel(String),
    /// The bundle signature does not verify under the manifest's author key.
    #[error(
        "bundle refused at the bundle_signature check: the manifest and payload are not signed by the stated author"
    )]
    BundleSignature,
    /// The F12.17 module signature does not verify under the author key.
    #[error(
        "bundle refused at the module_signature check: the payload's module signature is not the stated author's"
    )]
    ModuleSignature,
}

impl BundleError {
    /// The stable name of the check that failed.
    #[must_use]
    pub const fn check(&self) -> &'static str {
        match self {
            Self::Framing(_) => "framing",
            Self::Manifest(_) => "manifest",
            Self::Abi(_) => "abi",
            Self::Profile(_) => "profile",
            Self::Lineage(_) => "lineage",
            Self::Payload(_) => "payload",
            Self::ContentHash { .. } => "content_hash",
            Self::DeclaredLevel(_) => "declared_level",
            Self::BundleSignature => "bundle_signature",
            Self::ModuleSignature => "module_signature",
        }
    }
}

/// A bundle's signed statement without its payload: the exact manifest JSON
/// and the bundle signature over it (design D6's registry record).
///
/// A record verifies on its own, because the bundle signature covers the
/// manifest bytes and the payload's digest, which the manifest states as its
/// content hash. A registry may index records but cannot alter one without
/// breaking its signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleRecord {
    /// The bundle's manifest, exactly as signed.
    pub manifest: String,
    /// The bundle signature, lower-case hex.
    pub bundle_signature: String,
    /// Browser-verifiable release proof signature, if the bundle has a
    /// complete capability declaration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_proof_signature: Option<String>,
}

impl BundleRecord {
    /// Verify the record offline and return its manifest.
    ///
    /// # Errors
    ///
    /// The manifest, abi or lineage check fails, or the bundle signature
    /// does not verify under the manifest's author key.
    pub fn verify(&self) -> Result<BundleManifest, BundleError> {
        if self.manifest.len() > MAX_MANIFEST_BYTES {
            return Err(BundleError::Manifest(format!(
                "the manifest is {} bytes; the limit is {MAX_MANIFEST_BYTES}",
                self.manifest.len()
            )));
        }
        let manifest: BundleManifest =
            id_core::json_unique::from_slice_without_duplicate_keys(self.manifest.as_bytes())
                .map_err(|e| BundleError::Manifest(e.to_string()))?;
        let author = check_manifest(&manifest)?;
        let digest = parse_hex::<32>(&manifest.content_hash).ok_or_else(|| {
            BundleError::Manifest("content_hash is not 32 bytes of lower-case hex".to_owned())
        })?;
        let signature =
            parse_signature(&self.bundle_signature).ok_or(BundleError::BundleSignature)?;
        author
            .verify_strict(
                &bundle_signing_message_for(self.manifest.as_bytes(), &digest),
                &signature,
            )
            .map_err(|_| BundleError::BundleSignature)?;
        match (
            &manifest.payload_sha256,
            &manifest.capability_release,
            &self.release_proof_signature,
        ) {
            (Some(payload_sha256), Some(declaration), Some(signature)) => {
                check_capability_release(&manifest, declaration).map_err(BundleError::Manifest)?;
                let payload_digest = parse_hex::<32>(payload_sha256).ok_or_else(|| {
                    BundleError::Manifest("payload_sha256 is malformed".to_owned())
                })?;
                let signature = parse_signature(signature).ok_or(BundleError::BundleSignature)?;
                author
                    .verify_strict(
                        &release_proof_signing_message(self.manifest.as_bytes(), &payload_digest),
                        &signature,
                    )
                    .map_err(|_| BundleError::BundleSignature)?;
            }
            (None, None, None) => {}
            _ => {
                return Err(BundleError::Manifest(
                    "release proof fields are incomplete".to_owned(),
                ));
            }
        }
        Ok(manifest)
    }

    /// Whether `bundle` is the bundle this record describes.
    #[must_use]
    pub fn describes(&self, bundle: &ProgramBundle) -> bool {
        *self == bundle.record()
    }
}

/// Why a sideloaded bundle was not installed into a world.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BundleInstallError {
    /// The bundle itself failed verification; the error names the check.
    #[error(transparent)]
    Bundle(BundleError),
    /// The bundle matches an active tombstone and cannot be installed.
    #[error(transparent)]
    Tombstoned(crate::program_gallery_admission::TombstoneError),
    /// The bundle verified, but the world refused the install exactly as it
    /// would refuse the same signed upload.
    #[error("the verified bundle was not installed: {0:?}")]
    Install(crate::world_session::InstallError),
}

/// A bundle whose framing, manifest, lineage, ABI, content hash and both
/// signatures have all verified. The only way to hold one is through
/// [`ProgramBundle::decode`], [`export`] or [`fork`].
#[derive(Clone, Debug)]
pub struct ProgramBundle {
    manifest: BundleManifest,
    manifest_bytes: Vec<u8>,
    seal: Seal,
    payload: Vec<u8>,
}

impl ProgramBundle {
    /// Parse and fully verify a bundle file, offline.
    ///
    /// # Errors
    ///
    /// The first check the bytes fail, in the order framing, manifest, abi,
    /// lineage, payload, content hash, bundle signature, module signature.
    pub fn decode(bytes: &[u8]) -> Result<Self, BundleError> {
        let rest = bytes
            .strip_prefix(BUNDLE_MAGIC)
            .ok_or(BundleError::Framing(
                "the file does not start with the bundle magic",
            ))?;
        let (manifest_bytes, rest) = take_segment(rest, MAX_MANIFEST_BYTES, "manifest")?;
        let (seal_bytes, payload) = take_segment(rest, MAX_SEAL_BYTES, "seal")?;
        let manifest: BundleManifest =
            id_core::json_unique::from_slice_without_duplicate_keys(manifest_bytes)
                .map_err(|e| BundleError::Manifest(e.to_string()))?;
        let seal: Seal = id_core::json_unique::from_slice_without_duplicate_keys(seal_bytes)
            .map_err(|e| BundleError::Manifest(format!("seal: {e}")))?;
        let author = check_manifest(&manifest)?;
        check_payload(payload)?;
        let actual = module_hash(payload);
        if actual != manifest.content_hash {
            return Err(BundleError::ContentHash {
                stated: manifest.content_hash,
                actual,
            });
        }
        let bundle_signature =
            parse_signature(&seal.bundle_signature).ok_or(BundleError::BundleSignature)?;
        author
            .verify_strict(
                &bundle_signing_message(manifest_bytes, payload),
                &bundle_signature,
            )
            .map_err(|_| BundleError::BundleSignature)?;
        let module_signature =
            parse_signature(&seal.module_signature).ok_or(BundleError::ModuleSignature)?;
        author
            .verify_strict(&module_signing_message(payload), &module_signature)
            .map_err(|_| BundleError::ModuleSignature)?;
        match (
            &manifest.payload_sha256,
            &manifest.capability_release,
            &seal.release_proof_signature,
        ) {
            (Some(payload_sha256), Some(declaration), Some(signature)) => {
                check_capability_release(&manifest, declaration).map_err(BundleError::Manifest)?;
                let payload_digest = parse_hex::<32>(payload_sha256).ok_or_else(|| {
                    BundleError::Manifest("payload_sha256 is malformed".to_owned())
                })?;
                if Sha256::digest(payload).as_slice() != payload_digest {
                    return Err(BundleError::Manifest(
                        "payload_sha256 does not match module bytes".to_owned(),
                    ));
                }
                let signature = parse_signature(signature).ok_or(BundleError::BundleSignature)?;
                author
                    .verify_strict(
                        &release_proof_signing_message(manifest_bytes, &payload_digest),
                        &signature,
                    )
                    .map_err(|_| BundleError::BundleSignature)?;
            }
            (None, None, None) => {}
            _ => {
                return Err(BundleError::Manifest(
                    "release proof fields are incomplete".to_owned(),
                ));
            }
        }
        Ok(Self {
            manifest,
            manifest_bytes: manifest_bytes.to_vec(),
            seal,
            payload: payload.to_vec(),
        })
    }

    /// The bundle file. The manifest and payload are byte for byte the ones
    /// that were signed; the seal is written in its canonical form.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            BUNDLE_MAGIC
                .len()
                .saturating_add(self.manifest_bytes.len())
                .saturating_add(self.payload.len())
                .saturating_add(256),
        );
        out.extend_from_slice(BUNDLE_MAGIC);
        push_segment(&mut out, &self.manifest_bytes);
        let seal = serde_json::to_vec(&self.seal).unwrap_or_default();
        push_segment(&mut out, &seal);
        out.extend_from_slice(&self.payload);
        out
    }

    /// The verified manifest.
    #[must_use]
    pub const fn manifest(&self) -> &BundleManifest {
        &self.manifest
    }

    /// This program's D1 identity.
    #[must_use]
    pub fn identity(&self) -> ProgramIdentity {
        self.manifest.identity()
    }

    /// The program payload; its hash is the manifest's content hash.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// The bundle's registry record: its manifest and signature, without the
    /// payload.
    #[must_use]
    pub fn record(&self) -> BundleRecord {
        BundleRecord {
            manifest: String::from_utf8_lossy(&self.manifest_bytes).into_owned(),
            bundle_signature: self.seal.bundle_signature.clone(),
            release_proof_signature: self.seal.release_proof_signature.clone(),
        }
    }

    /// The verified bundle signature, lower-case hex.
    #[must_use]
    pub fn bundle_signature(&self) -> &str {
        &self.seal.bundle_signature
    }

    /// The install record a world keeps for this bundle (design D4). The
    /// policy is pinned: an update is a new install decision.
    #[must_use]
    pub fn provenance(&self) -> crate::world::BundleProvenance {
        crate::world::BundleProvenance {
            schema_version: 1,
            program: self.identity(),
            abi: self.manifest.abi.clone(),
            lineage: self.manifest.lineage.clone(),
            licence: self.manifest.licence.clone(),
            bundle_signature: self.seal.bundle_signature.clone(),
            release_manifest: Some(String::from_utf8_lossy(&self.manifest_bytes).into_owned()),
            release_proof_signature: self.seal.release_proof_signature.clone(),
            module_signature: Some(self.seal.module_signature.clone()),
            publisher_trust: None,
            capability_audit: None,
            policy: crate::world::InstallPolicy::Pinned,
        }
    }

    /// Build the world-local install record with capability evidence from a
    /// scan of this exact bundle. The resulting audit is persisted with the
    /// install event; it does not itself authorize admission or grants.
    ///
    /// # Errors
    /// Refuses bundles without a requested-capability declaration, invalid
    /// derived usage, or serialization failure.
    pub fn provenance_with_capability_scan(
        &self,
        used: &id_caps::used_caps::UsedCaps,
        analyzer: [u8; 32],
    ) -> Result<crate::world::BundleProvenance, BundleError> {
        use id_caps::cap_disclosure::{
            BoundCapabilityScan, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
        };

        let declaration = self.manifest.capability_release.as_ref().ok_or_else(|| {
            BundleError::Manifest(
                "capability scan requires a signed requested-capability declaration".to_owned(),
            )
        })?;
        let target = ReleaseAuditTarget {
            release: *blake3::hash(&self.manifest_bytes).as_bytes(),
            program: *blake3::hash(&self.payload).as_bytes(),
        };
        let scan = BoundCapabilityScan {
            target,
            analyzer,
            used,
        };
        let requested = declaration.requested.iter().cloned().collect();
        let audit = ReleaseCapabilityDisclosure::from_bound_scan(target, requested, Some(scan))
            .map_err(|error| BundleError::Manifest(format!("capability audit: {error:?}")))?;
        let capability_audit = serde_json::to_value(audit)
            .map_err(|error| BundleError::Manifest(error.to_string()))?;
        let mut provenance = self.provenance();
        provenance.capability_audit = Some(capability_audit);
        Ok(provenance)
    }

    /// The F12.17 signature to present when installing the payload into a
    /// world with a publisher trust list.
    #[must_use]
    pub fn module_signature(&self) -> ModuleSignature {
        ModuleSignature {
            public_key: self.manifest.author.clone(),
            signature: self.seal.module_signature.clone(),
        }
    }
}

/// Export an original program (empty lineage) as a signed bundle.
///
/// # Errors
///
/// The spec or payload fails the same checks [`ProgramBundle::decode`]
/// applies; nothing is signed in that case.
pub fn export(
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    seal(payload, spec, Vec::new(), None, author, None, None)
}

/// Export an original program (empty lineage) with an optional signed author
/// changelog (#8546, design v2 §6).
///
/// # Errors
///
/// The spec, changelog or payload fails the same checks
/// [`ProgramBundle::decode`] applies; nothing is signed in that case.
pub fn export_with_changelog(
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    changelog: Option<&str>,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    seal(payload, spec, Vec::new(), changelog, author, None, None)
}

/// Export an original program stating the guest/library profile it was
/// built for (IDEA-0010, #22064). The stated profile is signed with the
/// manifest and checked by the same [`check_manifest`] [`ProgramBundle::decode`]
/// applies, so a profile this build does not host is refused before signing.
///
/// # Errors
///
/// The spec, payload or stated profile fails the checks
/// [`ProgramBundle::decode`] applies; nothing is signed in that case.
pub fn export_with_profile(
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    profile: GuestProfile,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    seal(payload, spec, Vec::new(), None, author, None, Some(profile))
}

/// Export a bundle with a capability release declaration derived from its
/// requested inputs and the full shipped platform bound.
pub fn export_with_capability_release(
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    inputs: CapabilityReleaseInputs,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    seal(payload, spec, Vec::new(), None, author, Some(inputs), None)
}

/// Fork `parent` as a new program signed by `author` (D3).
///
/// The fork's lineage is the parent's lineage followed by the parent's own
/// identity, so a fork of a fork names every ancestor and none can be
/// dropped without breaking the bundle signature. Forking needs no
/// permission from the parent's author and no registry. The payload may be
/// the parent's unchanged or new work; either way it is the forking
/// author's from this point on.
///
/// # Errors
///
/// The lineage would exceed [`MAX_LINEAGE_DEPTH`], or the spec or payload
/// fails the checks [`ProgramBundle::decode`] applies.
pub fn fork(
    parent: &ProgramBundle,
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    let mut lineage = parent.manifest.lineage.clone();
    lineage.push(parent.identity());
    seal(payload, spec, lineage, None, author, None, None)
}

/// Fork `parent` as a new program signed by `author` with an optional signed
/// author changelog (#8546, design v2 §6).
///
/// # Errors
///
/// The lineage would exceed [`MAX_LINEAGE_DEPTH`], or the spec, changelog or
/// payload fails the checks [`ProgramBundle::decode`] applies.
pub fn fork_with_changelog(
    parent: &ProgramBundle,
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    changelog: Option<&str>,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    let mut lineage = parent.manifest.lineage.clone();
    lineage.push(parent.identity());
    seal(payload, spec, lineage, changelog, author, None, None)
}

/// Fork a bundle while deriving a fresh, signed capability declaration for
/// the new payload. The parent declaration is never copied across code bytes.
pub fn fork_with_capability_release(
    parent: &ProgramBundle,
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    inputs: CapabilityReleaseInputs,
    author: &SigningKey,
) -> Result<ProgramBundle, BundleError> {
    let mut lineage = parent.manifest.lineage.clone();
    lineage.push(parent.identity());
    seal(payload, spec, lineage, None, author, Some(inputs), None)
}

fn seal(
    payload: Vec<u8>,
    spec: ProgramSpec<'_>,
    lineage: Vec<ProgramIdentity>,
    changelog: Option<&str>,
    author: &SigningKey,
    release_inputs: Option<CapabilityReleaseInputs>,
    profile: Option<GuestProfile>,
) -> Result<ProgramBundle, BundleError> {
    let content_hash = module_hash(&payload);
    let payload_sha256 = encode_hex(Sha256::digest(&payload).as_slice());
    let capability_release = release_inputs
        .map(|inputs| derive_capability_release(&content_hash, inputs))
        .transpose()?;
    let manifest = BundleManifest {
        author: encode_hex(&author.verifying_key().to_bytes()),
        name: spec.name.to_owned(),
        version: spec.version,
        content_hash,
        payload_sha256: capability_release.as_ref().map(|_| payload_sha256),
        abi: AbiDescriptor::plaza_v1(),
        lineage,
        licence: spec.licence.map(str::to_owned),
        description: spec.description.map(str::to_owned),
        changelog: changelog.map(str::to_owned),
        categories: spec.categories.iter().map(|c| (*c).to_owned()).collect(),
        http_fetch_sources: spec.http_fetch_sources.to_vec(),
        level: spec.level.cloned(),
        capability_release,
        profile,
    };
    check_manifest(&manifest)?;
    check_payload(&payload)?;
    let manifest_bytes =
        serde_json::to_vec(&manifest).map_err(|e| BundleError::Manifest(e.to_string()))?;
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(BundleError::Manifest(format!(
            "the manifest is {} bytes; the limit is {MAX_MANIFEST_BYTES}",
            manifest_bytes.len()
        )));
    }
    let seal = Seal {
        bundle_signature: encode_hex(
            &author
                .sign(&bundle_signing_message(&manifest_bytes, &payload))
                .to_bytes(),
        ),
        module_signature: encode_hex(&author.sign(&module_signing_message(&payload)).to_bytes()),
        release_proof_signature: manifest
            .payload_sha256
            .as_ref()
            .map(|payload_sha256| {
                parse_hex::<32>(payload_sha256)
                    .map(|digest| {
                        encode_hex(
                            &author
                                .sign(&release_proof_signing_message(&manifest_bytes, &digest))
                                .to_bytes(),
                        )
                    })
                    .ok_or_else(|| {
                        BundleError::Manifest("the payload SHA-256 is not valid hex".to_owned())
                    })
            })
            .transpose()?,
    };
    Ok(ProgramBundle {
        manifest,
        manifest_bytes,
        seal,
        payload,
    })
}

fn derive_capability_release(
    content_hash: &str,
    inputs: CapabilityReleaseInputs,
) -> Result<CapabilityReleaseDeclaration, BundleError> {
    use id_caps::world_caps::PROVIDER_REGISTRY;

    // The release proof uses the full platform catalog, including providers
    // currently excluded by a world ceiling: an administrator may enable
    // them later, so the browser's bound must not omit them.
    let platform_bound = PROVIDER_REGISTRY.catalog_names();
    let declared: BTreeSet<String> = inputs.requested.union(&platform_bound).cloned().collect();
    let message_set =
        id_caps::cap_diff::message_set(&PROVIDER_REGISTRY, &declared, &inputs.optional);
    Ok(CapabilityReleaseDeclaration {
        release_identity: content_hash.to_owned(),
        table_version: id_caps::cap_class::CAP_CLASS_TABLE_VERSION,
        platform_profile: "id-world-default-v1".to_owned(),
        requested: inputs.requested.into_iter().collect(),
        platform_bound: platform_bound.into_iter().collect(),
        optional: inputs.optional.into_iter().collect(),
        message_set: message_set.into_iter().map(str::to_owned).collect(),
    })
}

fn check_capability_release(
    manifest: &BundleManifest,
    declaration: &CapabilityReleaseDeclaration,
) -> Result<(), String> {
    if declaration.release_identity != manifest.content_hash {
        return Err("capability release identity does not match the module hash".to_owned());
    }
    if declaration.table_version != id_caps::cap_class::CAP_CLASS_TABLE_VERSION {
        return Err("capability release uses an unsupported class table".to_owned());
    }
    if declaration.platform_profile != "id-world-default-v1" {
        return Err("capability release uses an unsupported platform profile".to_owned());
    }
    let requested: BTreeSet<String> = declaration.requested.iter().cloned().collect();
    let optional: BTreeSet<String> = declaration.optional.iter().cloned().collect();
    if requested.len() != declaration.requested.len()
        || optional.len() != declaration.optional.len()
    {
        return Err("capability release inputs must be sorted and unique".to_owned());
    }
    let derived = derive_capability_release(
        &manifest.content_hash,
        CapabilityReleaseInputs {
            requested,
            optional,
        },
    )
    .map_err(|error| error.to_string())?;
    if &derived != declaration {
        return Err("capability message set does not match its release inputs".to_owned());
    }
    Ok(())
}

fn release_proof_signing_message(manifest_bytes: &[u8], payload_sha256: &[u8; 32]) -> Vec<u8> {
    let mut message = RELEASE_PROOF_SIGNING_DOMAIN.to_vec();
    let manifest_len = u64::try_from(manifest_bytes.len()).unwrap_or(u64::MAX);
    message.extend_from_slice(&manifest_len.to_le_bytes());
    message.extend_from_slice(manifest_bytes);
    message.extend_from_slice(payload_sha256);
    message
}

/// Identify the exact signed manifest bytes that describe a release.
/// The executable payload hash alone is insufficient because a new signed
/// capability declaration can describe the same module bytes.
#[must_use]
pub fn release_manifest_identity(manifest: &str) -> String {
    encode_hex(Sha256::digest(manifest.as_bytes()).as_slice())
}

fn bundle_signing_message(manifest_bytes: &[u8], payload: &[u8]) -> Vec<u8> {
    bundle_signing_message_for(manifest_bytes, blake3::hash(payload).as_bytes())
}

/// The bundle signature's message, given the payload's BLAKE3 digest. The
/// digest is the manifest's content hash, so a [`BundleRecord`] verifies
/// without its payload.
fn bundle_signing_message_for(manifest_bytes: &[u8], payload_digest: &[u8; 32]) -> Vec<u8> {
    let mut message = BUNDLE_SIGNING_DOMAIN.to_vec();
    message.extend_from_slice(blake3::hash(manifest_bytes).as_bytes());
    message.extend_from_slice(payload_digest);
    message
}

fn take_segment<'a>(
    bytes: &'a [u8],
    limit: usize,
    what: &'static str,
) -> Result<(&'a [u8], &'a [u8]), BundleError> {
    let (length, rest) = bytes.split_first_chunk::<4>().ok_or(BundleError::Framing(
        "the file ends inside a segment length",
    ))?;
    let length = usize::try_from(u32::from_le_bytes(*length))
        .map_err(|_| BundleError::Framing("a segment length does not fit this platform"))?;
    if length > limit {
        return Err(BundleError::Framing(if what == "manifest" {
            "the manifest segment is over its size limit"
        } else {
            "the seal segment is over its size limit"
        }));
    }
    if rest.len() < length {
        return Err(BundleError::Framing("the file ends inside a segment"));
    }
    Ok(rest.split_at(length))
}

fn push_segment(out: &mut Vec<u8>, segment: &[u8]) {
    let length = u32::try_from(segment.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(segment);
}

/// Canonical lower-case hex of exactly `N` bytes.
pub(crate) fn parse_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let bytes: [u8; N] = decode_hex(text)?.try_into().ok()?;
    (encode_hex(&bytes) == text).then_some(bytes)
}

fn parse_signature(text: &str) -> Option<Signature> {
    parse_hex::<64>(text).map(|bytes| Signature::from_bytes(&bytes))
}

pub(crate) fn check_identity(identity: &ProgramIdentity) -> Result<VerifyingKey, String> {
    let author = parse_hex::<32>(&identity.author)
        .ok_or_else(|| "author is not 32 bytes of lower-case hex".to_owned())?;
    let author = VerifyingKey::from_bytes(&author)
        .map_err(|_| "author is not a valid Ed25519 public key".to_owned())?;
    if identity.name.is_empty() {
        return Err("name is empty".to_owned());
    }
    if identity.name.len() > MAX_NAME_BYTES {
        return Err(format!(
            "name is {} bytes; the limit is {MAX_NAME_BYTES}",
            identity.name.len()
        ));
    }
    if identity.name.chars().any(char::is_control) {
        return Err("name contains a control character".to_owned());
    }
    if parse_hex::<32>(&identity.content_hash).is_none() {
        return Err("content_hash is not 32 bytes of lower-case hex".to_owned());
    }
    Ok(author)
}

fn check_manifest(manifest: &BundleManifest) -> Result<VerifyingKey, BundleError> {
    let author = check_identity(&manifest.identity()).map_err(BundleError::Manifest)?;
    if let Some(licence) = &manifest.licence
        && licence.len() > MAX_LICENCE_BYTES
    {
        return Err(BundleError::Manifest(format!(
            "licence is {} bytes; the limit is {MAX_LICENCE_BYTES}",
            licence.len()
        )));
    }
    check_discovery(manifest).map_err(BundleError::Manifest)?;
    check_http_fetch_sources(manifest).map_err(BundleError::Manifest)?;
    if let Some(declaration) = &manifest.capability_release {
        if manifest
            .payload_sha256
            .as_deref()
            .and_then(parse_hex::<32>)
            .is_none()
        {
            return Err(BundleError::Manifest(
                "capability release requires a SHA-256 payload digest".to_owned(),
            ));
        }
        check_capability_release(manifest, declaration).map_err(BundleError::Manifest)?;
    }
    if manifest.abi != AbiDescriptor::plaza_v1() {
        return Err(BundleError::Abi(format!(
            "the payload targets {} v{}; this build hosts {PLAZA_ABI_FAMILY} v{PLAZA_ABI_VERSION}",
            manifest.abi.family, manifest.abi.version
        )));
    }
    if let Some(profile) = &manifest.profile
        && profile != &GuestProfile::plaza_v1()
    {
        return Err(BundleError::Profile(format!(
            "the payload targets dialect {} with state codec {}; this build hosts dialect {PLAZA_COMPILER_DIALECT} with state codec {PLAZA_STATE_CODEC}",
            profile.compiler_dialect, profile.state_codec
        )));
    }
    if manifest.lineage.len() > MAX_LINEAGE_DEPTH {
        return Err(BundleError::Lineage(format!(
            "{} ancestors; the limit is {MAX_LINEAGE_DEPTH}",
            manifest.lineage.len()
        )));
    }
    let own = manifest.identity();
    for (index, ancestor) in manifest.lineage.iter().enumerate() {
        check_identity(ancestor)
            .map_err(|reason| BundleError::Lineage(format!("ancestor {index}: {reason}")))?;
        if *ancestor == own {
            return Err(BundleError::Lineage(format!(
                "ancestor {index} is this program's own identity"
            )));
        }
        // The lineage depth is already bounded. Compare full identities
        // rather than channels: distinct releases by one author are valid.
        if manifest.lineage[..index].contains(ancestor) {
            return Err(BundleError::Lineage(format!(
                "ancestor {index} repeats an earlier identity"
            )));
        }
    }
    Ok(author)
}

/// Whether `category` is in the portable form every registry's taxonomy
/// reads the same: 1 to [`MAX_CATEGORY_BYTES`] lower-case ASCII letters,
/// digits and `-`. Operator tags (v3 G2) use the same form.
#[must_use]
pub fn is_portable_category(category: &str) -> bool {
    !category.is_empty()
        && category.len() <= MAX_CATEGORY_BYTES
        && category
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The discovery metadata's bounds: a description within
/// [`MAX_DESCRIPTION_BYTES`], and at most [`MAX_CATEGORIES`] distinct
/// categories in the portable form.
fn check_discovery(manifest: &BundleManifest) -> Result<(), String> {
    if let Some(description) = &manifest.description
        && description.len() > MAX_DESCRIPTION_BYTES
    {
        return Err(format!(
            "description is {} bytes; the limit is {MAX_DESCRIPTION_BYTES}",
            description.len()
        ));
    }
    if let Some(changelog) = &manifest.changelog {
        if changelog.trim().is_empty() {
            return Err("changelog must not be empty when present".to_owned());
        }
        if changelog.len() > MAX_CHANGELOG_BYTES {
            return Err(format!(
                "changelog is {} bytes; the limit is {MAX_CHANGELOG_BYTES}",
                changelog.len()
            ));
        }
    }
    if manifest.categories.len() > MAX_CATEGORIES {
        return Err(format!(
            "{} categories; the limit is {MAX_CATEGORIES}",
            manifest.categories.len()
        ));
    }
    for (index, category) in manifest.categories.iter().enumerate() {
        if !is_portable_category(category) {
            return Err(format!(
                "category {index} must be 1 to {MAX_CATEGORY_BYTES} lower-case ASCII letters, digits or '-'"
            ));
        }
        if manifest.categories[..index].contains(category) {
            return Err(format!("category {category:?} is repeated"));
        }
    }
    Ok(())
}

/// The declared `http.fetch` source set's bounds (#18746): at most
/// [`MAX_HTTP_FETCH_SOURCES`](crate::world_caps::MAX_HTTP_FETCH_SOURCES)
/// sources, each a valid entry in the allowlist's exact-match form,
/// and no two entries that canonicalize to the same spelling.
fn check_http_fetch_sources(manifest: &BundleManifest) -> Result<(), String> {
    if manifest.http_fetch_sources.len() > crate::world_caps::MAX_HTTP_FETCH_SOURCES {
        return Err(format!(
            "{} http fetch sources; the limit is {}",
            manifest.http_fetch_sources.len(),
            crate::world_caps::MAX_HTTP_FETCH_SOURCES
        ));
    }
    let mut canonical: Vec<String> = Vec::new();
    for (index, source) in manifest.http_fetch_sources.iter().enumerate() {
        let entry = crate::world_caps::validate_http_fetch_entry(&source.entry)
            .map_err(|reason| format!("http fetch source {index}: {reason}"))?;
        if canonical.contains(&entry) {
            return Err(format!("http fetch source {entry:?} is repeated"));
        }
        canonical.push(entry);
    }
    Ok(())
}

/// The install-time declared-level check (#18744, criterion 3): a
/// bundle whose manifest declares a level is admitted only when that
/// declaration covers the level derived from the program's
/// used-capability scan. The refusal carries the stable
/// [`id_caps::app_level::DECLARED_LEVEL_UNCOVERED`] reason and names
/// what the declaration omits; an uncertified scan is refused too, so
/// the check fails closed. A manifest with no declaration is admitted
/// on this check, as before #18744.
///
/// # Errors
///
/// [`BundleError::DeclaredLevel`] when the declaration does not cover
/// the derived level.
pub fn check_declared_level(
    manifest: &BundleManifest,
    used: &id_caps::used_caps::UsedCaps,
    registry: &crate::world_caps::ProviderRegistry,
) -> Result<(), BundleError> {
    let Some(declared) = &manifest.level else {
        return Ok(());
    };
    let derived = id_caps::app_level::derive_level(used, registry);
    id_caps::app_level::check_declared(declared, &derived)
        .map_err(|refusal| BundleError::DeclaredLevel(refusal.to_string()))
}

fn check_payload(payload: &[u8]) -> Result<(), BundleError> {
    if payload.is_empty() {
        return Err(BundleError::Payload("the payload is empty".to_owned()));
    }
    if payload.len() > MAX_WORLD_MODULE_BYTES {
        return Err(BundleError::Payload(format!(
            "the payload is {} bytes; the world module limit is {MAX_WORLD_MODULE_BYTES}",
            payload.len()
        )));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 program payload";

    fn alice() -> SigningKey {
        SigningKey::from_bytes(&[1; 32])
    }

    fn bob() -> SigningKey {
        SigningKey::from_bytes(&[2; 32])
    }

    fn spec(name: &str, version: u64) -> ProgramSpec<'_> {
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        }
    }

    fn original() -> ProgramBundle {
        export(PAYLOAD.to_vec(), spec("chess", 3), &alice()).unwrap()
    }

    #[test]
    fn projection_viewer_wire_shape_is_tagged_and_round_trips() {
        // Oracle: the negotiated contract's four literal JSON fixtures. The
        // fixture strings, not serde's own output, define the public wire form.
        let fixtures = [
            (
                r#"{"kind":"seat","pid":18446744073709551615}"#,
                Viewer::Seat { pid: u64::MAX },
            ),
            (
                r#"{"kind":"role","pid":7,"role":"観客"}"#,
                Viewer::Role {
                    pid: 7,
                    role: "観客".to_owned(),
                },
            ),
            (r#"{"kind":"spectator"}"#, Viewer::Spectator),
            (r#"{"kind":"public_archive"}"#, Viewer::PublicArchive),
        ];

        for (wire, viewer) in fixtures {
            assert_eq!(serde_json::from_str::<Viewer>(wire).unwrap(), viewer);
            assert_eq!(serde_json::to_string(&viewer).unwrap(), wire);
        }
    }

    #[test]
    fn projection_viewer_wire_rejects_unknown_or_ambiguous_fields() {
        for wire in [
            r#"{"kind":"seat","pid":1,"role":"dealer"}"#,
            r#"{"kind":"spectator","pid":1}"#,
            r#"{"kind":"administrator"}"#,
            r#"{"kind":"public_archive","pid":1}"#,
            r#"{"kind":"public_archive","role":"dealer"}"#,
            r#"{"kind":"spectator","role":"dealer"}"#,
            r#"{"kind":"spectator","extra":true}"#,
            r#"{"pid":1,"kind":"spectator"}"#,
            r#"{"kind":"spectator","kind":"spectator"}"#,
            r#"{"kind":"seat","pid":1,"pid":2}"#,
            r#"{"kind":"role","pid":7,"role":"a","role":"b"}"#,
            r#"{"kind":"seat","pid":"1"}"#,
            r#"{"kind":"role","pid":7,"role":42}"#,
            r#"{"kind":"seat"}"#,
            r#"{"kind":"role","pid":7}"#,
            r#"{"pid":1}"#,
            r#"{}"#,
            r#"[]"#,
            r#""spectator""#,
        ] {
            assert!(serde_json::from_str::<Viewer>(wire).is_err(), "{wire}");
        }
    }

    #[test]
    fn install_policy_defaults_to_pinned_and_pinned_does_not_track() {
        let provenance = original().provenance();
        assert_eq!(provenance.policy, crate::world::InstallPolicy::Pinned);
        let mut later = provenance.program.clone();
        later.version += 1;
        later.content_hash = "later-hash".to_owned();
        assert!(!provenance.tracks(&later));
    }

    #[test]
    fn tracking_is_scoped_to_the_exact_author_name_line_not_fork_lineage() {
        let mut provenance = original().provenance();
        provenance.policy = crate::world::InstallPolicy::Tracking;

        let mut later_release = provenance.program.clone();
        later_release.version += 1;
        later_release.content_hash = "later-hash".to_owned();
        assert!(provenance.tracks(&later_release));

        let mut other_author = later_release.clone();
        other_author.author = "different-author".to_owned();
        assert!(!provenance.tracks(&other_author));

        let mut fork = later_release;
        fork.name = "chess-fork".to_owned();
        assert!(!provenance.tracks(&fork));

        let mut fork_provenance = provenance.clone();
        fork_provenance.program = fork.clone();
        assert!(!fork_provenance.tracks(&provenance.program));
        let mut later_fork_release = fork;
        later_fork_release.version += 1;
        assert!(fork_provenance.tracks(&later_fork_release));
    }

    #[test]
    fn missing_policy_in_older_install_records_defaults_to_pinned() {
        let provenance = original().provenance();
        let mut value = serde_json::to_value(provenance).unwrap();
        value.as_object_mut().unwrap().remove("policy");
        let restored: crate::world::BundleProvenance = serde_json::from_value(value).unwrap();
        assert_eq!(restored.policy, crate::world::InstallPolicy::Pinned);
    }

    /// Offsets of the manifest and payload inside an encoded bundle.
    fn layout(bytes: &[u8]) -> (std::ops::Range<usize>, usize) {
        let start = BUNDLE_MAGIC.len() + 4;
        let manifest_len =
            u32::from_le_bytes(bytes[BUNDLE_MAGIC.len()..start].try_into().unwrap()) as usize;
        let seal_start = start + manifest_len;
        let seal_len =
            u32::from_le_bytes(bytes[seal_start..seal_start + 4].try_into().unwrap()) as usize;
        (start..seal_start, seal_start + 4 + seal_len)
    }

    /// Replace the manifest segment, keeping the seal and payload.
    fn with_manifest(bytes: &[u8], manifest: &[u8]) -> Vec<u8> {
        let (range, _) = layout(bytes);
        let mut out = BUNDLE_MAGIC.to_vec();
        push_segment(&mut out, manifest);
        out.extend_from_slice(&bytes[range.end..]);
        out
    }

    #[test]
    fn manifest_http_fetch_sources_are_checked_and_back_compatible() {
        // Oracle (#18746): a manifest may declare fetch sources;
        // each must be a valid exact-match entry, duplicates after
        // canonicalization are refused, and a manifest written
        // before the field existed reads back with no declaration.
        let mut manifest = original().manifest().clone();
        assert!(manifest.http_fetch_sources.is_empty());
        let legacy = serde_json::to_value(&manifest).unwrap();
        assert!(
            legacy.get("http_fetch_sources").is_none(),
            "an empty declaration is not serialised"
        );
        let restored: BundleManifest = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored, manifest);

        manifest.http_fetch_sources = vec![
            crate::world_caps::HttpFetchSource {
                entry: "api.example.com:8443".to_owned(),
                capture_lifetime_ms: Some(30_000),
            },
            crate::world_caps::HttpFetchSource {
                entry: "example.com".to_owned(),
                capture_lifetime_ms: None,
            },
        ];
        assert!(check_manifest(&manifest).is_ok());
        let round_tripped: BundleManifest =
            serde_json::from_value(serde_json::to_value(&manifest).unwrap()).unwrap();
        assert_eq!(round_tripped, manifest);

        manifest
            .http_fetch_sources
            .push(crate::world_caps::HttpFetchSource {
                entry: "EXAMPLE.com.".to_owned(),
                capture_lifetime_ms: None,
            });
        assert_eq!(
            check_manifest(&manifest).unwrap_err().check(),
            "manifest",
            "a source repeated under another spelling is refused"
        );
        manifest.http_fetch_sources[2].entry = "https://example.com/".to_owned();
        assert_eq!(
            check_manifest(&manifest).unwrap_err().check(),
            "manifest",
            "a url is not a source entry"
        );
    }

    fn scan(names: &[&str], certified: bool) -> id_caps::used_caps::UsedCaps {
        // #25003: certified records are analyzer-sealed; tests simulate a
        // genuine scan result through id-caps' test-support feature.
        id_caps::used_caps::UsedCaps::new_for_test(
            names.iter().map(|name| (*name).to_owned()).collect(),
            certified,
            std::collections::BTreeSet::from(["main.program".to_owned()]),
            false,
            std::collections::BTreeSet::new(),
        )
        .unwrap()
    }

    fn declared_level(
        classes: &[id_caps::app_level::InputClass],
        outward: bool,
    ) -> id_caps::app_level::DeclaredLevel {
        id_caps::app_level::DeclaredLevel {
            classes: classes.iter().copied().collect(),
            outward,
        }
    }

    #[test]
    fn manifest_level_is_optional_and_round_trips() {
        // Oracle (#18744 criterion 1, second half): the bundle
        // manifest carries an optional declared level; a manifest
        // written before the field existed reads back with no
        // declaration, and a stated declaration round-trips exactly.
        let mut manifest = original().manifest().clone();
        assert!(manifest.level.is_none());
        let legacy = serde_json::to_value(&manifest).unwrap();
        assert!(
            legacy.get("level").is_none(),
            "an absent declaration is not serialised"
        );
        let restored: BundleManifest = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored, manifest);

        manifest.level = Some(declared_level(
            &[id_caps::app_level::InputClass::Journal],
            true,
        ));
        let round_tripped: BundleManifest =
            serde_json::from_value(serde_json::to_value(&manifest).unwrap()).unwrap();
        assert_eq!(round_tripped, manifest);
    }

    #[test]
    fn export_carries_the_declared_level_into_the_signed_manifest() {
        // Oracle (#18744 authoring plumbing): what an author states
        // in the spec is what the signed manifest carries, and the
        // bundle record verifies with the declaration intact.
        let level = declared_level(&[id_caps::app_level::InputClass::Journal], false);
        let mut stated = spec("chess", 3);
        stated.level = Some(&level);
        let bundle = export(PAYLOAD.to_vec(), stated, &alice()).unwrap();
        assert_eq!(bundle.manifest().level, Some(level));
        assert_eq!(
            bundle.record().verify().unwrap().level,
            bundle.manifest().level
        );
    }

    #[test]
    fn the_declared_level_check_refuses_what_the_declaration_omits() {
        // Oracle (#18744 criterion 3): install refuses a declaration
        // whose classes do not include every class the scan derives,
        // with the stable reason code; a covering declaration and no
        // declaration at all are admitted; an uncertified scan is
        // refused even by a declaration naming every class.
        let registry = &crate::world_caps::PROVIDER_REGISTRY;
        let mut manifest = original().manifest().clone();
        // No declaration: the check does not apply.
        assert!(check_declared_level(&manifest, &scan(&["kv.get"], true), registry).is_ok());

        // kv.get derives the journal class; declaring it covers.
        manifest.level = Some(declared_level(
            &[id_caps::app_level::InputClass::Journal],
            false,
        ));
        assert!(check_declared_level(&manifest, &scan(&["kv.get"], true), registry).is_ok());

        // An empty declaration does not cover a journal-derived level.
        manifest.level = Some(declared_level(&[], false));
        let err = check_declared_level(&manifest, &scan(&["kv.get"], true), registry).unwrap_err();
        assert_eq!(err.check(), "declared_level");
        assert!(
            err.to_string()
                .contains(id_caps::app_level::DECLARED_LEVEL_UNCOVERED),
            "{err}"
        );
        assert!(err.to_string().contains("journal"), "{err}");

        // An uncertified scan fails closed, however full the declaration.
        manifest.level = Some(declared_level(
            &[
                id_caps::app_level::InputClass::Declared,
                id_caps::app_level::InputClass::Journal,
                id_caps::app_level::InputClass::GraphSnapshot,
                id_caps::app_level::InputClass::ExternalCaptures,
                id_caps::app_level::InputClass::PhaseRecords,
            ],
            true,
        ));
        let err = check_declared_level(
            &manifest,
            &scan(
                &["kv.get", id_caps::world_caps::UNKNOWN_CAP_USAGE_KEY],
                false,
            ),
            registry,
        )
        .unwrap_err();
        assert_eq!(err.check(), "declared_level");
    }

    #[test]
    fn export_carries_declared_http_fetch_sources_into_the_signed_manifest() {
        // Oracle (#18746 authoring plumbing): what an author states
        // in the spec is what the signed manifest carries — for an
        // original and for a fork — and the bundle record verifies
        // with the declaration intact. A spec stating no sources
        // exports with no declaration, exactly as before.
        let sources = [
            crate::world_caps::HttpFetchSource {
                entry: "api.example.com:8443".to_owned(),
                capture_lifetime_ms: Some(30_000),
            },
            crate::world_caps::HttpFetchSource {
                entry: "example.com".to_owned(),
                capture_lifetime_ms: None,
            },
        ];
        let stated = ProgramSpec {
            http_fetch_sources: &sources,
            level: None,
            ..spec("chess", 3)
        };
        let bundle = export(PAYLOAD.to_vec(), stated, &alice()).unwrap();
        assert_eq!(bundle.manifest().http_fetch_sources, sources);
        let decoded = ProgramBundle::decode(&bundle.to_bytes()).unwrap();
        assert_eq!(decoded.manifest().http_fetch_sources, sources);
        let verified = bundle.record().verify().unwrap();
        assert_eq!(verified.http_fetch_sources, sources);

        let forked = fork(&bundle, PAYLOAD.to_vec(), stated, &bob()).unwrap();
        assert_eq!(forked.manifest().http_fetch_sources, sources);

        let undeclared = original();
        assert!(undeclared.manifest().http_fetch_sources.is_empty());
    }

    #[test]
    fn export_refuses_an_invalid_declared_http_fetch_source() {
        // Oracle (#18746 authoring plumbing): a spec entry that is
        // not a host in the allowlist's exact-match form fails the
        // same manifest check a hand-written manifest fails, and
        // nothing is signed.
        let sources = [crate::world_caps::HttpFetchSource {
            entry: "https://example.com/".to_owned(),
            capture_lifetime_ms: None,
        }];
        let stated = ProgramSpec {
            http_fetch_sources: &sources,
            level: None,
            ..spec("chess", 3)
        };
        assert_eq!(
            export(PAYLOAD.to_vec(), stated, &alice())
                .unwrap_err()
                .check(),
            "manifest"
        );
    }

    #[test]
    fn export_round_trips_through_decode_offline() {
        let bundle = original();
        let bytes = bundle.to_bytes();
        let decoded = ProgramBundle::decode(&bytes).unwrap();
        assert_eq!(decoded.manifest(), bundle.manifest());
        assert_eq!(decoded.payload(), PAYLOAD);
        assert_eq!(decoded.to_bytes(), bytes, "re-encoding is byte-identical");
        let identity = decoded.identity();
        assert_eq!(
            identity.author,
            encode_hex(&alice().verifying_key().to_bytes())
        );
        assert_eq!(identity.name, "chess");
        assert_eq!(identity.version, 3);
        assert_eq!(identity.content_hash, module_hash(PAYLOAD));
        assert_eq!(decoded.manifest().lineage, [] as [ProgramIdentity; 0]);
        assert_eq!(decoded.manifest().licence.as_deref(), Some("MIT"));
        assert_eq!(decoded.manifest().abi, AbiDescriptor::plaza_v1());
    }

    #[test]
    fn capability_release_classes_are_derived_and_bound_to_payload_bytes() {
        let inputs = CapabilityReleaseInputs {
            requested: BTreeSet::from(["chat.say".to_owned()]),
            optional: BTreeSet::new(),
        };
        let bundle =
            export_with_capability_release(PAYLOAD.to_vec(), spec("chess", 3), inputs, &alice())
                .unwrap();
        let declaration = bundle.manifest().capability_release.as_ref().unwrap();
        assert_eq!(declaration.release_identity, bundle.manifest().content_hash);
        assert_eq!(
            declaration.table_version,
            id_caps::cap_class::CAP_CLASS_TABLE_VERSION
        );
        assert!(declaration.requested.contains(&"chat.say".to_owned()));
        assert_eq!(
            declaration.platform_bound.len(),
            id_caps::world_caps::PROVIDER_REGISTRY.catalog_names().len()
        );
        assert_eq!(
            declaration.message_set,
            vec![
                "app.ipc".to_owned(),
                "chat.read".to_owned(),
                "chat.write".to_owned(),
                "device.clipboard.read".to_owned(),
                "device.clipboard.write".to_owned(),
                "device.form".to_owned(),
                "device.keyboard".to_owned(),
                "device.location".to_owned(),
                "device.microphone.capture".to_owned(),
                "device.notify".to_owned(),
                "device.screen".to_owned(),
                "device.speaker".to_owned(),
                "exec.python".to_owned(),
                "fs.read.selected".to_owned(),
                "fs.sandbox".to_owned(),
                "layout.background".to_owned(),
                "layout.integrate".to_owned(),
                "net.out".to_owned(),
                "stream.write".to_owned(),
                "world.notify".to_owned(),
                "world.portal".to_owned(),
                "world.presence".to_owned(),
                "world.records".to_owned(),
                "world.schedule".to_owned(),
                "world.storage".to_owned(),
            ],
            "classes come from the requested names and full shipped platform bound"
        );
        let decoded = ProgramBundle::decode(&bundle.to_bytes()).unwrap();
        assert_eq!(decoded.manifest(), bundle.manifest());
        assert_eq!(decoded.payload(), bundle.payload());
        assert_eq!(bundle.record().verify().unwrap(), *bundle.manifest());

        let mut underdeclared = bundle.manifest().clone();
        underdeclared
            .capability_release
            .as_mut()
            .unwrap()
            .message_set = vec!["chat.read".to_owned()];
        assert!(
            check_manifest(&underdeclared).is_err(),
            "a caller-supplied class list cannot override the derived input set"
        );

        let mut tampered = bundle.to_bytes();
        *tampered.last_mut().unwrap() ^= 1;
        assert_eq!(
            ProgramBundle::decode(&tampered).unwrap_err().check(),
            "content_hash",
            "the signed proof cannot be replayed against different module bytes"
        );
    }

    #[test]
    fn capability_audit_is_bound_to_and_persisted_with_bundle_provenance() {
        let inputs = CapabilityReleaseInputs {
            requested: BTreeSet::from(["chat.say".to_owned()]),
            optional: BTreeSet::new(),
        };
        let bundle =
            export_with_capability_release(PAYLOAD.to_vec(), spec("chess", 3), inputs, &alice())
                .unwrap();
        let used = id_caps::used_caps::UsedCaps::new_for_test(
            BTreeSet::from(["chat.say".to_owned()]),
            true,
            BTreeSet::from(["Main.main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let provenance = bundle
            .provenance_with_capability_scan(&used, [3; 32])
            .unwrap();
        let audit = provenance.capability_audit.as_ref().unwrap();
        assert_eq!(audit["format"], "id.release-capability-audit.v1");
        assert_eq!(
            audit["disclosure"]["discovered_used"],
            serde_json::json!({"state":"certified","caps":["chat.say"]}),
        );
        assert_eq!(audit["analyzer_blake3"], "03".repeat(32));

        let event = crate::world::ModuleProvenance::Bundle(provenance.clone());
        let restored: crate::world::ModuleProvenance =
            serde_json::from_value(serde_json::to_value(event).unwrap()).unwrap();
        assert_eq!(restored, crate::world::ModuleProvenance::Bundle(provenance));
    }

    #[test]
    fn legacy_bundle_without_capability_release_remains_unverified() {
        let bundle = original();
        let decoded = ProgramBundle::decode(&bundle.to_bytes()).unwrap();
        assert!(decoded.manifest().capability_release.is_none());
        assert!(decoded.manifest().payload_sha256.is_none());
        assert!(decoded.record().release_proof_signature.is_none());
    }

    #[test]
    fn module_signature_passes_a_trust_listed_world_install_check() {
        let bundle = original();
        let signature = bundle.module_signature();
        let trusted = [alice().verifying_key().to_bytes()];
        crate::world_session::verify_module_signature(&trusted, bundle.payload(), Some(&signature))
            .expect("the author's bundle installs where the author is trusted");
        let untrusted = [bob().verifying_key().to_bytes()];
        assert!(
            crate::world_session::verify_module_signature(
                &untrusted,
                bundle.payload(),
                Some(&signature)
            )
            .is_err()
        );
    }

    #[test]
    fn a_tampered_payload_is_refused_at_the_content_hash_check() {
        let mut bytes = original().to_bytes();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        let error = ProgramBundle::decode(&bytes).unwrap_err();
        assert_eq!(error.check(), "content_hash", "{error}");
        assert!(error.to_string().contains("content_hash"), "{error}");
    }

    #[test]
    fn a_tampered_manifest_is_refused_at_the_bundle_signature_check() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        let manifest = std::str::from_utf8(&bytes[range]).unwrap();
        for (from, to) in [
            (r#""version":3"#, r#""version":4"#),
            (r#""name":"chess""#, r#""name":"chesz""#),
            (r#""licence":"MIT""#, r#""licence":"GPL""#),
        ] {
            assert!(manifest.contains(from), "{manifest}");
            let edited = manifest.replacen(from, to, 1);
            let error =
                ProgramBundle::decode(&with_manifest(&bytes, edited.as_bytes())).unwrap_err();
            assert_eq!(error.check(), "bundle_signature", "{from}: {error}");
        }
    }

    #[test]
    fn a_reserialised_manifest_with_the_same_meaning_is_still_refused() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        let mut pretty = serde_json::to_vec_pretty(
            &serde_json::from_slice::<serde_json::Value>(&bytes[range]).unwrap(),
        )
        .unwrap();
        pretty.push(b'\n');
        let error = ProgramBundle::decode(&with_manifest(&bytes, &pretty)).unwrap_err();
        assert_eq!(error.check(), "bundle_signature", "{error}");
    }

    #[test]
    fn a_swapped_author_is_refused_at_the_bundle_signature_check() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        let manifest = std::str::from_utf8(&bytes[range]).unwrap();
        let edited = manifest.replacen(
            &encode_hex(&alice().verifying_key().to_bytes()),
            &encode_hex(&bob().verifying_key().to_bytes()),
            1,
        );
        let error = ProgramBundle::decode(&with_manifest(&bytes, edited.as_bytes())).unwrap_err();
        assert_eq!(error.check(), "bundle_signature", "{error}");
    }

    #[test]
    fn a_foreign_module_signature_is_refused_at_the_module_signature_check() {
        let mut forged = original();
        forged.seal.module_signature =
            encode_hex(&bob().sign(&module_signing_message(PAYLOAD)).to_bytes());
        let error = ProgramBundle::decode(&forged.to_bytes()).unwrap_err();
        assert_eq!(error.check(), "module_signature", "{error}");
    }

    #[test]
    fn framing_faults_are_refused_at_the_framing_check() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        for (label, bad) in [
            ("empty", Vec::new()),
            ("no magic", bytes[1..].to_vec()),
            ("cut in a length", bytes[..BUNDLE_MAGIC.len() + 2].to_vec()),
            ("cut in the manifest", bytes[..range.end - 1].to_vec()),
        ] {
            let error = ProgramBundle::decode(&bad).unwrap_err();
            assert_eq!(error.check(), "framing", "{label}: {error}");
        }
        let mut oversized = BUNDLE_MAGIC.to_vec();
        oversized.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            ProgramBundle::decode(&oversized).unwrap_err().check(),
            "framing"
        );
    }

    #[test]
    fn a_manifest_with_a_repeated_or_unknown_key_is_refused_by_name() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        let manifest = std::str::from_utf8(&bytes[range]).unwrap();
        let repeated = manifest.replacen('{', r#"{"version":9,"#, 1);
        let error = ProgramBundle::decode(&with_manifest(&bytes, repeated.as_bytes())).unwrap_err();
        assert_eq!(error.check(), "manifest", "{error}");
        assert!(error.to_string().contains(r#""version""#), "{error}");
        let unknown = manifest.replacen('{', r#"{"publisher":"x","#, 1);
        let error = ProgramBundle::decode(&with_manifest(&bytes, unknown.as_bytes())).unwrap_err();
        assert_eq!(error.check(), "manifest", "{error}");
    }

    #[test]
    fn an_unhosted_abi_is_refused_at_the_abi_check() {
        let bytes = original().to_bytes();
        let (range, _) = layout(&bytes);
        let manifest = std::str::from_utf8(&bytes[range]).unwrap();
        let edited = manifest.replacen(r#""version":1}"#, r#""version":2}"#, 1);
        assert_ne!(edited, manifest);
        let error = ProgramBundle::decode(&with_manifest(&bytes, edited.as_bytes())).unwrap_err();
        assert_eq!(error.check(), "abi", "{error}");
        assert!(error.to_string().contains("plaza v2"), "{error}");
    }

    #[test]
    fn test_profile_pin_admitted_and_foreign_profiles_refused() {
        // Oracle: the pinned plaza v1 profile in examples/roc-world/ABI.md
        // (dialect roc-v1, state codec utf8-text-v1). A separately changed
        // dialect or codec gets the expected refusal.
        let key = alice();
        let pinned = export_with_profile(
            PAYLOAD.to_vec(),
            spec("chess", 3),
            GuestProfile::plaza_v1(),
            &key,
        )
        .unwrap();
        assert_eq!(pinned.manifest().profile, Some(GuestProfile::plaza_v1()));
        let decoded = ProgramBundle::decode(&pinned.to_bytes()).unwrap();
        assert_eq!(decoded.manifest().profile, Some(GuestProfile::plaza_v1()));
        assert_eq!(
            decoded.record().verify().unwrap().profile,
            Some(GuestProfile::plaza_v1())
        );

        for foreign in [
            GuestProfile {
                compiler_dialect: PLAZA_COMPILER_DIALECT.to_owned(),
                state_codec: "cbor-v1".to_owned(),
            },
            GuestProfile {
                compiler_dialect: "zig-v1".to_owned(),
                state_codec: PLAZA_STATE_CODEC.to_owned(),
            },
        ] {
            let error =
                export_with_profile(PAYLOAD.to_vec(), spec("chess", 3), foreign, &key).unwrap_err();
            assert_eq!(error.check(), "profile", "{error}");
        }

        let bytes = pinned.to_bytes();
        let (range, _) = layout(&bytes);
        let manifest = std::str::from_utf8(&bytes[range]).unwrap();
        let edited = manifest.replacen(
            r#""state_codec":"utf8-text-v1""#,
            r#""state_codec":"cbor-v1""#,
            1,
        );
        assert_ne!(edited, manifest);
        let error = ProgramBundle::decode(&with_manifest(&bytes, edited.as_bytes())).unwrap_err();
        assert_eq!(error.check(), "profile", "{error}");
        assert!(error.to_string().contains("cbor-v1"), "{error}");
    }

    #[test]
    fn test_legacy_bundle_without_profile_still_admitted() {
        // Oracle: ABI.md's legacy rule, applied to profiles: a bundle that
        // states no profile is a legacy bundle and verifies as before.
        let decoded = ProgramBundle::decode(&original().to_bytes()).unwrap();
        assert_eq!(decoded.manifest().profile, None);
        assert_eq!(decoded.record().verify().unwrap().profile, None);
    }

    #[test]
    fn export_refuses_bad_specs_and_payloads_before_signing() {
        let key = alice();
        let check = |payload: &[u8], spec: ProgramSpec<'_>| {
            export(payload.to_vec(), spec, &key).unwrap_err().check()
        };
        assert_eq!(check(PAYLOAD, spec("", 1)), "manifest");
        assert_eq!(check(PAYLOAD, spec("a\nb", 1)), "manifest");
        let long = "x".repeat(MAX_NAME_BYTES + 1);
        assert_eq!(check(PAYLOAD, spec(&long, 1)), "manifest");
        assert_eq!(check(b"", spec("chess", 1)), "payload");
        let huge = vec![0; MAX_WORLD_MODULE_BYTES + 1];
        assert_eq!(check(&huge, spec("chess", 1)), "payload");
    }

    #[test]
    fn discovery_metadata_is_signed_and_bounded() {
        let key = alice();
        let with = |description: Option<&str>, categories: &[&str]| {
            export(
                PAYLOAD.to_vec(),
                ProgramSpec {
                    description,
                    categories,
                    ..spec("chess", 1)
                },
                &key,
            )
        };
        let bundle = with(Some("The classic board game."), &["board", "two-player"]).unwrap();
        let decoded = ProgramBundle::decode(&bundle.to_bytes()).unwrap();
        assert_eq!(
            decoded.manifest().description.as_deref(),
            Some("The classic board game.")
        );
        assert_eq!(decoded.manifest().categories, ["board", "two-player"]);
        let bytes = bundle.to_bytes();
        let edited = String::from_utf8_lossy(&bytes).replacen("two-player", "one-player", 1);
        assert_eq!(
            ProgramBundle::decode(edited.as_bytes())
                .unwrap_err()
                .check(),
            "bundle_signature",
            "a registry cannot alter signed discovery metadata"
        );
        assert!(
            !String::from_utf8_lossy(&spec_bundle_bytes()).contains("categories"),
            "absent metadata is not serialised"
        );

        let check = |description: Option<&str>, categories: &[&str]| {
            with(description, categories).unwrap_err().check()
        };
        let long = "x".repeat(MAX_DESCRIPTION_BYTES + 1);
        assert_eq!(check(Some(&long), &[]), "manifest");
        assert_eq!(check(None, &["Board"]), "manifest");
        assert_eq!(check(None, &[""]), "manifest");
        assert_eq!(check(None, &["board", "board"]), "manifest");
        let many: Vec<String> = (0..=MAX_CATEGORIES).map(|i| format!("c{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(check(None, &many), "manifest");
    }

    fn spec_bundle_bytes() -> Vec<u8> {
        export(PAYLOAD.to_vec(), spec("chess", 1), &alice())
            .unwrap()
            .to_bytes()
    }

    #[test]
    fn a_fork_of_a_fork_carries_the_whole_ordered_chain() {
        let parent = original();
        let child = fork(
            &parent,
            b"bob's edit".to_vec(),
            ProgramSpec {
                name: "chess-variant",
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &bob(),
        )
        .unwrap();
        let carol = SigningKey::from_bytes(&[3; 32]);
        let grandchild = fork(&child, PAYLOAD.to_vec(), spec("chess", 1), &carol).unwrap();
        let decoded = ProgramBundle::decode(&grandchild.to_bytes()).unwrap();
        assert_eq!(
            decoded.manifest().lineage,
            vec![parent.identity(), child.identity()],
            "oldest first, the direct parent last"
        );
        assert_eq!(decoded.manifest().parent(), Some(&child.identity()));
        assert_eq!(
            decoded.identity().author,
            encode_hex(&carol.verifying_key().to_bytes()),
            "the fork is the forking author's work"
        );
        assert_ne!(decoded.identity(), parent.identity());
    }

    #[test]
    fn manifest_lineage_requires_distinct_full_identities() {
        let parent = original();
        let child = fork(&parent, PAYLOAD.to_vec(), spec("chess", 1), &bob()).unwrap();
        let current = fork(&child, PAYLOAD.to_vec(), spec("chess", 2), &bob()).unwrap();

        let a = parent.identity();
        let b = child.identity();
        assert!(check_manifest(current.manifest()).is_ok());
        for ancestors in [vec![a.clone(), a.clone()], vec![a.clone(), b, a]] {
            // Exercise the shared validator directly; no signed test
            // artifact needs to be produced from an invalid manifest.
            let mut manifest = current.manifest().clone();
            manifest.lineage = ancestors;
            let error = check_manifest(&manifest).unwrap_err();
            assert_eq!(error.check(), "lineage");
            assert!(error.to_string().contains("repeats an earlier identity"));
        }
    }

    #[test]
    fn a_lineage_edit_breaks_the_bundle_signature() {
        let child = fork(&original(), PAYLOAD.to_vec(), spec("chess", 1), &bob()).unwrap();
        let bytes = child.to_bytes();
        let (range, _) = layout(&bytes);
        let mut manifest: BundleManifest = serde_json::from_slice(&bytes[range]).unwrap();
        manifest.lineage.clear();
        let dropped = serde_json::to_vec(&manifest).unwrap();
        let error = ProgramBundle::decode(&with_manifest(&bytes, &dropped)).unwrap_err();
        assert_eq!(
            error.check(),
            "bundle_signature",
            "dropping attribution: {error}"
        );
    }

    #[test]
    fn a_record_verifies_without_its_payload_and_refuses_edits() {
        let bundle = fork(&original(), PAYLOAD.to_vec(), spec("chess", 1), &bob()).unwrap();
        let record = bundle.record();
        assert_eq!(record.verify().unwrap(), *bundle.manifest());
        assert!(record.describes(&bundle));
        assert!(!record.describes(&original()));

        let edited = BundleRecord {
            manifest: record
                .manifest
                .replacen(r#""version":1"#, r#""version":2"#, 1),
            ..record.clone()
        };
        assert_eq!(edited.verify().unwrap_err().check(), "bundle_signature");
        let foreign = BundleRecord {
            bundle_signature: original().record().bundle_signature,
            ..record.clone()
        };
        assert_eq!(foreign.verify().unwrap_err().check(), "bundle_signature");
        let repeated = BundleRecord {
            manifest: record.manifest.replacen('{', r#"{"name":"x","#, 1),
            ..record
        };
        assert_eq!(repeated.verify().unwrap_err().check(), "manifest");
    }

    #[test]
    fn a_lineage_naming_the_program_itself_is_refused() {
        let parent = original();
        let error = fork(&parent, PAYLOAD.to_vec(), spec("chess", 3), &alice()).unwrap_err();
        assert_eq!(error.check(), "lineage", "{error}");
    }

    #[test]
    fn signed_changelog_round_trips_and_refuses_tampering_and_bounds() {
        let notes = "Fix off-by-one in endgame scoring.\n- Preserves saved board state.";
        let with_notes =
            export_with_changelog(PAYLOAD.to_vec(), spec("chess", 2), Some(notes), &alice())
                .unwrap();
        let decoded = ProgramBundle::decode(&with_notes.to_bytes()).unwrap();
        assert_eq!(decoded.manifest().changelog.as_deref(), Some(notes));
        assert_eq!(
            with_notes.record().verify().unwrap().changelog.as_deref(),
            Some(notes)
        );

        let forked = fork_with_changelog(
            &with_notes,
            b"bob's fork payload".to_vec(),
            spec("chess-fork", 1),
            Some("Fork release notes"),
            &bob(),
        )
        .unwrap();
        let decoded_fork = ProgramBundle::decode(&forked.to_bytes()).unwrap();
        assert_eq!(
            decoded_fork.manifest().changelog.as_deref(),
            Some("Fork release notes")
        );
        assert_eq!(decoded_fork.manifest().lineage, vec![with_notes.identity()]);

        // Backward compatibility: omitting changelog produces identical raw
        // manifest bytes without a `"changelog"` key, and a legacy signed
        // manifest omitting `"changelog"` verifies cleanly with `None`.
        let without_notes = export(PAYLOAD.to_vec(), spec("chess", 1), &alice()).unwrap();
        let without_notes_opt =
            export_with_changelog(PAYLOAD.to_vec(), spec("chess", 1), None, &alice()).unwrap();
        assert_eq!(without_notes.to_bytes(), without_notes_opt.to_bytes());
        assert!(
            !without_notes.record().manifest.contains("\"changelog\""),
            "absent changelog is omitted from signed manifest JSON"
        );
        assert_eq!(without_notes.record().verify().unwrap().changelog, None);

        // Tamper 1: mutate signed changelog text.
        let bytes = with_notes.to_bytes();
        let (range, _) = layout(&bytes);
        let mut manifest: BundleManifest = serde_json::from_slice(&bytes[range]).unwrap();
        manifest.changelog = Some("Tampered release notes".to_owned());
        let mutated_manifest = serde_json::to_vec(&manifest).unwrap();
        assert_eq!(
            ProgramBundle::decode(&with_manifest(&bytes, &mutated_manifest))
                .unwrap_err()
                .check(),
            "bundle_signature"
        );
        let mutated_record = BundleRecord {
            manifest: String::from_utf8(mutated_manifest).unwrap(),
            ..with_notes.record()
        };
        assert_eq!(
            mutated_record.verify().unwrap_err().check(),
            "bundle_signature"
        );

        // Tamper 2: strip signed changelog.
        manifest.changelog = None;
        let stripped_manifest = serde_json::to_vec(&manifest).unwrap();
        assert_eq!(
            ProgramBundle::decode(&with_manifest(&bytes, &stripped_manifest))
                .unwrap_err()
                .check(),
            "bundle_signature"
        );
        let stripped_record = BundleRecord {
            manifest: String::from_utf8(stripped_manifest).unwrap(),
            ..with_notes.record()
        };
        assert_eq!(
            stripped_record.verify().unwrap_err().check(),
            "bundle_signature"
        );

        // Tamper 3: inject changelog into a bundle signed without one.
        let legacy_bytes = without_notes.to_bytes();
        let (legacy_range, _) = layout(&legacy_bytes);
        let mut legacy_manifest: BundleManifest =
            serde_json::from_slice(&legacy_bytes[legacy_range]).unwrap();
        legacy_manifest.changelog = Some("Injected by registry".to_owned());
        let injected_manifest = serde_json::to_vec(&legacy_manifest).unwrap();
        assert_eq!(
            ProgramBundle::decode(&with_manifest(&legacy_bytes, &injected_manifest))
                .unwrap_err()
                .check(),
            "bundle_signature"
        );
        let injected_record = BundleRecord {
            manifest: String::from_utf8(injected_manifest).unwrap(),
            ..without_notes.record()
        };
        assert_eq!(
            injected_record.verify().unwrap_err().check(),
            "bundle_signature"
        );

        // Bounds: empty, whitespace-only, and over MAX_CHANGELOG_BYTES fail.
        assert_eq!(
            export_with_changelog(PAYLOAD.to_vec(), spec("chess", 2), Some(""), &alice())
                .unwrap_err()
                .check(),
            "manifest"
        );
        assert_eq!(
            export_with_changelog(
                PAYLOAD.to_vec(),
                spec("chess", 2),
                Some("  \n\t  "),
                &alice()
            )
            .unwrap_err()
            .check(),
            "manifest"
        );
        let oversized = "x".repeat(MAX_CHANGELOG_BYTES + 1);
        assert_eq!(
            export_with_changelog(
                PAYLOAD.to_vec(),
                spec("chess", 2),
                Some(&oversized),
                &alice()
            )
            .unwrap_err()
            .check(),
            "manifest"
        );
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn viewer_strategy() -> impl Strategy<Value = Viewer> {
        prop_oneof![
            any::<u64>().prop_map(|pid| Viewer::Seat { pid }),
            (any::<u64>(), "[a-zA-Z0-9_-]{0,24}")
                .prop_map(|(pid, role)| Viewer::Role { pid, role }),
            Just(Viewer::Spectator),
            Just(Viewer::PublicArchive),
        ]
    }

    proptest! {
        #[test]
        fn is_portable_category_matches_exact_grammar(candidate in ".{0,80}") {
            let expected = !candidate.is_empty()
                && candidate.len() <= MAX_CATEGORY_BYTES
                && candidate
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            prop_assert_eq!(is_portable_category(&candidate), expected);
        }

        #[test]
        fn parse_hex_32_roundtrips_lowercase_and_rejects_uppercase_or_wrong_len(
            bytes in any::<[u8; 32]>(),
            extra in "[0-9a-f]{1,4}",
        ) {
            let encoded = encode_hex(&bytes);
            prop_assert_eq!(parse_hex::<32>(&encoded), Some(bytes));

            let upper = encoded.to_ascii_uppercase();
            if upper != encoded {
                prop_assert_eq!(parse_hex::<32>(&upper), None);
            }

            let shorter = &encoded[..encoded.len() - 2];
            prop_assert_eq!(parse_hex::<32>(shorter), None);

            let longer = format!("{encoded}{extra}");
            prop_assert_eq!(parse_hex::<32>(&longer), None);
        }

        #[test]
        fn viewer_json_roundtrips_for_all_variants(viewer in viewer_strategy()) {
            let wire = serde_json::to_string(&viewer).unwrap();
            let decoded: Viewer = serde_json::from_str(&wire).unwrap();
            prop_assert_eq!(decoded, viewer);
        }

        #[test]
        fn decode_never_panics_on_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
            let _ = ProgramBundle::decode(&bytes);
        }

        #[test]
        fn export_decode_roundtrip_and_single_byte_tamper_rejected(
            payload in prop::collection::vec(any::<u8>(), 1..128),
            name in "[a-z][a-z0-9_-]{0,15}",
            version in any::<u64>(),
            key_seed in any::<[u8; 32]>(),
            tamper_selector in any::<usize>(),
        ) {
            let key = SigningKey::from_bytes(&key_seed);
            let spec = ProgramSpec {
                name: &name,
                version,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            };
            let bundle = export(payload.clone(), spec, &key).unwrap();
            let encoded = bundle.to_bytes();
            let decoded = ProgramBundle::decode(&encoded).unwrap();

            prop_assert_eq!(decoded.identity(), bundle.identity());
            prop_assert_eq!(decoded.payload(), payload.as_slice());

            let record = decoded.record();
            let verified = record.verify().unwrap();
            prop_assert_eq!(verified.identity(), bundle.identity());
            prop_assert!(record.describes(&decoded));

            let manifest_id = release_manifest_identity(&record.manifest);
            prop_assert_eq!(manifest_id.len(), 64);
            prop_assert!(parse_hex::<32>(&manifest_id).is_some());

            let idx = tamper_selector % encoded.len();
            let mut tampered = encoded;
            tampered[idx] ^= 0x01;
            prop_assert!(ProgramBundle::decode(&tampered).is_err());
        }
    }
}

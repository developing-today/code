//! Complete inventory and atomic item-base storage (REC-01b,
//! step 2 of the fleet-reconciliation plan for #9159).
//!
//! Two obligations live here, and they are kept separate exactly
//! as the acceptance contract separates them:
//!
//! 1. **Typed completeness** (REC-01, FI02/FI15, P02/P07/P09). An
//!    inventory of one peer is a set of pages. It is *complete*
//!    only when the explicit completeness predicate holds: pages
//!    form one contiguous run starting at page 0, exactly the
//!    last page is terminal (no continuation), and no logical
//!    item appears twice. Only a complete inventory that also
//!    authenticates against its fixture manifest can prove an
//!    item's *absence* — a partial page set proves nothing about
//!    items it never listed, so absence from a partial inventory
//!    is never deletion evidence.
//!
//! 2. **Atomic item-base storage** (plan Q1 default: temp file,
//!    rename, checkpoint transaction). A [`VerifiedItemBase`] is
//!    written to a temporary artifact, renamed into place, and
//!    only then committed by a checkpoint that binds the
//!    artifact's SHA-256 digest to the durable event prefix the
//!    base rests on. The checkpoint is the commit point: a
//!    renamed artifact with no checkpoint is an orphan, not
//!    authority, and loading it is refused. Item bases are
//!    per-item objects; the [`ScopeWatermark`] produced by a
//!    complete inventory is a separate object and neither is
//!    constructible from the other.
//!
//! Synthetic fixtures only: no provider calls, no vault access,
//! no live entrypoint. Artifact payloads are encrypted-artifact
//! references and digests — never plaintext secret state.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::contract::{
    EncryptedArtifactRef, PortError, ReadbackProof, ScopeWatermark, VerifiedItemBase,
};
pub use crate::model::{
    LogicalId, MappingVersion, NativeBinding, NativeId, PolicyVersion, Revision, ScopeEpoch,
    ScopeId,
};

/// One item as listed by one inventory page: its logical identity,
/// the native binding observed for it, and the field-catalog
/// digest the listing projected. Identity only — no values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryEntry {
    pub logical_id: LogicalId,
    pub binding: NativeBinding,
    pub field_catalog_digest: String,
}

/// One page of a peer inventory listing. `continuation` is the
/// opaque token naming the next page; `None` marks the terminal
/// page. A page set whose terminal page has not arrived is by
/// construction partial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryPage {
    pub index: u32,
    pub entries: Vec<InventoryEntry>,
    pub continuation: Option<String>,
}

/// The authenticated fixture manifest an inventory is checked
/// against: the scope it claims to cover, the exact item count,
/// and the SHA-256 digest of the canonical inventory rendering.
/// An inventory whose rendering does not match its manifest is
/// not authority for anything, complete or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureManifest {
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub item_count: u64,
    pub inventory_digest: String,
}

/// Why an inventory is not complete. The predicate is explicit so
/// callers (and tests) can name the exact gap instead of treating
/// "not complete" as a boolean fog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completeness {
    /// Every page of the declared listing is present, contiguous,
    /// and properly terminated.
    Complete,
    /// No pages at all were collected.
    Empty,
    /// The terminal page (continuation `None`) has not arrived.
    MissingTerminalPage,
    /// A page index inside the run is absent.
    MissingPage { index: u32 },
    /// A non-terminal page claims to end the listing, or the
    /// terminal page is not the highest index.
    MisplacedTerminal { index: u32 },
    /// The same logical item was listed twice.
    DuplicateItem { logical_id: LogicalId },
}

impl Completeness {
    pub fn is_complete(&self) -> bool {
        matches!(self, Completeness::Complete)
    }
}

/// A set of inventory pages collected for one scope at one epoch,
/// plus the completeness predicate and absence proof over them.
#[derive(Debug, Clone)]
pub struct InventoryAssembly {
    scope_id: ScopeId,
    scope_epoch: ScopeEpoch,
    pages: BTreeMap<u32, InventoryPage>,
}

impl InventoryAssembly {
    pub fn new(scope_id: ScopeId, scope_epoch: ScopeEpoch) -> Self {
        InventoryAssembly {
            scope_id,
            scope_epoch,
            pages: BTreeMap::new(),
        }
    }

    pub fn scope_id(&self) -> &ScopeId {
        &self.scope_id
    }

    pub fn scope_epoch(&self) -> ScopeEpoch {
        self.scope_epoch
    }

    /// Add one page. Re-adding the identical page is a no-op;
    /// a different page under an already-seen index is a
    /// conflict and is refused — two listings of "page N" cannot
    /// both be authority.
    pub fn add_page(&mut self, page: InventoryPage) -> Result<(), PortError> {
        match self.pages.get(&page.index) {
            Some(existing) if existing != &page => Err(PortError(format!(
                "inventory page {} conflicts with the page already collected",
                page.index
            ))),
            _ => {
                self.pages.insert(page.index, page);
                Ok(())
            }
        }
    }

    /// All entries, in page order.
    pub fn entries(&self) -> Vec<&InventoryEntry> {
        self.pages.values().flat_map(|p| p.entries.iter()).collect()
    }

    /// The explicit completeness predicate (P09): contiguous from
    /// page 0, exactly the highest page terminal, no duplicates.
    pub fn completeness(&self) -> Completeness {
        if self.pages.is_empty() {
            return Completeness::Empty;
        }
        let max = *self.pages.keys().next_back().expect("non-empty");
        for index in 0..=max {
            if !self.pages.contains_key(&index) {
                return Completeness::MissingPage { index };
            }
        }
        for (index, page) in &self.pages {
            let is_last = *index == max;
            if is_last && page.continuation.is_some() {
                return Completeness::MissingTerminalPage;
            }
            if !is_last && page.continuation.is_none() {
                return Completeness::MisplacedTerminal { index: *index };
            }
        }
        let mut seen: Vec<&LogicalId> = Vec::new();
        for entry in self.entries() {
            if seen.contains(&&entry.logical_id) {
                return Completeness::DuplicateItem {
                    logical_id: entry.logical_id.clone(),
                };
            }
            seen.push(&entry.logical_id);
        }
        Completeness::Complete
    }

    /// Canonical rendering the manifest digest is taken over:
    /// fixed field order, entries sorted by logical ID (they are
    /// a set; page arrival order is not identity).
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut entries: Vec<&InventoryEntry> = self.entries();
        entries.sort_by(|a, b| a.logical_id.cmp(&b.logical_id));
        let mut out = String::new();
        out.push_str("fleet-recon-inventory/1\n");
        out.push_str(&format!("scope:{}\n", self.scope_id.as_str()));
        out.push_str(&format!("scope-epoch:{}\n", self.scope_epoch.0));
        for entry in entries {
            out.push_str(&format!(
                "item:{}:{}:{}:{}\n",
                entry.logical_id.as_str(),
                entry.binding.native_id.as_str(),
                entry.binding.revision.as_str(),
                entry.field_catalog_digest
            ));
        }
        out.into_bytes()
    }

    /// SHA-256 hex digest of [`InventoryAssembly::canonical_bytes`].
    pub fn digest(&self) -> String {
        sha256_hex(&self.canonical_bytes())
    }

    /// True when this assembly authenticates against the manifest:
    /// same scope and epoch, exact item count, exact digest. A
    /// complete-but-unauthenticated inventory is still not
    /// authority.
    pub fn authenticates(&self, manifest: &FixtureManifest) -> bool {
        self.scope_id == manifest.scope_id
            && self.scope_epoch == manifest.scope_epoch
            && self.entries().len() as u64 == manifest.item_count
            && self.digest() == manifest.inventory_digest
    }

    /// Prove that `item` is absent from this scope. Returns a
    /// proof only when the inventory is complete *and*
    /// authenticated *and* the item is not listed. Every other
    /// state — partial pages, a missing terminal page, a digest
    /// mismatch — proves nothing and returns `None`: absence of
    /// evidence is never deletion evidence (FI02/FI15).
    pub fn prove_absence(
        &self,
        manifest: &FixtureManifest,
        item: &LogicalId,
    ) -> Option<AbsenceProof> {
        if !self.completeness().is_complete() || !self.authenticates(manifest) {
            return None;
        }
        if self.entries().iter().any(|e| &e.logical_id == item) {
            return None;
        }
        Some(AbsenceProof {
            scope_id: self.scope_id.clone(),
            scope_epoch: self.scope_epoch,
            item: item.clone(),
            inventory_digest: self.digest(),
        })
    }

    /// The scope watermark this inventory supports: a separate
    /// object from any item base, minted only by a complete,
    /// authenticated inventory, and bound to the durable event
    /// prefix the completeness claim rests on. Partial progress
    /// never produces one.
    pub fn scope_watermark(
        &self,
        manifest: &FixtureManifest,
        complete_event_prefix_len: u64,
    ) -> Option<ScopeWatermark> {
        if !self.completeness().is_complete() || !self.authenticates(manifest) {
            return None;
        }
        Some(ScopeWatermark {
            scope_id: self.scope_id.clone(),
            scope_epoch: self.scope_epoch,
            complete_event_prefix_len,
        })
    }
}

/// Proof that one item is absent from one scope, issued only by a
/// complete, authenticated inventory. Carries the inventory
/// digest it rests on so a later inventory can supersede it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbsenceProof {
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub item: LogicalId,
    pub inventory_digest: String,
}

/// SHA-256 hex digest helper (ciphertext/evidence digests only;
/// hashing plaintext values is forbidden in this programme).
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest.iter() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

// ----------------------------------------------------------------
// Atomic item-base storage: temp write, rename, checkpoint commit.
// ----------------------------------------------------------------

/// Canonical byte rendering of a [`VerifiedItemBase`] for storage.
/// Deterministic fixed field order; the checkpoint binds the
/// SHA-256 of exactly these bytes.
pub fn base_canonical_bytes(base: &VerifiedItemBase) -> Vec<u8> {
    let mut out = String::new();
    out.push_str("fleet-recon-item-base/1\n");
    out.push_str(&format!("logical:{}\n", esc(base.logical_id.as_str())));
    out.push_str(&format!(
        "source:{}:{}\n",
        esc(base.source.native_id.as_str()),
        esc(base.source.revision.as_str())
    ));
    out.push_str(&format!(
        "target:{}:{}\n",
        esc(base.target.native_id.as_str()),
        esc(base.target.revision.as_str())
    ));
    out.push_str(&format!("scope-epoch:{}\n", base.scope_epoch.0));
    out.push_str(&format!("mapping:{}\n", base.mapping_version.0));
    out.push_str(&format!("policy:{}\n", base.policy_version.0));
    out.push_str(&format!(
        "payload:{}:{}:{}\n",
        esc(&base.payload_ref.artifact_id),
        esc(&base.payload_ref.ciphertext_sha256),
        base.payload_ref.cipher
    ));
    out.push_str(&format!("prefix:{}\n", base.event_prefix_len));
    out.push_str(&format!(
        "source-readback:{}:{}:{}\n",
        esc(base.source_readback.binding.native_id.as_str()),
        esc(base.source_readback.binding.revision.as_str()),
        esc(&base.source_readback.field_catalog_digest)
    ));
    out.push_str(&format!(
        "target-readback:{}:{}:{}\n",
        esc(base.target_readback.binding.native_id.as_str()),
        esc(base.target_readback.binding.revision.as_str()),
        esc(&base.target_readback.field_catalog_digest)
    ));
    out.into_bytes()
}

fn esc(s: &str) -> String {
    s.replace('%', "%25")
        .replace(':', "%3A")
        .replace('\n', "%0A")
}

fn unesc(s: &str) -> String {
    s.replace("%3A", ":")
        .replace("%0A", "\n")
        .replace("%25", "%")
}

fn parse_base(bytes: &[u8]) -> Result<VerifiedItemBase, PortError> {
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| PortError("item-base artifact is not UTF-8".to_string()))?;
    let mut lines = text.lines();
    if lines.next() != Some("fleet-recon-item-base/1") {
        return Err(PortError("item-base artifact header mismatch".to_string()));
    }
    let mut get = |label: &str| -> Result<String, PortError> {
        let line = lines
            .next()
            .ok_or_else(|| PortError(format!("item-base artifact truncated at {label}")))?;
        line.strip_prefix(&format!("{label}:"))
            .map(|v| v.to_string())
            .ok_or_else(|| PortError(format!("item-base artifact field order at {label}")))
    };
    let logical_id = LogicalId::new(unesc(&get("logical")?));
    let mut binding = |label: &str| -> Result<NativeBinding, PortError> {
        let raw = get(label)?;
        let mut parts = raw.split(':');
        let native = parts
            .next()
            .ok_or_else(|| PortError(format!("binding {label} missing native id")))?;
        let revision = parts
            .next()
            .ok_or_else(|| PortError(format!("binding {label} missing revision")))?;
        Ok(NativeBinding::new(
            NativeId::new(unesc(native)),
            Revision::new(unesc(revision)),
        ))
    };
    let source = binding("source")?;
    let target = binding("target")?;
    let scope_epoch = ScopeEpoch(parse_u64(&get("scope-epoch")?, "scope-epoch")?);
    let mapping_version = MappingVersion(parse_u32(&get("mapping")?, "mapping")?);
    let policy_version = PolicyVersion(parse_u32(&get("policy")?, "policy")?);
    let payload_raw = get("payload")?;
    let mut payload_parts = payload_raw.split(':');
    let artifact_id = unesc(
        payload_parts
            .next()
            .ok_or_else(|| PortError("payload missing artifact id".to_string()))?,
    );
    let ciphertext_sha256 = unesc(
        payload_parts
            .next()
            .ok_or_else(|| PortError("payload missing digest".to_string()))?,
    );
    let mut payload_ref = EncryptedArtifactRef::new(artifact_id, ciphertext_sha256);
    if let Some(cipher) = payload_parts.next() {
        if cipher != payload_ref.cipher {
            return Err(PortError(format!(
                "payload cipher {cipher} is not the pinned suite"
            )));
        }
    }
    payload_ref.cipher = super::contract::ARTIFACT_CIPHER_NAME;
    let event_prefix_len = parse_u64(&get("prefix")?, "prefix")?;
    let mut readback = |label: &str| -> Result<ReadbackProof, PortError> {
        let raw = get(label)?;
        let mut parts = raw.split(':');
        let native = parts
            .next()
            .ok_or_else(|| PortError(format!("readback {label} missing native id")))?;
        let revision = parts
            .next()
            .ok_or_else(|| PortError(format!("readback {label} missing revision")))?;
        let digest = parts
            .next()
            .ok_or_else(|| PortError(format!("readback {label} missing digest")))?;
        Ok(ReadbackProof {
            binding: NativeBinding::new(
                NativeId::new(unesc(native)),
                Revision::new(unesc(revision)),
            ),
            field_catalog_digest: unesc(digest),
        })
    };
    let source_readback = readback("source-readback")?;
    let target_readback = readback("target-readback")?;
    Ok(VerifiedItemBase {
        logical_id,
        source,
        target,
        scope_epoch,
        mapping_version,
        policy_version,
        payload_ref,
        event_prefix_len,
        source_readback,
        target_readback,
    })
}

fn parse_u64(s: &str, label: &str) -> Result<u64, PortError> {
    s.parse()
        .map_err(|_| PortError(format!("item-base field {label} is not a number")))
}

fn parse_u32(s: &str, label: &str) -> Result<u32, PortError> {
    s.parse()
        .map_err(|_| PortError(format!("item-base field {label} is not a number")))
}

/// File-backed atomic item-base store rooted at one directory.
///
/// Write path: `write_temp` → `rename_temp` → `commit_checkpoint`.
/// The checkpoint is the commit point and the only authority: it
/// binds the artifact digest and the durable event prefix.
/// `load_authoritative` returns a base only when a checkpoint
/// exists, its digest matches the artifact on disk, and its
/// prefix equals the base's own event prefix.
#[derive(Debug, Clone)]
pub struct ItemBaseStore {
    root: PathBuf,
}

impl ItemBaseStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, PortError> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(&root)
            .map_err(|e| PortError(format!("cannot create item-base store: {e}")))?;
        Ok(ItemBaseStore { root })
    }

    fn file_stem(item: &LogicalId) -> String {
        // Logical IDs are fixture identifiers; map anything that
        // is not a plain filename character to %XX so an ID can
        // never escape the store directory.
        let mut out = String::new();
        for byte in item.as_str().bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
                out.push(byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    fn temp_path(&self, item: &LogicalId, nonce: u64) -> PathBuf {
        self.root
            .join(format!("{}.tmp-{nonce}", Self::file_stem(item)))
    }

    fn artifact_path(&self, item: &LogicalId) -> PathBuf {
        self.root
            .join(format!("{}.artifact", Self::file_stem(item)))
    }

    fn checkpoint_path(&self, item: &LogicalId) -> PathBuf {
        self.root
            .join(format!("{}.checkpoint", Self::file_stem(item)))
    }

    /// Stage a base into a temporary artifact and flush it to
    /// disk. A staged artifact is not authority.
    pub fn write_temp(&self, base: &VerifiedItemBase, nonce: u64) -> Result<PathBuf, PortError> {
        use std::io::Write;
        let path = self.temp_path(&base.logical_id, nonce);
        let bytes = base_canonical_bytes(base);
        let mut file = std::fs::File::create(&path)
            .map_err(|e| PortError(format!("cannot stage item base: {e}")))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| PortError(format!("cannot flush item base: {e}")))?;
        Ok(path)
    }

    /// Atomically rename a staged artifact into place. A renamed
    /// artifact is durable but still not authority — only the
    /// checkpoint commits it.
    pub fn rename_temp(
        &self,
        temp: &Path,
        item: &LogicalId,
    ) -> Result<EncryptedArtifactRef, PortError> {
        let dest = self.artifact_path(item);
        std::fs::rename(temp, &dest)
            .map_err(|e| PortError(format!("cannot rename item base: {e}")))?;
        let bytes = std::fs::read(&dest)
            .map_err(|e| PortError(format!("cannot read renamed artifact: {e}")))?;
        Ok(EncryptedArtifactRef::new(
            format!("item-base:{}", item.as_str()),
            sha256_hex(&bytes),
        ))
    }

    /// Commit a checkpoint for the renamed artifact: binds the
    /// artifact digest to the base's durable event prefix. This
    /// is the commit point of the store's transaction.
    pub fn commit_checkpoint(&self, base: &VerifiedItemBase) -> Result<(), PortError> {
        use std::io::Write;
        let artifact = self.artifact_path(&base.logical_id);
        let bytes = std::fs::read(&artifact)
            .map_err(|e| PortError(format!("cannot read artifact for checkpoint: {e}")))?;
        let digest = sha256_hex(&bytes);
        let parsed = parse_base(&bytes)?;
        if parsed != *base {
            return Err(PortError(
                "renamed artifact does not match the base being checkpointed".to_string(),
            ));
        }
        let content = format!(
            "fleet-recon-checkpoint/1\nlogical:{}\ndigest:{}\nprefix:{}\n",
            esc(base.logical_id.as_str()),
            digest,
            base.event_prefix_len
        );
        let tmp = self.root.join(format!(
            "{}.checkpoint.tmp",
            Self::file_stem(&base.logical_id)
        ));
        let mut file = std::fs::File::create(&tmp)
            .map_err(|e| PortError(format!("cannot stage checkpoint: {e}")))?;
        file.write_all(content.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| PortError(format!("cannot flush checkpoint: {e}")))?;
        std::fs::rename(&tmp, self.checkpoint_path(&base.logical_id))
            .map_err(|e| PortError(format!("cannot commit checkpoint: {e}")))?;
        Ok(())
    }

    /// The full transaction: stage, rename, checkpoint.
    pub fn store_authoritative(
        &self,
        base: &VerifiedItemBase,
        nonce: u64,
    ) -> Result<EncryptedArtifactRef, PortError> {
        let temp = self.write_temp(base, nonce)?;
        let artifact_ref = self.rename_temp(&temp, &base.logical_id)?;
        self.commit_checkpoint(base)?;
        Ok(artifact_ref)
    }

    /// Load the authoritative base for an item, if one exists.
    /// No checkpoint → `Ok(None)` (an orphaned renamed artifact is
    /// not authority). A checkpoint whose digest or prefix does
    /// not match the artifact is an error, never a silent load.
    pub fn load_authoritative(
        &self,
        item: &LogicalId,
    ) -> Result<Option<VerifiedItemBase>, PortError> {
        let checkpoint = self.checkpoint_path(item);
        if !checkpoint.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&checkpoint)
            .map_err(|e| PortError(format!("cannot read checkpoint: {e}")))?;
        let mut digest: Option<String> = None;
        let mut prefix: Option<u64> = None;
        for line in text.lines().skip(1) {
            if let Some(v) = line.strip_prefix("digest:") {
                digest = Some(v.to_string());
            }
            if let Some(v) = line.strip_prefix("prefix:") {
                prefix = Some(parse_u64(v, "prefix")?);
            }
        }
        let digest =
            digest.ok_or_else(|| PortError("checkpoint carries no artifact digest".to_string()))?;
        let prefix =
            prefix.ok_or_else(|| PortError("checkpoint carries no event prefix".to_string()))?;
        let bytes = std::fs::read(self.artifact_path(item))
            .map_err(|e| PortError(format!("cannot read committed artifact: {e}")))?;
        if sha256_hex(&bytes) != digest {
            return Err(PortError(
                "checkpoint digest does not match the artifact on disk".to_string(),
            ));
        }
        let base = parse_base(&bytes)?;
        if base.event_prefix_len != prefix {
            return Err(PortError(
                "checkpoint prefix does not match the base event prefix".to_string(),
            ));
        }
        Ok(Some(base))
    }
}

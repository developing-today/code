//! Unison-style 3-tier namespace stack resolver and pinned-hash build manifest
//! (issue `#28275`, related `#28005`).
//!
//! Composes directly with the existing verified binding types and priority
//! resolver in [`crate::namespace_binding_resolution`] without duplicating
//! name normalization, lease expiry, or publisher authorization logic:
//!
//! 1. [`StackTier::LocalOverride`] — viewer's personal override (highest tier)
//! 2. [`StackTier::ServerOverride`] — hosted server's chosen implementation
//! 3. [`StackTier::OfficialChannel`] — publisher's signed update channel (base)
//!
//! A [`PinnedBuildManifest`] lets an app or build lock `{ name -> exact target
//! and envelope version }` deterministically, Unison-style, regardless of
//! mutable channel or server updates. Under [`PinPolicy::StrictPin`] (the
//! default), a pinned entry always wins over both server overrides and official
//! channel updates while still surfacing [`ChannelUpdateStatus`] so callers can
//! inspect newer channel versions without mutating the pin. Under
//! [`PinPolicy::LocalOverrideWins`], only an explicit viewer override takes
//! precedence over a pin — a server override never silently replaces it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use id_core::graph::namespace_binding::{
    BindingComparison, LogicalObjectId, OpenedNamespaceBinding,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use crate::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use crate::namespace_binding_resolution::{
    BindingPriorityMatch, BindingUpstream, resolve_priority_bindings,
};

/// Ordered tiers of the 3-tier namespace stack, from highest to lowest priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StackTier {
    /// Viewer's personal local override.
    LocalOverride,
    /// Hosted server's chosen implementation override.
    ServerOverride,
    /// Official publisher's signed update channel.
    OfficialChannel,
}

impl StackTier {
    /// Stable label for diagnostics and resolution explanations.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalOverride => "local-override",
            Self::ServerOverride => "server-override",
            Self::OfficialChannel => "official-channel",
        }
    }
}

impl fmt::Display for StackTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which layer supplied a resolved binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StackSource {
    /// Supplied by a [`PinnedBuildManifest`] entry.
    PinnedBuild,
    /// Supplied by one of the three mutable/leased namespace stack tiers.
    Tier(StackTier),
}

impl StackSource {
    /// Stable label for diagnostics and resolution explanations.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PinnedBuild => "pinned-build",
            Self::Tier(tier) => tier.as_str(),
        }
    }
}

impl fmt::Display for StackSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How [`NamespaceStack::resolve`] arbitrates between a pinned build entry and
/// a viewer's local override.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PinPolicy {
    /// Strict Unison-style immutability: pinned entries always win over local
    /// overrides, server overrides, and official channel updates.
    #[default]
    StrictPin,
    /// Viewer opt-in: a live, authorized local user override may override a
    /// pinned entry, while server overrides and channel updates still cannot.
    LocalOverrideWins,
    /// Ignore build pins and resolve purely through the 3-tier mutable stack
    /// (useful when explicitly inspecting or upgrading against live channels).
    IgnorePins,
}

/// One exact, immutable pin inside a [`PinnedBuildManifest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedBuildEntry {
    /// Original human-readable name path and comparison profile.
    pub path: NamePath,
    /// Stable logical object identity the build locks to.
    pub target: LogicalObjectId,
    /// Exact signed envelope version/hash the build locks to.
    pub pinned_version: EnvelopeId,
}

impl PinnedBuildEntry {
    /// Construct a validated pin entry for an exact `(target, pinned_version)`.
    #[must_use]
    pub const fn new(path: NamePath, target: LogicalObjectId, pinned_version: EnvelopeId) -> Self {
        Self {
            path,
            target,
            pinned_version,
        }
    }
}

/// Errors produced by [`PinnedBuildManifest`] validation and stack resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamespaceStackError {
    /// Underlying path or binding validation failed.
    Name(NameCandidateError),
    /// A manifest attempted to pin a binding from a different namespace graph.
    NamespaceMismatch {
        /// Namespace owning the manifest.
        expected: LogicalGraphId,
        /// Namespace carried by the binding.
        found: LogicalGraphId,
    },
    /// A manifest received two conflicting pins for the same normalized name key.
    ConflictingPin {
        /// Normalized lookup key that collided.
        key: Vec<String>,
    },
    /// A manifest lookup key used a comparison profile that did not match the
    /// manifest's stored entry.
    ProfileMismatch {
        /// Comparison profile requested by the caller.
        requested: ComparisonProfile,
        /// Comparison profile stored in the manifest entry.
        stored: ComparisonProfile,
    },
}

impl fmt::Display for NamespaceStackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(err) => write!(f, "{err}"),
            Self::NamespaceMismatch { .. } => {
                f.write_str("pinned binding belongs to a different namespace")
            }
            Self::ConflictingPin { key } => {
                write!(f, "conflicting build pins for name path {}", key.join("/"))
            }
            Self::ProfileMismatch { requested, stored } => {
                write!(
                    f,
                    "comparison profile mismatch: requested {requested:?}, pinned as {stored:?}"
                )
            }
        }
    }
}

impl std::error::Error for NamespaceStackError {}

impl From<NameCandidateError> for NamespaceStackError {
    fn from(err: NameCandidateError) -> Self {
        Self::Name(err)
    }
}

/// Deterministic, immutable-by-default build manifest mapping normalized name
/// paths to exact `(LogicalObjectId, EnvelopeId)` targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedBuildManifest {
    namespace_id: LogicalGraphId,
    entries: BTreeMap<Vec<String>, PinnedBuildEntry>,
}

impl PinnedBuildManifest {
    /// Create an empty manifest scoped to `namespace_id`.
    #[must_use]
    pub const fn new(namespace_id: LogicalGraphId) -> Self {
        Self {
            namespace_id,
            entries: BTreeMap::new(),
        }
    }

    /// The logical namespace graph this manifest is scoped to.
    #[must_use]
    pub const fn namespace_id(&self) -> &LogicalGraphId {
        &self.namespace_id
    }

    /// Number of pinned entries in this manifest.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the manifest contains no pinned entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Pin a name path to an exact `(target, pinned_version)`.
    ///
    /// Re-inserting an identical pin for the same normalized key is idempotent;
    /// attempting to overwrite an existing key with a different target,
    /// version, or comparison profile returns
    /// [`NamespaceStackError::ConflictingPin`] (or
    /// [`NamespaceStackError::ProfileMismatch`]).
    pub fn insert(&mut self, entry: PinnedBuildEntry) -> Result<(), NamespaceStackError> {
        let key = entry.path.comparison_key();
        if let Some(existing) = self.entries.get(&key) {
            if existing.path.profile() != entry.path.profile() {
                return Err(NamespaceStackError::ProfileMismatch {
                    requested: entry.path.profile(),
                    stored: existing.path.profile(),
                });
            }
            if existing.target != entry.target || existing.pinned_version != entry.pinned_version {
                return Err(NamespaceStackError::ConflictingPin { key });
            }
            return Ok(());
        }
        self.entries.insert(key, entry);
        Ok(())
    }

    /// Pin directly from a verified [`OpenedNamespaceBinding`].
    ///
    /// Uses `binding.binding().pinned_version` when present, otherwise locks to
    /// the signed binding envelope ID itself (`binding.id()`).
    pub fn pin_binding(
        &mut self,
        binding: &OpenedNamespaceBinding,
    ) -> Result<(), NamespaceStackError> {
        let record = binding.binding();
        if record.namespace_id != self.namespace_id {
            return Err(NamespaceStackError::NamespaceMismatch {
                expected: self.namespace_id,
                found: record.namespace_id,
            });
        }
        let profile = match record.comparison {
            BindingComparison::Exact => ComparisonProfile::Exact,
            BindingComparison::NfkcCaseFold => ComparisonProfile::NfkcCaseFold,
        };
        let path = NamePath::new(record.path_components.clone(), profile)?;
        let pinned_version = record.pinned_version.unwrap_or_else(|| binding.id());
        self.insert(PinnedBuildEntry::new(path, record.target, pinned_version))
    }

    /// Look up a pinned entry matching `query`.
    pub fn get(&self, query: &NamePath) -> Result<Option<&PinnedBuildEntry>, NamespaceStackError> {
        let key = query.comparison_key();
        let Some(entry) = self.entries.get(&key) else {
            return Ok(None);
        };
        if entry.path.profile() != query.profile() {
            return Err(NamespaceStackError::ProfileMismatch {
                requested: query.profile(),
                stored: entry.path.profile(),
            });
        }
        Ok(Some(entry))
    }

    /// Iterate over all pinned entries in deterministic normalized-key order.
    pub fn iter(&self) -> impl Iterator<Item = &PinnedBuildEntry> {
        self.entries.values()
    }
}

/// Comparison between a resolved binding and the official publisher channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelUpdateStatus {
    /// No live, authorized official channel binding exists for this name.
    NoChannelBinding,
    /// The resolved target and version match the official channel.
    UpToDate,
    /// The official channel currently advertises a different target or version
    /// than the winning override or pinned build.
    UpdateAvailable(BindingPriorityMatch),
}

/// Result of resolving one name path against a [`NamespaceStack`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackResolution {
    /// Layer that supplied the winning result.
    pub source: StackSource,
    /// Authority label of the winning tier (or `"pinned-build"` for pins).
    pub authority: String,
    /// Logical target object selected by the winning source.
    pub target: LogicalObjectId,
    /// Exact pinned version/envelope ID when known (`PinnedBuild` always sets
    /// this; binding tiers carry `record.pinned_version`).
    pub pinned_version: Option<EnvelopeId>,
    /// All winning signed binding candidates in deterministic envelope-ID
    /// order. Empty when resolved solely from a [`PinnedBuildManifest`].
    /// Collisions inside the winning tier are preserved, never hidden.
    pub candidates: Vec<OpenedNamespaceBinding>,
    /// Comparison against the official publisher update channel.
    pub channel_update: ChannelUpdateStatus,
}

impl StackResolution {
    /// Whether the winning tier contained multiple colliding signed bindings.
    #[must_use]
    pub fn is_ambiguous(&self) -> bool {
        self.candidates.len() > 1
    }

    /// First candidate in deterministic envelope-ID order, when resolved from
    /// a binding tier.
    #[must_use]
    pub fn primary_candidate(&self) -> Option<&OpenedNamespaceBinding> {
        self.candidates.first()
    }
}

/// Summary of one pinned entry's status against the official publisher channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedChannelReport {
    /// The pinned entry being inspected.
    pub entry: PinnedBuildEntry,
    /// Status of the official publisher channel for that entry's path.
    pub channel_update: ChannelUpdateStatus,
}

/// Unison-style 3-tier namespace stack composed over verified
/// [`BindingUpstream`] records.
#[derive(Clone, Copy, Debug)]
pub struct NamespaceStack<'a> {
    /// Highest mutable priority: viewer's personal local overrides.
    pub local_override: Option<BindingUpstream<'a>>,
    /// Middle priority: hosted server's chosen implementation bindings.
    pub server_override: Option<BindingUpstream<'a>>,
    /// Base priority: official publisher's signed update channel.
    pub official_channel: BindingUpstream<'a>,
}

impl<'a> NamespaceStack<'a> {
    /// Construct a stack with explicit optional local and server override tiers.
    #[must_use]
    pub const fn new(
        local_override: Option<BindingUpstream<'a>>,
        server_override: Option<BindingUpstream<'a>>,
        official_channel: BindingUpstream<'a>,
    ) -> Self {
        Self {
            local_override,
            server_override,
            official_channel,
        }
    }

    /// Construct a minimal stack backed only by the official publisher channel.
    #[must_use]
    pub const fn official_only(official_channel: BindingUpstream<'a>) -> Self {
        Self::new(None, None, official_channel)
    }

    /// Resolve `query` deterministically at caller-supplied logical time `now`.
    ///
    /// Resolution order:
    /// - [`PinPolicy::StrictPin`]: `PinnedBuild` -> `LocalOverride` ->
    ///   `ServerOverride` -> `OfficialChannel`.
    /// - [`PinPolicy::LocalOverrideWins`]: `LocalOverride` -> `PinnedBuild` ->
    ///   `ServerOverride` -> `OfficialChannel`.
    /// - [`PinPolicy::IgnorePins`]: `LocalOverride` -> `ServerOverride` ->
    ///   `OfficialChannel`.
    ///
    /// Returns `Ok(None)` when no pin and no live, authorized tier matches.
    pub fn resolve(
        &self,
        namespace_id: &LogicalGraphId,
        query: &NamePath,
        now: u64,
        pinned_build: Option<&PinnedBuildManifest>,
        pin_policy: PinPolicy,
    ) -> Result<Option<StackResolution>, NamespaceStackError> {
        let pin = match (pinned_build, pin_policy) {
            (Some(manifest), PinPolicy::StrictPin | PinPolicy::LocalOverrideWins)
                if manifest.namespace_id() == namespace_id =>
            {
                manifest.get(query)?
            }
            (Some(manifest), PinPolicy::StrictPin | PinPolicy::LocalOverrideWins) => {
                return Err(NamespaceStackError::NamespaceMismatch {
                    expected: *namespace_id,
                    found: *manifest.namespace_id(),
                });
            }
            _ => None,
        };

        let official_match =
            resolve_priority_bindings(namespace_id, query, now, &[self.official_channel])?;

        if pin_policy == PinPolicy::StrictPin
            && let Some(entry) = pin
        {
            return Ok(Some(resolve_from_pin(entry, official_match)));
        }

        if let Some(local) = self.local_override
            && let Some(matched) = resolve_priority_bindings(namespace_id, query, now, &[local])?
        {
            return Ok(Some(resolve_from_tier(
                StackTier::LocalOverride,
                matched,
                official_match,
            )));
        }

        if pin_policy == PinPolicy::LocalOverrideWins
            && let Some(entry) = pin
        {
            return Ok(Some(resolve_from_pin(entry, official_match)));
        }

        if let Some(server) = self.server_override
            && let Some(matched) = resolve_priority_bindings(namespace_id, query, now, &[server])?
        {
            return Ok(Some(resolve_from_tier(
                StackTier::ServerOverride,
                matched,
                official_match,
            )));
        }

        Ok(official_match.map(|matched| {
            let first = matched.candidates.first();
            let target =
                first.map_or_else(|| LogicalObjectId::new([0; 32]), |b| b.binding().target);
            let pinned_version = first.and_then(|b| b.binding().pinned_version);
            StackResolution {
                source: StackSource::Tier(StackTier::OfficialChannel),
                authority: matched.authority,
                target,
                pinned_version,
                candidates: matched.candidates,
                channel_update: ChannelUpdateStatus::UpToDate,
            }
        }))
    }

    /// Inspect every pinned entry in `manifest` against the official publisher
    /// channel without modifying any pin or override tier.
    pub fn inspect_channel_updates(
        &self,
        manifest: &PinnedBuildManifest,
        now: u64,
    ) -> Result<Vec<PinnedChannelReport>, NamespaceStackError> {
        let mut reports = Vec::with_capacity(manifest.len());
        for entry in manifest.iter() {
            let official_match = resolve_priority_bindings(
                manifest.namespace_id(),
                &entry.path,
                now,
                &[self.official_channel],
            )?;
            let channel_update =
                classify_channel_update(entry.target, Some(entry.pinned_version), official_match);
            reports.push(PinnedChannelReport {
                entry: entry.clone(),
                channel_update,
            });
        }
        Ok(reports)
    }

    /// Convenience helper constructing an empty publisher allowlist when callers
    /// need an inert override tier.
    #[must_use]
    pub const fn empty_allowlist() -> BTreeSet<[u8; 32]> {
        BTreeSet::new()
    }
}

fn resolve_from_pin(
    entry: &PinnedBuildEntry,
    official_match: Option<BindingPriorityMatch>,
) -> StackResolution {
    let channel_update =
        classify_channel_update(entry.target, Some(entry.pinned_version), official_match);
    StackResolution {
        source: StackSource::PinnedBuild,
        authority: StackSource::PinnedBuild.as_str().to_owned(),
        target: entry.target,
        pinned_version: Some(entry.pinned_version),
        candidates: Vec::new(),
        channel_update,
    }
}

fn resolve_from_tier(
    tier: StackTier,
    matched: BindingPriorityMatch,
    official_match: Option<BindingPriorityMatch>,
) -> StackResolution {
    let first = matched.candidates.first();
    let target = first.map_or_else(|| LogicalObjectId::new([0; 32]), |b| b.binding().target);
    let pinned_version = first.and_then(|b| b.binding().pinned_version);
    let channel_update = classify_channel_update(target, pinned_version, official_match);
    StackResolution {
        source: StackSource::Tier(tier),
        authority: matched.authority,
        target,
        pinned_version,
        candidates: matched.candidates,
        channel_update,
    }
}

fn classify_channel_update(
    resolved_target: LogicalObjectId,
    resolved_pin: Option<EnvelopeId>,
    official_match: Option<BindingPriorityMatch>,
) -> ChannelUpdateStatus {
    let Some(official) = official_match else {
        return ChannelUpdateStatus::NoChannelBinding;
    };
    let matches_resolved = official.candidates.len() == 1
        && official.candidates.first().is_some_and(|candidate| {
            let record = candidate.binding();
            if record.target != resolved_target {
                return false;
            }
            match resolved_pin {
                Some(pin) => candidate.id() == pin || record.pinned_version == Some(pin),
                None => true,
            }
        });
    if matches_resolved {
        ChannelUpdateStatus::UpToDate
    } else {
        ChannelUpdateStatus::UpdateAvailable(official)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::graph::namespace_binding::{BindingMode, NamespaceBinding};

    const NOW: u64 = 1_000;
    const NS: LogicalGraphId = LogicalGraphId::new([0x11; 32]);
    const OTHER_NS: LogicalGraphId = LogicalGraphId::new([0x99; 32]);
    const QUOTE_PATH: &[&str] = &["apps", "quote-of-the-day"];

    const OFFICIAL_SEED: u8 = 1;
    const SERVER_SEED: u8 = 2;
    const LOCAL_SEED: u8 = 3;
    const ROGUE_SEED: u8 = 4;

    const V1_TARGET: LogicalObjectId = LogicalObjectId::new([0xA1; 32]);
    const V2_TARGET: LogicalObjectId = LogicalObjectId::new([0xA2; 32]);
    const SERVER_TARGET: LogicalObjectId = LogicalObjectId::new([0xB1; 32]);
    const LOCAL_TARGET: LogicalObjectId = LogicalObjectId::new([0xC1; 32]);

    fn signer_bytes(seed: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()
    }

    fn allow(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
        seeds.iter().map(|&seed| signer_bytes(seed)).collect()
    }

    fn qotd_path(profile: ComparisonProfile) -> NamePath {
        NamePath::new(QUOTE_PATH.iter().copied(), profile).unwrap()
    }

    fn sign_binding(
        seed: u8,
        namespace_id: LogicalGraphId,
        path: &[&str],
        comparison: BindingComparison,
        target: LogicalObjectId,
        mode: BindingMode,
        pinned_version: Option<EnvelopeId>,
        expires_at: u64,
    ) -> OpenedNamespaceBinding {
        let key = SigningKey::from_bytes(&[seed; 32]);
        NamespaceBinding::new(
            namespace_id,
            path.iter().map(|part| (*part).to_owned()).collect(),
            comparison,
            target,
            mode,
            pinned_version,
            expires_at,
            None,
        )
        .unwrap()
        .sign(&format!("signer-{seed}"), &key)
        .unwrap()
    }

    /// Oracle: golden `"quote-of-the-day"` official publisher update resolves
    /// to the latest live channel binding and reports `UpToDate`.
    #[test]
    fn oracle_quote_of_the_day_official_channel_update() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);

        let v1 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let v1_bindings = [v1];
        let stack_v1 = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &v1_bindings,
            authorized_publishers: &official_allow,
        });
        let r1 = stack_v1
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert_eq!(r1.source, StackSource::Tier(StackTier::OfficialChannel));
        assert_eq!(r1.authority, "official-channel");
        assert_eq!(r1.target, V1_TARGET);
        assert_eq!(r1.channel_update, ChannelUpdateStatus::UpToDate);
        assert!(!r1.is_ambiguous());

        let v2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 200,
        );
        let v2_bindings = [v2];
        let stack_v2 = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &v2_bindings,
            authorized_publishers: &official_allow,
        });
        let r2 = stack_v2
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert_eq!(r2.source, StackSource::Tier(StackTier::OfficialChannel));
        assert_eq!(r2.target, V2_TARGET);
        assert_eq!(r2.channel_update, ChannelUpdateStatus::UpToDate);
    }

    /// Oracle: server override outranks the official publisher channel for
    /// `"quote-of-the-day"` and exposes the official channel binding as
    /// `UpdateAvailable`.
    #[test]
    #[expect(clippy::panic)]
    fn oracle_quote_of_the_day_server_override_beats_official() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let server_allow = allow(&[SERVER_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);

        let official_v2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let server_impl = sign_binding(
            SERVER_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            SERVER_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );

        let server_bindings = [server_impl];
        let stack = NamespaceStack::new(
            None,
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &server_bindings,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: std::slice::from_ref(&official_v2),
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.source,
            StackSource::Tier(StackTier::ServerOverride)
        );
        assert_eq!(resolved.authority, "hosted-server");
        assert_eq!(resolved.target, SERVER_TARGET);
        match resolved.channel_update {
            ChannelUpdateStatus::UpdateAvailable(official) => {
                assert_eq!(official.authority, "official-channel");
                assert_eq!(official.candidates, vec![official_v2]);
            }
            other => panic!("expected UpdateAvailable, got {other:?}"),
        }
    }

    /// Oracle: local user override outranks both server override and official
    /// publisher channel for `"quote-of-the-day"`.
    #[test]
    fn oracle_quote_of_the_day_local_override_beats_server_and_official() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let server_allow = allow(&[SERVER_SEED]);
        let local_allow = allow(&[LOCAL_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);

        let official_v2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let server_impl = sign_binding(
            SERVER_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            SERVER_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let local_impl = sign_binding(
            LOCAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            LOCAL_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );

        let local_bindings = [local_impl];
        let server_bindings = [server_impl];
        let official_bindings = [official_v2];
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "viewer-local",
                bindings: &local_bindings,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &server_bindings,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_bindings,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert_eq!(resolved.source, StackSource::Tier(StackTier::LocalOverride));
        assert_eq!(resolved.authority, "viewer-local");
        assert_eq!(resolved.target, LOCAL_TARGET);
        assert_eq!(resolved.primary_candidate(), Some(&local_bindings[0]));
    }

    /// Oracle: Unison-style pinned-hash build stays immutable at `v1` even when
    /// the official channel updates to `v2`, the server overrides to
    /// `SERVER_TARGET`, and the viewer has a local override; channel updates
    /// remain inspectable without changing the resolved build.
    #[test]
    fn oracle_quote_of_the_day_pinned_build_immutable_across_channel_updates() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let server_allow = allow(&[SERVER_SEED]);
        let local_allow = allow(&[LOCAL_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);

        let official_v1 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 50,
        );
        let mut manifest = PinnedBuildManifest::new(NS);
        manifest.pin_binding(&official_v1).unwrap();

        let official_v2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 500,
        );
        let server_impl = sign_binding(
            SERVER_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            SERVER_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 500,
        );
        let local_impl = sign_binding(
            LOCAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            LOCAL_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 500,
        );

        let local_bindings = [local_impl];
        let server_bindings = [server_impl];
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "viewer-local",
                bindings: &local_bindings,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &server_bindings,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: std::slice::from_ref(&official_v2),
                authorized_publishers: &official_allow,
            },
        );

        // Even past v1's original lease expiry, the pinned build resolves immutably.
        let strict = stack
            .resolve(
                &NS,
                &query,
                NOW + 100,
                Some(&manifest),
                PinPolicy::StrictPin,
            )
            .unwrap()
            .unwrap();
        assert_eq!(strict.source, StackSource::PinnedBuild);
        assert_eq!(strict.target, V1_TARGET);
        assert_eq!(strict.pinned_version, Some(official_v1.id()));
        assert!(strict.candidates.is_empty());
        assert!(matches!(
            strict.channel_update,
            ChannelUpdateStatus::UpdateAvailable(_)
        ));

        // Explicit opt-in inspection reports the newer channel version without mutating the pin.
        let reports = stack.inspect_channel_updates(&manifest, NOW + 100).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].entry.target, V1_TARGET);
        assert_eq!(reports[0].entry.pinned_version, official_v1.id());
        assert!(matches!(
            reports[0].channel_update,
            ChannelUpdateStatus::UpdateAvailable(ref m) if m.candidates == vec![official_v2.clone()]
        ));

        // Under LocalOverrideWins, the viewer's explicit override wins over the pin.
        let override_wins = stack
            .resolve(
                &NS,
                &query,
                NOW + 100,
                Some(&manifest),
                PinPolicy::LocalOverrideWins,
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            override_wins.source,
            StackSource::Tier(StackTier::LocalOverride)
        );
        assert_eq!(override_wins.target, LOCAL_TARGET);

        // Server override still CANNOT displace a pin under LocalOverrideWins.
        let no_local_stack =
            NamespaceStack::new(None, stack.server_override, stack.official_channel);
        let pin_beats_server = no_local_stack
            .resolve(
                &NS,
                &query,
                NOW + 100,
                Some(&manifest),
                PinPolicy::LocalOverrideWins,
            )
            .unwrap()
            .unwrap();
        assert_eq!(pin_beats_server.source, StackSource::PinnedBuild);
        assert_eq!(pin_beats_server.target, V1_TARGET);

        // Under IgnorePins, callers can test the live mutable stack directly.
        let unpinned = no_local_stack
            .resolve(
                &NS,
                &query,
                NOW + 100,
                Some(&manifest),
                PinPolicy::IgnorePins,
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            unpinned.source,
            StackSource::Tier(StackTier::ServerOverride)
        );
        assert_eq!(unpinned.target, SERVER_TARGET);
    }

    /// Oracle: expired local lease and unauthorized server publisher are skipped
    /// cleanly in tier fallback order down to the official channel.
    #[test]
    fn oracle_fallback_order_skips_expired_and_unauthorized_tiers() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let server_allow = allow(&[SERVER_SEED]);
        let local_allow = allow(&[LOCAL_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);

        let expired_local = sign_binding(
            LOCAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            LOCAL_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW, // expired when now == expires_at
        );
        let rogue_server = sign_binding(
            ROGUE_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            SERVER_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 500,
        );
        let official_v1 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 500,
        );

        let expired_local_bindings = [expired_local];
        let rogue_server_bindings = [rogue_server];
        let official_bindings = [official_v1];
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "viewer-local",
                bindings: &expired_local_bindings,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &rogue_server_bindings,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_bindings,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.source,
            StackSource::Tier(StackTier::OfficialChannel)
        );
        assert_eq!(resolved.target, V1_TARGET);
    }

    /// Oracle: missing names return `Ok(None)`; mismatched namespaces,
    /// conflicting build pins, and profile mismatches fail closed.
    #[test]
    fn oracle_missing_and_invalid_handling() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let empty = NamespaceStack::empty_allowlist();
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "viewer-local",
                bindings: &[],
                authorized_publishers: &empty,
            }),
            None,
            BindingUpstream {
                authority: "official-channel",
                bindings: &[],
                authorized_publishers: &official_allow,
            },
        );
        let exact_query = qotd_path(ComparisonProfile::Exact);
        assert_eq!(
            stack
                .resolve(&NS, &exact_query, NOW, None, PinPolicy::StrictPin)
                .unwrap(),
            None
        );

        // Wrong namespace on manifest fails closed.
        let other_manifest = PinnedBuildManifest::new(OTHER_NS);
        assert!(matches!(
            stack.resolve(
                &NS,
                &exact_query,
                NOW,
                Some(&other_manifest),
                PinPolicy::StrictPin
            ),
            Err(NamespaceStackError::NamespaceMismatch { .. })
        ));

        // Conflicting pin for the same normalized key fails closed.
        let v1 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let v2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let mut manifest = PinnedBuildManifest::new(NS);
        manifest.pin_binding(&v1).unwrap();
        // Idempotent re-pin succeeds.
        manifest.pin_binding(&v1).unwrap();
        assert!(matches!(
            manifest.pin_binding(&v2),
            Err(NamespaceStackError::ConflictingPin { .. })
        ));

        // Wrong namespace binding cannot be pinned into manifest.
        let wrong_ns = sign_binding(
            OFFICIAL_SEED,
            OTHER_NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        assert!(matches!(
            manifest.pin_binding(&wrong_ns),
            Err(NamespaceStackError::NamespaceMismatch { .. })
        ));

        // Comparison profile mismatch fails closed instead of matching loosely.
        let fold_query = qotd_path(ComparisonProfile::NfkcCaseFold);
        assert!(matches!(
            stack.resolve(&NS, &fold_query, NOW, Some(&manifest), PinPolicy::StrictPin),
            Err(NamespaceStackError::ProfileMismatch { .. })
        ));
    }

    /// Oracle: collisions inside the winning tier remain visible and sorted
    /// deterministically by envelope content digest.
    #[test]
    fn oracle_collisions_preserved_never_silently_dropped() {
        let official_allow = allow(&[OFFICIAL_SEED]);
        let query = qotd_path(ComparisonProfile::Exact);
        let c1 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V1_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let c2 = sign_binding(
            OFFICIAL_SEED,
            NS,
            QUOTE_PATH,
            BindingComparison::Exact,
            V2_TARGET,
            BindingMode::FollowCurrent,
            None,
            NOW + 100,
        );
        let collision_bindings = [c1.clone(), c2.clone()];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &collision_bindings,
            authorized_publishers: &official_allow,
        });
        let resolved = stack
            .resolve(&NS, &query, NOW, None, PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        assert!(resolved.is_ambiguous());
        assert_eq!(resolved.candidates.len(), 2);
        let mut expected_ids = vec![
            c1.id().content_id().digest().to_vec(),
            c2.id().content_id().digest().to_vec(),
        ];
        expected_ids.sort();
        let actual_ids = resolved
            .candidates
            .iter()
            .map(|c| c.id().content_id().digest().to_vec())
            .collect::<Vec<_>>();
        assert_eq!(actual_ids, expected_ids);
    }
}

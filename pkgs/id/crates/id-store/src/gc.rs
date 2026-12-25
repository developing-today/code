//! Resumable generation-conditional large-object collector.
//!
//! Slice C9137-02, issue #10170; design part C §"#9137 GC (S2.14–S2.15,
//! S2.19)". It is built on the authoritative generation fence of
//! [`crate::reference_generation`] (slice C9137-01, #10156).
//!
//! A collection is a [`CollectionManifest`]: the candidates chosen at
//! plan time, each with the generation it was planned against, ordered
//! largest first, and each candidate's progress. The manifest is the
//! whole collection state, so a collection interrupted at any point
//! (between pages, between the fence and the delete, or between the
//! authority's delete record and the physical delete) resumes from a
//! saved copy and finishes without repeating or skipping a step.
//!
//! Each candidate moves through three steps, in order:
//!
//! 1. **Fence.** The collector asks the authority to fence the
//!    candidate's current generation `Live(g) → Tombstoned(g)`, but
//!    only if the current generation is still the one planned. A
//!    reference, intent or valid lease that appeared since planning
//!    makes the fence refuse, and the candidate is kept.
//! 2. **Grace.** Nothing happens until the fence's grace has run out.
//! 3. **Delete.** The collector has the authority record the delete
//!    of the captured key under the captured fence, then issues an
//!    ordinary physical delete of exactly that key. No conditional
//!    delete is assumed: a delayed or repeated delete of `g`'s key
//!    addresses `g`'s bytes only, so a resurrected `g+1` stays intact.
//!
//! Without both proofs the authority reports deletion disabled, and
//! the collector plans in [`CollectorMode::NoDelete`]: it reports what
//! it would reclaim and touches nothing, not even the fence, since a
//! fence that can never be followed by a delete would only make the
//! content unreferenceable.
//!
//! Chunks are separate contents with their own canonical IDs, so a
//! file's chunks are planned, fenced and reclaimed independently,
//! without changing the whole file's canonical identity. Candidates
//! collected under an audited server-admin override are counted apart
//! from ordinary unreferenced collection. Each [`CollectionManifest::step`]
//! runs under a [`Budget`] of objects acted on and bytes reclaimed.

use std::collections::BTreeMap;

use crate::reference_generation::{
    CanonicalId, Generation, GenerationAuthority, GenerationError, GenerationFence,
    GenerationPhase, PhysicalKey,
};

/// The schema every persisted manifest carries.
pub const MANIFEST_SCHEMA: &str = "id/gc-manifest/v1";

/// Why a candidate may be collected. The two bases are reported apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CollectionBasis {
    /// Ordinary collection: the content is unreferenced.
    Unreferenced,
    /// The explicit, audited server-admin override (design part A §9).
    AdminOverride,
}

impl CollectionBasis {
    /// Stable metric/log label for this collection basis.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unreferenced => "unreferenced",
            Self::AdminOverride => "admin_override",
        }
    }
}

/// One object the caller proposes for collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// The content (a whole file or one chunk).
    pub content: CanonicalId,
    /// The bytes its current generation occupies.
    pub bytes: u64,
    /// Why it may be collected.
    pub basis: CollectionBasis,
}

/// Whether the collection may delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectorMode {
    /// Fence, wait out grace, then delete the captured key.
    Delete,
    /// The fence or key non-reuse is unproven: report only.
    NoDelete,
}

impl CollectorMode {
    /// Stable metric/log label for this collector mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Delete => "delete",
            Self::NoDelete => "no_delete",
        }
    }

    /// Whether this mode permits fencing and deleting physical objects.
    #[must_use]
    pub const fn allows_delete(self) -> bool {
        matches!(self, Self::Delete)
    }
}

/// Why a candidate was kept rather than reclaimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeepReason {
    /// A reference to its current generation exists.
    Referenced,
    /// A writer's reference intent is open.
    IntentPending,
    /// A valid lease holds it.
    Leased,
    /// Its generation is no longer the one planned, or no longer live.
    GenerationMoved,
    /// The authority does not know it.
    Unknown,
    /// The authority refused the delete under the captured fence.
    DeleteRefused,
}

impl KeepReason {
    /// Stable metric/log label for why a candidate was kept.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Referenced => "referenced",
            Self::IntentPending => "intent_pending",
            Self::Leased => "leased",
            Self::GenerationMoved => "generation_moved",
            Self::Unknown => "unknown",
            Self::DeleteRefused => "delete_refused",
        }
    }
}

/// A candidate's progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateState {
    /// Planned; not yet fenced.
    Pending,
    /// Fenced; the delete waits for grace, or was interrupted.
    Fenced(GenerationFence),
    /// The captured key was deleted. Terminal.
    Reclaimed(PhysicalKey),
    /// Kept. Terminal for this collection.
    Kept(KeepReason),
}

impl CandidateState {
    /// Whether this collection is done with the candidate.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Reclaimed(_) | Self::Kept(_))
    }

    /// Whether this candidate is still waiting to be fenced.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }

    /// Whether this candidate is fenced and awaiting grace or delete.
    #[must_use]
    pub const fn is_fenced(&self) -> bool {
        matches!(self, Self::Fenced(_))
    }

    /// Whether this candidate's physical key has been reclaimed.
    #[must_use]
    pub const fn is_reclaimed(&self) -> bool {
        matches!(self, Self::Reclaimed(_))
    }

    /// Whether this candidate was kept rather than reclaimed.
    #[must_use]
    pub const fn is_kept(&self) -> bool {
        matches!(self, Self::Kept(_))
    }

    /// Stable metric/log label for this candidate state.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Fenced(_) => "fenced",
            Self::Reclaimed(_) => "reclaimed",
            Self::Kept(_) => "kept",
        }
    }
}

/// One planned candidate and its progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestEntry {
    /// The candidate.
    pub candidate: Candidate,
    /// The generation it was planned against.
    pub planned_generation: Generation,
    /// Its progress.
    pub state: CandidateState,
}

/// A physical object store addressed by exact generation-qualified
/// key. Deleting an absent key succeeds, as an ordinary
/// `DeleteObject` does.
pub trait ObjectStore {
    /// Deletes exactly `key`.
    ///
    /// # Errors
    ///
    /// [`StoreFault`] when the store cannot be reached; the delete may
    /// be retried.
    fn delete(&mut self, key: &PhysicalKey) -> Result<(), StoreFault>;
}

/// A physical store failure. Every failure is retryable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreFault {
    /// The store could not be reached.
    Unavailable,
}

/// An in-memory [`ObjectStore`] for tests, with injectable failures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryObjectStore {
    objects: BTreeMap<PhysicalKey, u64>,
    failing_deletes: usize,
    deletes_issued: Vec<PhysicalKey>,
}

impl MemoryObjectStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores `bytes` bytes under `key`.
    pub fn put(&mut self, key: PhysicalKey, bytes: u64) {
        self.objects.insert(key, bytes);
    }

    /// Whether `key` holds bytes.
    #[must_use]
    pub fn contains(&self, key: &PhysicalKey) -> bool {
        self.objects.contains_key(key)
    }

    /// The bytes stored in total.
    #[must_use]
    pub fn stored_bytes(&self) -> u64 {
        self.objects.values().sum()
    }

    /// Makes the next `count` deletes fail.
    pub const fn fail_next_deletes(&mut self, count: usize) {
        self.failing_deletes = count;
    }

    /// Every delete that reached the store, in order.
    #[must_use]
    pub fn deletes_issued(&self) -> &[PhysicalKey] {
        &self.deletes_issued
    }
}

impl ObjectStore for MemoryObjectStore {
    fn delete(&mut self, key: &PhysicalKey) -> Result<(), StoreFault> {
        if self.failing_deletes > 0 {
            self.failing_deletes -= 1;
            return Err(StoreFault::Unavailable);
        }
        self.deletes_issued.push(*key);
        self.objects.remove(key);
        Ok(())
    }
}

/// What one step may do: act on at most `objects` candidates (a fence
/// or a delete each) and reclaim at most `bytes`, the first delete of
/// a step excepted so that a single large object always progresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Candidates acted on.
    pub objects: usize,
    /// Bytes reclaimed.
    pub bytes: u64,
}

/// What one step did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepReport {
    /// Candidates fenced.
    pub fenced: usize,
    /// Candidates reclaimed under each basis.
    pub reclaimed: BTreeMap<CollectionBasis, usize>,
    /// Bytes reclaimed under each basis.
    pub reclaimed_bytes: BTreeMap<CollectionBasis, u64>,
    /// Candidates kept, by reason.
    pub kept: BTreeMap<KeepReason, usize>,
    /// Fenced candidates still inside their grace.
    pub waiting_grace: usize,
    /// Deletes the store refused; each is retried on a later step.
    pub retry: usize,
    /// In no-delete mode, the bytes a delete-mode collection would
    /// try to reclaim. Zero in delete mode.
    pub would_reclaim_bytes: u64,
    /// Whether the step stopped on its budget.
    pub budget_exhausted: bool,
}

impl StepReport {
    /// Total candidates reclaimed across all collection bases in this step.
    #[must_use]
    pub fn total_reclaimed(&self) -> usize {
        self.reclaimed.values().copied().sum()
    }

    /// Total bytes reclaimed across all collection bases in this step.
    #[must_use]
    pub fn total_reclaimed_bytes(&self) -> u64 {
        self.reclaimed_bytes
            .values()
            .copied()
            .fold(0_u64, u64::saturating_add)
    }

    /// Total candidates kept across all keep reasons in this step.
    #[must_use]
    pub fn total_kept(&self) -> usize {
        self.kept.values().copied().sum()
    }

    /// Whether any store delete failed and was queued for retry in this step.
    #[must_use]
    pub const fn had_retries(&self) -> bool {
        self.retry > 0
    }
}

/// One collection: its mode, grace and planned candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionManifest {
    /// Always [`MANIFEST_SCHEMA`].
    pub schema: &'static str,
    /// Whether the collection may delete.
    pub mode: CollectorMode,
    /// Ticks a fence must age before its key may be deleted.
    pub grace_ticks: u64,
    /// The candidates, largest first, then by content ID.
    pub entries: Vec<ManifestEntry>,
}

/// Whether a planned candidate's generation still holds.
fn generation_holds(
    authority: &GenerationAuthority,
    content: &CanonicalId,
    planned: Generation,
) -> bool {
    authority.current_generation(content) == Ok(planned)
        && authority.phase(content, planned) == Ok(Some(GenerationPhase::Live))
}

const fn keep_reason(error: &GenerationError) -> KeepReason {
    match error {
        GenerationError::StillReferenced(_) => KeepReason::Referenced,
        GenerationError::IntentsPending(_) => KeepReason::IntentPending,
        GenerationError::LeasesActive(_) => KeepReason::Leased,
        GenerationError::UnknownContent(_) | GenerationError::CanonicalMismatch(_) => {
            KeepReason::Unknown
        }
        _ => KeepReason::GenerationMoved,
    }
}

impl CollectionManifest {
    /// Plans a collection of `candidates` against the authority's
    /// current generations. Candidates the authority does not know, or
    /// whose current generation is not live, are kept from the start.
    /// A content proposed twice is planned once, at its larger size.
    /// The mode is [`CollectorMode::Delete`] only when the authority
    /// has deletion enabled.
    #[must_use]
    pub fn plan(
        authority: &GenerationAuthority,
        candidates: &[Candidate],
        grace_ticks: u64,
    ) -> Self {
        let mut by_content: BTreeMap<CanonicalId, Candidate> = BTreeMap::new();
        for candidate in candidates {
            by_content
                .entry(candidate.content)
                .and_modify(|kept| {
                    if candidate.bytes > kept.bytes {
                        *kept = *candidate;
                    }
                })
                .or_insert(*candidate);
        }
        let mut entries: Vec<ManifestEntry> = by_content
            .into_values()
            .map(|candidate| {
                let (planned_generation, state) =
                    match authority.current_generation(&candidate.content) {
                        Ok(generation)
                            if generation_holds(authority, &candidate.content, generation) =>
                        {
                            (generation, CandidateState::Pending)
                        }
                        Ok(generation) => (
                            generation,
                            CandidateState::Kept(KeepReason::GenerationMoved),
                        ),
                        Err(error) => (0, CandidateState::Kept(keep_reason(&error))),
                    };
                ManifestEntry {
                    candidate,
                    planned_generation,
                    state,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            b.candidate
                .bytes
                .cmp(&a.candidate.bytes)
                .then_with(|| a.candidate.content.cmp(&b.candidate.content))
        });
        let mode = if authority.deletion_enabled() {
            CollectorMode::Delete
        } else {
            CollectorMode::NoDelete
        };
        Self {
            schema: MANIFEST_SCHEMA,
            mode,
            grace_ticks,
            entries,
        }
    }

    /// Whether every candidate is reclaimed or kept.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.entries.iter().all(|entry| entry.state.is_terminal())
    }

    /// Number of candidates still in [`CandidateState::Pending`].
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state.is_pending())
            .count()
    }

    /// Number of candidates currently in [`CandidateState::Fenced`].
    #[must_use]
    pub fn fenced_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state.is_fenced())
            .count()
    }

    /// Number of candidates reclaimed in this manifest.
    #[must_use]
    pub fn reclaimed_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state.is_reclaimed())
            .count()
    }

    /// Number of candidates kept in this manifest.
    #[must_use]
    pub fn kept_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.state.is_kept())
            .count()
    }

    /// Total bytes across candidates still in [`CandidateState::Pending`].
    #[must_use]
    pub fn pending_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter(|entry| entry.state.is_pending())
            .map(|entry| entry.candidate.bytes)
            .fold(0_u64, u64::saturating_add)
    }

    /// Total planned bytes across all candidates in this manifest.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| entry.candidate.bytes)
            .fold(0_u64, u64::saturating_add)
    }

    /// Runs one bounded step at `now_tick`, largest candidates first:
    /// fences pending candidates whose planned generation still holds
    /// and deletes the captured key of every fenced candidate whose
    /// grace has run out. Run it again, on this manifest or on a saved
    /// copy, to continue.
    pub fn step(
        &mut self,
        authority: &mut GenerationAuthority,
        store: &mut impl ObjectStore,
        now_tick: u64,
        budget: Budget,
    ) -> StepReport {
        let mut report = StepReport::default();
        if self.mode == CollectorMode::NoDelete {
            report.would_reclaim_bytes = self
                .entries
                .iter()
                .filter(|entry| entry.state == CandidateState::Pending)
                .map(|entry| entry.candidate.bytes)
                .sum();
            return report;
        }
        let grace_ticks = self.grace_ticks;
        let mut acted = 0;
        let mut bytes = 0_u64;
        for entry in &mut self.entries {
            if entry.state.is_terminal() {
                continue;
            }
            let over_bytes =
                acted > 0 && bytes.saturating_add(entry.candidate.bytes) > budget.bytes;
            if acted >= budget.objects || over_bytes {
                report.budget_exhausted = true;
                break;
            }
            match entry.state {
                CandidateState::Pending => {
                    acted += 1;
                    Self::fence(entry, authority, now_tick, &mut report);
                }
                CandidateState::Fenced(fence) => {
                    if now_tick < fence.fenced_at_tick.saturating_add(grace_ticks) {
                        report.waiting_grace += 1;
                        continue;
                    }
                    acted += 1;
                    if Self::delete(
                        entry,
                        fence,
                        authority,
                        store,
                        now_tick,
                        grace_ticks,
                        &mut report,
                    ) {
                        bytes = bytes.saturating_add(entry.candidate.bytes);
                    }
                }
                CandidateState::Reclaimed(_) | CandidateState::Kept(_) => {}
            }
        }
        report
    }

    fn fence(
        entry: &mut ManifestEntry,
        authority: &mut GenerationAuthority,
        now_tick: u64,
        report: &mut StepReport,
    ) {
        let content = entry.candidate.content;
        if !generation_holds(authority, &content, entry.planned_generation) {
            entry.state = CandidateState::Kept(KeepReason::GenerationMoved);
            *report.kept.entry(KeepReason::GenerationMoved).or_default() += 1;
            return;
        }
        match authority.fence_tombstone(&content, now_tick) {
            Ok(fence) => {
                entry.state = CandidateState::Fenced(fence);
                report.fenced += 1;
            }
            Err(error) => {
                let reason = keep_reason(&error);
                entry.state = CandidateState::Kept(reason);
                *report.kept.entry(reason).or_default() += 1;
            }
        }
    }

    /// Records and issues the delete of a fenced candidate's captured
    /// key. Returns whether the candidate was reclaimed.
    fn delete(
        entry: &mut ManifestEntry,
        fence: GenerationFence,
        authority: &mut GenerationAuthority,
        store: &mut impl ObjectStore,
        now_tick: u64,
        grace_ticks: u64,
        report: &mut StepReport,
    ) -> bool {
        // A collection interrupted after the authority recorded the
        // delete resumes with the physical delete alone.
        let recorded =
            authority.phase(&fence.content, fence.generation) == Ok(Some(GenerationPhase::Deleted));
        if !recorded
            && let Err(error) = authority.delete_object(&fence.key, &fence, now_tick, grace_ticks)
        {
            if error == GenerationError::DeletionDisabled {
                report.retry += 1;
                return false;
            }
            entry.state = CandidateState::Kept(KeepReason::DeleteRefused);
            *report.kept.entry(KeepReason::DeleteRefused).or_default() += 1;
            return false;
        }
        if store.delete(&fence.key).is_err() {
            report.retry += 1;
            return false;
        }
        entry.state = CandidateState::Reclaimed(fence.key);
        let basis = entry.candidate.basis;
        *report.reclaimed.entry(basis).or_default() += 1;
        *report.reclaimed_bytes.entry(basis).or_default() += entry.candidate.bytes;
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn basis_mode_and_keep_reason_labels_are_stable() {
        assert_eq!(CollectionBasis::Unreferenced.as_str(), "unreferenced");
        assert_eq!(CollectionBasis::AdminOverride.as_str(), "admin_override");

        assert_eq!(CollectorMode::Delete.as_str(), "delete");
        assert!(CollectorMode::Delete.allows_delete());
        assert_eq!(CollectorMode::NoDelete.as_str(), "no_delete");
        assert!(!CollectorMode::NoDelete.allows_delete());

        assert_eq!(KeepReason::Referenced.as_str(), "referenced");
        assert_eq!(KeepReason::IntentPending.as_str(), "intent_pending");
        assert_eq!(KeepReason::Leased.as_str(), "leased");
        assert_eq!(KeepReason::GenerationMoved.as_str(), "generation_moved");
        assert_eq!(KeepReason::Unknown.as_str(), "unknown");
        assert_eq!(KeepReason::DeleteRefused.as_str(), "delete_refused");
    }

    #[test]
    fn candidate_state_predicates_and_step_report_totals() {
        let pending = CandidateState::Pending;
        assert!(pending.is_pending());
        assert!(!pending.is_terminal());
        assert_eq!(pending.as_str(), "pending");

        let kept = CandidateState::Kept(KeepReason::Leased);
        assert!(kept.is_kept());
        assert!(kept.is_terminal());
        assert_eq!(kept.as_str(), "kept");

        let mut report = StepReport::default();
        assert_eq!(report.total_reclaimed(), 0);
        assert_eq!(report.total_reclaimed_bytes(), 0);
        assert_eq!(report.total_kept(), 0);
        assert!(!report.had_retries());

        report.reclaimed.insert(CollectionBasis::Unreferenced, 2);
        report.reclaimed.insert(CollectionBasis::AdminOverride, 1);
        report
            .reclaimed_bytes
            .insert(CollectionBasis::Unreferenced, 4_096);
        report
            .reclaimed_bytes
            .insert(CollectionBasis::AdminOverride, 1_024);
        report.kept.insert(KeepReason::Referenced, 3);
        report.kept.insert(KeepReason::Leased, 1);
        report.retry = 1;

        assert_eq!(report.total_reclaimed(), 3);
        assert_eq!(report.total_reclaimed_bytes(), 5_120);
        assert_eq!(report.total_kept(), 4);
        assert!(report.had_retries());
    }

    #[test]
    fn empty_manifest_metrics_are_zero_and_complete() {
        let manifest = CollectionManifest {
            schema: MANIFEST_SCHEMA,
            mode: CollectorMode::Delete,
            grace_ticks: 10,
            entries: Vec::new(),
        };
        assert!(manifest.is_complete());
        assert_eq!(manifest.pending_count(), 0);
        assert_eq!(manifest.fenced_count(), 0);
        assert_eq!(manifest.reclaimed_count(), 0);
        assert_eq!(manifest.kept_count(), 0);
        assert_eq!(manifest.pending_bytes(), 0);
        assert_eq!(manifest.total_bytes(), 0);
    }
}

//! Authoritative reference-generation fence (slice C9137-01, issue
//! #10156; design part C §"#9137 GC (S2.14–S2.15, S2.19)", statements
//! S2.14, S2.15 and S2.19, over the #9084 content plane).
//!
//! One canonical content — a ([`ContentId`], [`PayloadId`]) pair —
//! lives through a sequence of physical generations. Writers may
//! commit reference intents only while the current generation is
//! `Live(g)`; the collector atomically fences `Live(g) →
//! Tombstoned(g)` only when no references, intents, or valid leases
//! exist, so a late reference-add cannot race the fence (no TOCTOU:
//! once fenced, `g` is no longer referenceable).
//!
//! Each physical generation uses an immutable generation-qualified
//! [`PhysicalKey`] that is never reused: the allocator's generation
//! counter only moves forward, and a generation burned by a failed
//! pre-commit resurrection upload is never reissued — it may leave an
//! orphan, but an orphan can never publish a reference. Resurrection
//! is explicit and two-phase: allocate `g+1` under a distinct new
//! key, upload/verify, then commit references to `g+1`. The canonical
//! `ContentId`/`PayloadId` pair never changes across generations. A
//! normal put addressed to `Tombstoned(g)` rejects; only explicit
//! resurrection may allocate `g+1`.
//!
//! After the grace period the collector may issue an ordinary
//! `DeleteObject` only for the captured, fenced, never-reused key of
//! `g`, presenting the [`GenerationFence`] taken at fence time. The
//! delete is addressed by that exact key, so a stale delete of `g`
//! cannot address `g+1`. No conditional-delete API is assumed.
//!
//! Physical deletion stays **disabled** unless both the atomic fence
//! and key non-reuse are proven: the authority carries two proof
//! flags, attested by the #9084 wiring, and
//! [`GenerationAuthority::delete_object`] refuses with
//! [`GenerationError::DeletionDisabled`] while either is unproven.
//! Per the issue's rollback rule, the safe state is always "keep
//! every object": every refusal leaves all records untouched.
//!
//! The crate root declares this module (`pub mod
//! reference_generation;`, wired under #18209 after the C9137-01
//! landing broke the module-reach ratchet on main);
//! `tests/reference_generation.rs` includes it by path, as with
//! `graph_gc`. Slice 9110-09 still owns the facade re-exports. It depends only on the
//! standard library: content and payload IDs are the 32-byte IDs the
//! caller has already verified.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A canonical content ID: hashes the exact profile bytes.
pub type ContentId = [u8; 32];

/// A canonical payload ID: hashes the raw payload bytes.
pub type PayloadId = [u8; 32];

/// A reference's ID: the 32-byte ID of the record asserting the
/// reference.
pub type ReferenceId = [u8; 32];

/// A reference intent's ID: a writer's not-yet-committed intent to
/// reference the current generation.
pub type IntentId = [u8; 32];

/// A lease's ID: a valid lease blocks the fence until it expires.
pub type LeaseId = [u8; 32];

/// A physical generation counter. Generations only move forward; a
/// burned or fenced generation can never become current again.
pub type Generation = u64;

/// The canonical identity of a content: the `ContentId`/`PayloadId`
/// pair. It is stable across every physical generation — generation
/// changes never change canonical identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalId {
    /// Hash of the exact profile bytes.
    pub content_id: ContentId,
    /// Hash of the raw payload bytes.
    pub payload_id: PayloadId,
}

/// The immutable physical key of one generation of one content.
/// Generation-qualified and never reused: the pair (content,
/// generation) is allocated at most once, ever.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhysicalKey {
    /// The content this key holds a generation of.
    pub content_id: ContentId,
    /// The generation this key holds.
    pub generation: Generation,
}

impl PhysicalKey {
    /// The deterministic locator rendering of this key:
    /// `gen/<content hex>/<generation>`.
    pub fn render(&self) -> String {
        format!("gen/{}/{}", hex_id(&self.content_id), self.generation)
    }
}

/// The fence captured when a generation is tombstoned: the exact
/// evidence a later ordinary delete must present. A delete presenting
/// any other fence is stale and refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GenerationFence {
    /// The canonical content that was fenced.
    pub content: CanonicalId,
    /// The generation that was fenced.
    pub generation: Generation,
    /// The captured physical key of the fenced generation: the only
    /// key a delete under this fence may address.
    pub key: PhysicalKey,
    /// Caller tick at which the fence was taken.
    pub fenced_at_tick: u64,
}

/// The phase of one physical generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationPhase {
    /// The current generation: referenceable and retrievable.
    Live,
    /// Allocated for a resurrection upload that has not committed:
    /// the key is burned (never reusable) but publishes nothing.
    Allocated,
    /// Fenced: no longer referenceable; bytes remain until a proven,
    /// grace-elapsed delete of the captured key.
    Tombstoned,
    /// Physically deleted under a presented fence. Terminal.
    Deleted,
}

/// Per-generation record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GenerationRecord {
    /// The generation this record describes.
    generation: Generation,
    /// The generation's immutable physical key.
    key: PhysicalKey,
    /// The generation's phase.
    phase: GenerationPhase,
    /// The fence taken when this generation was tombstoned, if any.
    fence: Option<GenerationFence>,
}

/// Per-content state.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ContentEntry {
    /// The canonical identity; never changes across generations.
    canonical: CanonicalId,
    /// The current generation.
    current_generation: Generation,
    /// The allocator: the next generation to allocate. Only moves
    /// forward, including past generations burned by aborted
    /// resurrection uploads — that is what makes keys never-reused.
    next_generation: Generation,
    /// Every allocated generation's record, by generation.
    generations: BTreeMap<Generation, GenerationRecord>,
    /// Every key ever issued for this content (non-reuse evidence).
    issued_keys: BTreeSet<PhysicalKey>,
    /// Live references to the current generation.
    references: BTreeSet<ReferenceId>,
    /// Open reference intents against the current generation.
    intents: BTreeSet<IntentId>,
    /// Leases on the current generation, by lease ID, each valid at
    /// every tick strictly before its expiry tick.
    leases: BTreeMap<LeaseId, u64>,
    /// The generation allocated by an uncommitted resurrection.
    pending_resurrection: Option<Generation>,
}

/// Errors a generation-fence step can refuse with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationError {
    /// The named content is not registered with the authority.
    UnknownContent(ContentId),
    /// The content is already registered.
    AlreadyRegistered(ContentId),
    /// The presented payload ID does not match the registered
    /// canonical pair for this content ID.
    CanonicalMismatch(ContentId),
    /// The current generation is fenced (or deleted): ordinary
    /// reference commits and puts reject; only explicit resurrection
    /// may allocate the next generation.
    Tombstoned {
        /// The fenced generation.
        generation: Generation,
    },
    /// The current generation still has live references and cannot
    /// be fenced.
    StillReferenced(ContentId),
    /// The current generation still has open reference intents and
    /// cannot be fenced: an intent is a writer mid-commit, and the
    /// fence must win or lose atomically against it, never race it.
    IntentsPending(ContentId),
    /// A lease on the current generation is still valid at the
    /// fence's tick and blocks the fence.
    LeasesActive(ContentId),
    /// The named intent is not open on the current generation.
    UnknownIntent(IntentId),
    /// The named generation was never allocated for this content.
    UnknownGeneration(Generation),
    /// The generation is not in the phase the step requires.
    WrongPhase {
        /// The generation addressed.
        generation: Generation,
        /// The phase found.
        phase: GenerationPhase,
    },
    /// A resurrection is already allocated and uncommitted.
    ResurrectionPending {
        /// The allocated, uncommitted generation.
        generation: Generation,
    },
    /// No resurrection is allocated, so there is nothing to commit
    /// or abort.
    NoResurrectionPending,
    /// Physical deletion is disabled: the atomic fence or key
    /// non-reuse (or both) is unproven.
    DeletionDisabled,
    /// The presented key is not the key of the named generation.
    KeyMismatch {
        /// The key presented.
        presented: PhysicalKey,
        /// The key of record for the generation.
        recorded: PhysicalKey,
    },
    /// The presented fence is not the fence captured when the
    /// generation was tombstoned.
    StaleFence {
        /// The fence presented.
        presented: GenerationFence,
        /// The fence of record.
        recorded: GenerationFence,
    },
    /// The tombstone grace period has not elapsed at the delete's
    /// tick.
    GraceNotElapsed {
        /// The generation addressed.
        generation: Generation,
        /// The earliest tick at which the delete may run.
        eligible_at_tick: u64,
    },
}

impl fmt::Display for GenerationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownContent(content) => {
                write!(f, "unknown content {}", hex_id(content))
            }
            Self::AlreadyRegistered(content) => {
                write!(f, "content {} is already registered", hex_id(content))
            }
            Self::CanonicalMismatch(content) => {
                write!(
                    f,
                    "payload ID does not match the canonical pair for content {}",
                    hex_id(content)
                )
            }
            Self::Tombstoned { generation } => {
                write!(
                    f,
                    "generation {generation} is tombstoned: ordinary writes reject, \
                     only explicit resurrection may allocate the next generation"
                )
            }
            Self::StillReferenced(content) => {
                write!(f, "content {} still has live references", hex_id(content))
            }
            Self::IntentsPending(content) => {
                write!(
                    f,
                    "content {} still has open reference intents",
                    hex_id(content)
                )
            }
            Self::LeasesActive(content) => {
                write!(f, "content {} has a lease still valid", hex_id(content))
            }
            Self::UnknownIntent(intent) => {
                write!(f, "unknown reference intent {}", hex_id(intent))
            }
            Self::UnknownGeneration(generation) => {
                write!(f, "generation {generation} was never allocated")
            }
            Self::WrongPhase { generation, phase } => {
                write!(f, "generation {generation} is in phase {phase:?}")
            }
            Self::ResurrectionPending { generation } => {
                write!(f, "resurrection generation {generation} is already pending")
            }
            Self::NoResurrectionPending => {
                write!(f, "no resurrection is pending")
            }
            Self::DeletionDisabled => {
                write!(
                    f,
                    "physical deletion is disabled: the generation fence or \
                     key non-reuse is unproven"
                )
            }
            Self::KeyMismatch {
                presented,
                recorded,
            } => {
                write!(
                    f,
                    "key mismatch: presented {}, recorded {}",
                    presented.render(),
                    recorded.render()
                )
            }
            Self::StaleFence {
                presented,
                recorded,
            } => {
                write!(
                    f,
                    "stale generation fence: presented generation {}, recorded generation {}",
                    presented.generation, recorded.generation
                )
            }
            Self::GraceNotElapsed {
                generation,
                eligible_at_tick,
            } => {
                write!(
                    f,
                    "generation {generation} is not deletable before tick {eligible_at_tick}"
                )
            }
        }
    }
}

impl std::error::Error for GenerationError {}

/// Lowercase hex of an ID, for keys and error messages.
fn hex_id(id: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in id {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The authoritative reference-generation registry: every known
/// content, its canonical pair, its generation records, references,
/// intents and leases, and the two proof flags that gate physical
/// deletion. Cloning the authority models a restart reloading the
/// persisted state: generations, issued keys and fences survive, so
/// a fence taken before the restart is judged identically after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenerationAuthority {
    /// Per-content state, by content ID.
    contents: BTreeMap<ContentId, ContentEntry>,
    /// Attested by the #9084 wiring: the Live→Tombstoned fence is
    /// atomic against reference-intent commits.
    fence_proven: bool,
    /// Attested by the #9084 wiring: generation-qualified keys are
    /// never reused.
    non_reuse_proven: bool,
}

impl GenerationAuthority {
    /// An empty authority with deletion disabled (nothing proven).
    pub fn new() -> Self {
        Self::default()
    }

    /// Attest that the atomic fence is proven (the #9084 wiring).
    pub fn attest_fence_proven(&mut self) {
        self.fence_proven = true;
    }

    /// Attest that key non-reuse is proven (the #9084 wiring).
    pub fn attest_non_reuse_proven(&mut self) {
        self.non_reuse_proven = true;
    }

    /// Whether physical deletion may run: both the fence and key
    /// non-reuse must be proven. If either is unproven, deletion is
    /// disabled.
    pub fn deletion_enabled(&self) -> bool {
        self.fence_proven && self.non_reuse_proven
    }

    /// Look up an entry, checking the canonical pair.
    fn entry(&self, canonical: &CanonicalId) -> Result<&ContentEntry, GenerationError> {
        let entry = self
            .contents
            .get(&canonical.content_id)
            .ok_or(GenerationError::UnknownContent(canonical.content_id))?;
        if entry.canonical.payload_id != canonical.payload_id {
            return Err(GenerationError::CanonicalMismatch(canonical.content_id));
        }
        Ok(entry)
    }

    /// Look up an entry mutably, checking the canonical pair.
    fn entry_mut(&mut self, canonical: &CanonicalId) -> Result<&mut ContentEntry, GenerationError> {
        let entry = self
            .contents
            .get_mut(&canonical.content_id)
            .ok_or(GenerationError::UnknownContent(canonical.content_id))?;
        if entry.canonical.payload_id != canonical.payload_id {
            return Err(GenerationError::CanonicalMismatch(canonical.content_id));
        }
        Ok(entry)
    }

    /// The current generation's record of an entry.
    fn current_record(entry: &ContentEntry) -> &GenerationRecord {
        &entry.generations[&entry.current_generation]
    }

    /// Register a content and allocate its first generation (0),
    /// live under its first physical key.
    ///
    /// # Errors
    ///
    /// [`GenerationError::AlreadyRegistered`] if the content ID is
    /// already registered.
    pub fn register(&mut self, canonical: CanonicalId) -> Result<PhysicalKey, GenerationError> {
        if self.contents.contains_key(&canonical.content_id) {
            return Err(GenerationError::AlreadyRegistered(canonical.content_id));
        }
        let key = PhysicalKey {
            content_id: canonical.content_id,
            generation: 0,
        };
        let mut generations = BTreeMap::new();
        generations.insert(
            0,
            GenerationRecord {
                generation: 0,
                key,
                phase: GenerationPhase::Live,
                fence: None,
            },
        );
        let mut issued_keys = BTreeSet::new();
        issued_keys.insert(key);
        self.contents.insert(
            canonical.content_id,
            ContentEntry {
                canonical,
                current_generation: 0,
                next_generation: 1,
                generations,
                issued_keys,
                references: BTreeSet::new(),
                intents: BTreeSet::new(),
                leases: BTreeMap::new(),
                pending_resurrection: None,
            },
        );
        Ok(key)
    }

    /// The canonical pair registered for a content ID, if any. The
    /// pair is the same at every generation.
    pub fn canonical(&self, content_id: &ContentId) -> Option<CanonicalId> {
        self.contents.get(content_id).map(|entry| entry.canonical)
    }

    /// The current generation of a content.
    pub fn current_generation(
        &self,
        canonical: &CanonicalId,
    ) -> Result<Generation, GenerationError> {
        Ok(self.entry(canonical)?.current_generation)
    }

    /// The physical key of the current generation.
    pub fn current_key(&self, canonical: &CanonicalId) -> Result<PhysicalKey, GenerationError> {
        let entry = self.entry(canonical)?;
        Ok(Self::current_record(entry).key)
    }

    /// The phase of one generation of a content.
    pub fn phase(
        &self,
        canonical: &CanonicalId,
        generation: Generation,
    ) -> Result<Option<GenerationPhase>, GenerationError> {
        let entry = self.entry(canonical)?;
        Ok(entry
            .generations
            .get(&generation)
            .map(|record| record.phase))
    }

    /// Every key ever issued for a content, in allocation order —
    /// the non-reuse evidence: no key appears twice, and a burned
    /// generation's key stays in this set forever.
    pub fn issued_keys(
        &self,
        canonical: &CanonicalId,
    ) -> Result<Vec<PhysicalKey>, GenerationError> {
        let entry = self.entry(canonical)?;
        Ok(entry.issued_keys.iter().copied().collect())
    }

    /// Whether the bytes under `key` are still retrievable: the key
    /// is the key of record for its generation and that generation
    /// has not been physically deleted. A tombstoned generation's
    /// bytes remain retrievable until its fenced delete runs.
    pub fn key_retrievable(&self, key: &PhysicalKey) -> bool {
        let Some(entry) = self.contents.get(&key.content_id) else {
            return false;
        };
        entry
            .generations
            .get(&key.generation)
            .is_some_and(|record| {
                record.key == *key
                    && record.phase != GenerationPhase::Deleted
                    && record.phase != GenerationPhase::Allocated
            })
    }

    /// Whether the content's current generation is live and
    /// retrievable under its current key.
    pub fn is_retrievable(&self, canonical: &CanonicalId) -> bool {
        self.entry(canonical)
            .is_ok_and(|entry| Self::current_record(entry).phase == GenerationPhase::Live)
    }

    /// Require the current generation to be live; the shared gate
    /// for every ordinary writer step.
    fn require_live(entry: &ContentEntry) -> Result<(), GenerationError> {
        let record = Self::current_record(entry);
        if record.phase == GenerationPhase::Live {
            Ok(())
        } else {
            Err(GenerationError::Tombstoned {
                generation: entry.current_generation,
            })
        }
    }

    /// Open a reference intent against the current generation.
    /// Intents may be opened only while the generation is `Live(g)`.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] if the current generation is
    /// fenced: `g` is no longer referenceable.
    pub fn open_intent(
        &mut self,
        canonical: &CanonicalId,
        intent: IntentId,
    ) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Self::require_live(entry)?;
        entry.intents.insert(intent);
        Ok(())
    }

    /// Commit an open intent into a live reference. The commit and
    /// the fence are atomic against each other: whichever runs first
    /// wins — a commit after the fence rejects, and a fence while an
    /// intent is open refuses.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] after the fence, or
    /// [`GenerationError::UnknownIntent`] if the intent is not open.
    pub fn commit_intent(
        &mut self,
        canonical: &CanonicalId,
        intent: &IntentId,
        reference: ReferenceId,
    ) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Self::require_live(entry)?;
        if !entry.intents.remove(intent) {
            return Err(GenerationError::UnknownIntent(*intent));
        }
        entry.references.insert(reference);
        Ok(())
    }

    /// Commit a reference directly, with no intent. Only while the
    /// current generation is `Live(g)`.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] if the generation is fenced.
    pub fn commit_reference(
        &mut self,
        canonical: &CanonicalId,
        reference: ReferenceId,
    ) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Self::require_live(entry)?;
        entry.references.insert(reference);
        Ok(())
    }

    /// Abandon an open intent without committing it.
    ///
    /// # Errors
    ///
    /// [`GenerationError::UnknownIntent`] if the intent is not open.
    pub fn abort_intent(
        &mut self,
        canonical: &CanonicalId,
        intent: &IntentId,
    ) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        if !entry.intents.remove(intent) {
            return Err(GenerationError::UnknownIntent(*intent));
        }
        Ok(())
    }

    /// Remove a live reference from the current generation. Returns
    /// `true` if the reference was present.
    pub fn remove_reference(
        &mut self,
        canonical: &CanonicalId,
        reference: &ReferenceId,
    ) -> Result<bool, GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Ok(entry.references.remove(reference))
    }

    /// Acquire a lease on the current generation, valid at every
    /// tick strictly before `until_tick`. A valid lease blocks the
    /// fence. Only while the generation is `Live(g)`.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] if the generation is fenced.
    pub fn acquire_lease(
        &mut self,
        canonical: &CanonicalId,
        lease: LeaseId,
        until_tick: u64,
    ) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Self::require_live(entry)?;
        entry.leases.insert(lease, until_tick);
        Ok(())
    }

    /// Release a lease early. Returns `true` if the lease existed.
    pub fn release_lease(
        &mut self,
        canonical: &CanonicalId,
        lease: &LeaseId,
    ) -> Result<bool, GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Ok(entry.leases.remove(lease).is_some())
    }

    /// Atomically fence the current generation:
    /// `Live(g) → Tombstoned(g)`. Succeeds only when no references,
    /// no open intents, and no valid leases exist at `now_tick` —
    /// checked and transitioned in this one step, so no writer step
    /// can interleave. Returns the captured fence: the only evidence
    /// under which a later delete of this generation's key may run.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] if the generation is already
    /// fenced, [`GenerationError::StillReferenced`],
    /// [`GenerationError::IntentsPending`], or
    /// [`GenerationError::LeasesActive`] while the corresponding
    /// blocker exists.
    pub fn fence_tombstone(
        &mut self,
        canonical: &CanonicalId,
        now_tick: u64,
    ) -> Result<GenerationFence, GenerationError> {
        let entry = self.entry_mut(canonical)?;
        Self::require_live(entry)?;
        if !entry.references.is_empty() {
            return Err(GenerationError::StillReferenced(canonical.content_id));
        }
        if !entry.intents.is_empty() {
            return Err(GenerationError::IntentsPending(canonical.content_id));
        }
        if entry.leases.values().any(|until| *until > now_tick) {
            return Err(GenerationError::LeasesActive(canonical.content_id));
        }
        let generation = entry.current_generation;
        let key = Self::current_record(entry).key;
        let fence = GenerationFence {
            content: *canonical,
            generation,
            key,
            fenced_at_tick: now_tick,
        };
        let Some(record) = entry.generations.get_mut(&generation) else {
            return Err(GenerationError::UnknownGeneration(generation));
        };
        record.phase = GenerationPhase::Tombstoned;
        record.fence = Some(fence);
        Ok(fence)
    }

    /// An ordinary put addressed to the current generation. While
    /// live it resolves to the current key; addressed to a tombstoned
    /// generation it rejects — only explicit resurrection may
    /// allocate the next generation.
    ///
    /// # Errors
    ///
    /// [`GenerationError::Tombstoned`] if the current generation is
    /// fenced or deleted.
    pub fn ordinary_put(
        &mut self,
        canonical: &CanonicalId,
    ) -> Result<PhysicalKey, GenerationError> {
        let entry = self.entry(canonical)?;
        Self::require_live(entry)?;
        Ok(Self::current_record(entry).key)
    }

    /// Begin an explicit resurrection: allocate the next generation
    /// under a distinct, never-before-issued physical key. The
    /// caller uploads and verifies the bytes under the new key, then
    /// commits with [`GenerationAuthority::commit_resurrection`]. A
    /// failed pre-commit upload leaves an orphan under the allocated
    /// key and publishes nothing; aborting burns the generation — it
    /// is never reissued.
    ///
    /// # Errors
    ///
    /// [`GenerationError::WrongPhase`] if the current generation is
    /// live (nothing to resurrect) or allocated, or
    /// [`GenerationError::ResurrectionPending`] if a resurrection is
    /// already allocated.
    pub fn begin_resurrection(
        &mut self,
        canonical: &CanonicalId,
    ) -> Result<PhysicalKey, GenerationError> {
        let entry = self.entry_mut(canonical)?;
        if let Some(pending) = entry.pending_resurrection {
            return Err(GenerationError::ResurrectionPending {
                generation: pending,
            });
        }
        let phase = Self::current_record(entry).phase;
        if phase == GenerationPhase::Live || phase == GenerationPhase::Allocated {
            return Err(GenerationError::WrongPhase {
                generation: entry.current_generation,
                phase,
            });
        }
        let generation = entry.next_generation;
        let key = PhysicalKey {
            content_id: canonical.content_id,
            generation,
        };
        let entry = self.entry_mut(canonical)?;
        entry.next_generation += 1;
        entry.issued_keys.insert(key);
        entry.generations.insert(
            generation,
            GenerationRecord {
                generation,
                key,
                phase: GenerationPhase::Allocated,
                fence: None,
            },
        );
        entry.pending_resurrection = Some(generation);
        Ok(key)
    }

    /// Commit a pending resurrection after its upload verified: the
    /// allocated generation becomes the live current generation
    /// under its new key. The canonical pair is unchanged.
    ///
    /// # Errors
    ///
    /// [`GenerationError::NoResurrectionPending`] if no resurrection
    /// is allocated.
    pub fn commit_resurrection(
        &mut self,
        canonical: &CanonicalId,
    ) -> Result<PhysicalKey, GenerationError> {
        let entry = self.entry_mut(canonical)?;
        let Some(generation) = entry.pending_resurrection.take() else {
            return Err(GenerationError::NoResurrectionPending);
        };
        let Some(record) = entry.generations.get_mut(&generation) else {
            return Err(GenerationError::UnknownGeneration(generation));
        };
        record.phase = GenerationPhase::Live;
        let key = record.key;
        entry.current_generation = generation;
        Ok(key)
    }

    /// Abort a pending resurrection whose upload failed pre-commit.
    /// The allocated generation stays allocated and orphaned: its key
    /// remains issued forever and can never publish a reference.
    ///
    /// # Errors
    ///
    /// [`GenerationError::NoResurrectionPending`] if no resurrection
    /// is allocated.
    pub fn abort_resurrection(&mut self, canonical: &CanonicalId) -> Result<(), GenerationError> {
        let entry = self.entry_mut(canonical)?;
        if entry.pending_resurrection.take().is_none() {
            return Err(GenerationError::NoResurrectionPending);
        }
        Ok(())
    }

    /// Issue an ordinary `DeleteObject` for one fenced generation's
    /// captured key. This is the only physical delete, and it is
    /// addressed by exact key: deleting generation `g`'s key cannot
    /// address generation `g+1`'s bytes, so a delayed delete of `g`
    /// leaves a resurrected `g+1` fully retrievable.
    ///
    /// # Errors
    ///
    /// [`GenerationError::DeletionDisabled`] while the fence or key
    /// non-reuse is unproven; [`GenerationError::KeyMismatch`] if
    /// `key` is not the key of record for its generation;
    /// [`GenerationError::WrongPhase`] if the generation is not
    /// tombstoned; [`GenerationError::StaleFence`] if `fence` is not
    /// the fence captured at tombstone time; and
    /// [`GenerationError::GraceNotElapsed`] before
    /// `fenced_at_tick + grace_ticks`.
    pub fn delete_object(
        &mut self,
        key: &PhysicalKey,
        fence: &GenerationFence,
        now_tick: u64,
        grace_ticks: u64,
    ) -> Result<(), GenerationError> {
        if !self.deletion_enabled() {
            return Err(GenerationError::DeletionDisabled);
        }
        let entry = self
            .contents
            .get_mut(&key.content_id)
            .ok_or(GenerationError::UnknownContent(key.content_id))?;
        let Some(record) = entry.generations.get_mut(&key.generation) else {
            return Err(GenerationError::UnknownGeneration(key.generation));
        };
        if record.key != *key {
            return Err(GenerationError::KeyMismatch {
                presented: *key,
                recorded: record.key,
            });
        }
        if record.phase != GenerationPhase::Tombstoned {
            return Err(GenerationError::WrongPhase {
                generation: key.generation,
                phase: record.phase,
            });
        }
        let Some(recorded_fence) = record.fence else {
            return Err(GenerationError::WrongPhase {
                generation: key.generation,
                phase: record.phase,
            });
        };
        if recorded_fence != *fence {
            return Err(GenerationError::StaleFence {
                presented: *fence,
                recorded: recorded_fence,
            });
        }
        let eligible_at_tick = recorded_fence.fenced_at_tick.saturating_add(grace_ticks);
        if now_tick < eligible_at_tick {
            return Err(GenerationError::GraceNotElapsed {
                generation: key.generation,
                eligible_at_tick,
            });
        }
        record.phase = GenerationPhase::Deleted;
        Ok(())
    }
}

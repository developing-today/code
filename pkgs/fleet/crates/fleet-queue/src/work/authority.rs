//! Field-ownership preflight — AUTH-01 (developing-today/code#9429);
//! managed body section capability policy — AUTH-04
//! (developing-today/code#9431). Design parent #9208, program #9196.
//!
//! AUTH-01 first: [`check_field_ownership`] is a pure stage-1–4 preflight.
//! It authenticates the principal, requires an operation ID, classifies the
//! field over the closed matrix, and either refuses, routes to an existing
//! authority, or reports that the remaining authorization checks must run.
//! There is deliberately no `Allowed` outcome: passing preflight is never a
//! permission to write.
//!
//! [`decide_field_write`] is the whole AUTH-01 §5 decision. It runs the
//! preflight, then the grant (the DSP-01 outcome the caller obtained),
//! the DSP-08 source floor, the single resolved ref, the expected version
//! or external revision, the reason code's permitted effect, visibility,
//! and the confirmation for high-impact writes. It is still a pure
//! function: no adapter calls it yet, nothing is enforced, and the
//! migration's audit-only stage comes first (design §11).
//!
//! [`decide_field_read`] and [`read_fields`] are the §7 read policy: a
//! private note is readable only by its author or a note grantee, and
//! never hydrated; withheld fields are absent, not redacted; a source
//! the reader cannot read at all is `forbidden / policy`. Also pure, and
//! not yet called by hydration.
//!
//! [`gate_field_write`] is the §11 migration gate: a writer in audit-only
//! stage records the decision beside what it did and refuses nothing;
//! [`enforcement_readiness`] says when that writer's audit shows no
//! unexplained refusal; rollback returns a writer to audit only.
//!
//! AUTH-04: a Fleet-managed section inside a GitHub issue/PR body may be
//! mirrored only under an honest write guarantee. The GitHub body
//! update contract documents PATCH with a replacement body, but no
//! conditional compare-and-swap: a read/compare/PATCH sequence
//! cannot prevent a human edit landing in the gap. This module is
//! the capability policy that follows from that fact:
//!
//! * **Default: unsupported.** Absent a *verified* conditional-write
//!   capability, a managed body section update is denied — not
//!   attempted best-effort, and never described as optimistic
//!   locking (a pre-read check is not a lock).
//! * **Opt-in best-effort is a separate gate.** A weaker
//!   marked-section update may be enabled only by an explicit
//!   approval that acknowledges the human-clobber risk. Its
//!   guarantee is labelled best-effort/no-CAS, with the race
//!   disclosed, never optimistic locking.
//! * **Refusals are typed and non-mutating.** Malformed or duplicate
//!   markers, outside-section bytes altered since the baseline
//!   snapshot, and a concurrent edit inside the section each refuse
//!   the update with a distinct reason; nothing is planned.
//! * **A timeout after PATCH is unknown, not failure or success.**
//!   The write may have applied. The only sound next step is to
//!   re-read and reconcile against the baseline and the intended
//!   section before any new plan.
//!
//! This is a pure policy: it parses, compares, and plans. It does
//! no I/O, holds no state, and touches no GitHub adapter — an
//! adapter may act on a [`PlannedUpdate`] only, and only a verified
//! capability (proven against the real API contract, recorded as
//! evidence) changes the default.

/// Version of the AUTH-01 ownership matrix (not an enforcement flag).
pub const FIELD_AUTHORITY_SCHEMA_VERSION: &str = "fleet.field-authority/v1";

/// Closed field classes from AUTH-01 §3. Adapters must classify concrete
/// fields explicitly; unknown names must be passed as `None`, never guessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldClass {
    FleetDescriptive,
    FleetLifecycle,
    FleetPriority,
    FleetRelation,
    FleetNote,
    PublicStatusReason,
    CreationProvenance,
    GitHubResource,
    GitHubManagedSection,
    GitHubManagedComment,
    ProjectField,
}

/// Existing authority that must perform its own checks. Routing is not a grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldOwner {
    Lifecycle,
    Priority,
    Relations,
    ManagedSection,
    ManagedComment,
}

/// First-failure refusals for the ownership stage, AUTH-01 §5 steps 1–4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipRefusal {
    Unauthenticated,
    OperationIdRequired,
    FieldUnclassified,
    ProvenanceWriteOnce,
    ProjectSoleWriter,
}

impl OwnershipRefusal {
    /// Stable, non-sensitive refusal code; never carries field/note contents.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unauthenticated => "UNAUTHENTICATED",
            Self::OperationIdRequired => "OPERATION_ID_REQUIRED",
            Self::FieldUnclassified => "FIELD_UNCLASSIFIED",
            Self::ProvenanceWriteOnce => "PROVENANCE_WRITE_ONCE",
            Self::ProjectSoleWriter => "PROJECT_SOLE_WRITER",
        }
    }
}

/// Preflight result only: there is intentionally no `Allowed` variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipDisposition {
    Refused(OwnershipRefusal),
    Routed(FieldOwner),
    /// Ownership checks passed, but grant, scope, source floor, resource,
    /// baseline, reason, visibility and confirmation MUST still be checked.
    /// This is not an effect plan and must never authorize a transaction.
    RequiresAuthorization,
}

/// Every outcome records which ownership matrix was used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnershipDecision {
    pub matrix_version: &'static str,
    pub disposition: OwnershipDisposition,
}

/// Trusted configuration supplied by the policy owner, not request payload.
/// The census names the PM orchestrator as logical sole writer, not a token
/// or delivery class. `None`/blank fails closed for Project mutations.
pub struct FieldOwnershipPolicy<'a> {
    pub project_writer_principal_ref: Option<&'a str>,
}

/// Inputs needed only for ownership preflight. Principal comes from the auth
/// layer; no actor/role claim is accepted here. Creation phase and field class
/// are derived by the trusted command adapter, not client authority fields.
pub struct FieldOwnershipRequest<'a> {
    pub principal: Option<&'a super::contracts::AuthenticatedPrincipal>,
    pub operation_id: Option<&'a str>,
    pub field_class: Option<FieldClass>,
    pub at_creation: bool,
    pub dry_run: bool,
}

/// Pure ownership preflight, deliberately stopping before AUTH-01 §5 step 5.
/// Does not fetch policy, check grants, plan writes, or enforce adapters.
pub fn check_field_ownership(
    policy: &FieldOwnershipPolicy<'_>,
    request: &FieldOwnershipRequest<'_>,
) -> OwnershipDecision {
    use OwnershipDisposition::{Refused, RequiresAuthorization, Routed};
    use OwnershipRefusal::*;
    let disposition = match request.principal {
        None => Refused(Unauthenticated),
        Some(principal) if principal.principal_ref.trim().is_empty() => Refused(Unauthenticated),
        Some(_)
            if !request.dry_run && request.operation_id.is_none_or(|id| id.trim().is_empty()) =>
        {
            Refused(OperationIdRequired)
        }
        Some(principal) => match request.field_class {
            None => Refused(FieldUnclassified),
            Some(FieldClass::FleetLifecycle) => Routed(FieldOwner::Lifecycle),
            Some(FieldClass::FleetPriority) => Routed(FieldOwner::Priority),
            Some(FieldClass::FleetRelation) => Routed(FieldOwner::Relations),
            Some(FieldClass::GitHubManagedSection) => Routed(FieldOwner::ManagedSection),
            Some(FieldClass::GitHubManagedComment) => Routed(FieldOwner::ManagedComment),
            Some(FieldClass::CreationProvenance) if !request.at_creation => {
                Refused(ProvenanceWriteOnce)
            }
            Some(FieldClass::ProjectField)
                if !policy.project_writer_principal_ref.is_some_and(|writer| {
                    !writer.trim().is_empty() && writer == principal.principal_ref
                }) =>
            {
                Refused(ProjectSoleWriter)
            }
            Some(_) => RequiresAuthorization,
        },
    };
    OwnershipDecision {
        matrix_version: FIELD_AUTHORITY_SCHEMA_VERSION,
        disposition,
    }
}

/// The provider object a GitHub write targets, after HYD-02 style
/// resolution. A bare number or a ref that could name either an issue
/// or a PR is not resolved: the resolver returns zero or several
/// candidates, and [`decide_field_write`] refuses anything but one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRef {
    /// Provider name, for example `github`.
    pub provider: String,
    /// Provider host, for example `github.com`.
    pub host: String,
    /// Stable repository id (not the `owner/repo` name, which can move).
    pub repository_id: String,
    /// Issue or pull request; never guessed from the number.
    pub kind: ResourceKind,
    /// The provider's id for the object within the repository.
    pub remote_id: String,
}

/// The kind of provider object a resolved ref names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Issue,
    PullRequest,
}

/// The single place an allowed write lands. An allowed write has
/// exactly one target: classes never propagate (AUTH-01 §3), so a queue
/// title write never also renames the GitHub issue or PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteTarget {
    /// The Fleet queue row (descriptive fields, status reason, provenance).
    FleetRow,
    /// The Fleet journal, as a private note.
    PrivateJournal,
    /// One resolved GitHub object, through `fleet gh`.
    GitHub(ResolvedRef),
    /// One GitHub Project item, written by the configured sole writer.
    Project(ResolvedRef),
}

/// Refusals for AUTH-01 §5 steps 5–10, after the ownership stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldWriteRefusal {
    /// Steps 1–4, as decided by [`check_field_ownership`].
    Ownership(OwnershipRefusal),
    /// Step 5: DSP-01 refused; carries its sub-reason.
    GrantMissing(super::operations::AuthorizationError),
    /// Step 6: the request's source is below the DSP-08 floor.
    FloorNotMet,
    /// Step 7: a GitHub or Project write without exactly one resolved ref.
    AmbiguousResourceRef,
    /// Step 8: the Fleet row version differs from the expected one, or
    /// either is missing. `current` is the row version, never a value.
    VersionConflict { current: Option<String> },
    /// Step 8: the external revision moved since the caller read it, or
    /// either revision is missing. `current` is the revision the adapter read.
    ExternalRevisionStale { current: Option<String> },
    /// Step 9: the reason code does not permit the attempted effect.
    EffectNotPermitted,
    /// Step 10: a note that is not private, or a status reason that is
    /// not a registry code (free text, including note text, is refused).
    VisibilityViolation,
}

impl FieldWriteRefusal {
    /// Stable wire code from AUTH-01 §10. Never carries field contents.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Ownership(refusal) => refusal.code(),
            Self::GrantMissing(_) => "GRANT_MISSING",
            Self::FloorNotMet => "FLOOR_NOT_MET",
            Self::AmbiguousResourceRef => "AMBIGUOUS_RESOURCE_REF",
            Self::VersionConflict { .. } => "VERSION_CONFLICT",
            Self::ExternalRevisionStale { .. } => "EXTERNAL_REVISION_STALE",
            Self::EffectNotPermitted => "EFFECT_NOT_PERMITTED",
            Self::VisibilityViolation => "VISIBILITY_VIOLATION",
        }
    }
}

/// Result of the full AUTH-01 decision. `Routed` and
/// `ConfirmationRequired` are results, not errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldWriteDisposition {
    /// Every check passed; the write may land on exactly this target.
    Allowed(WriteTarget),
    /// Another authority owns the field and must run its own checks.
    Routed(FieldOwner),
    /// A high-impact write needs a confirmation bound to the same
    /// operation id and this preview digest.
    ConfirmationRequired { preview_digest: String },
    /// The first failed check, most basic first.
    Refused(FieldWriteRefusal),
}

/// Every decision records the matrix version it applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldWriteDecision {
    pub matrix_version: &'static str,
    pub disposition: FieldWriteDisposition,
}

/// Trusted policy data (AUTH-01 §9), never request payload.
pub struct FieldWritePolicy<'a> {
    pub ownership: FieldOwnershipPolicy<'a>,
    /// The closed status-code registry a public status reason must use.
    pub status_reason_registry: &'a [&'a str],
}

/// A confirmation the principal sent back for a previewed write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldWriteConfirmation<'a> {
    pub operation_id: &'a str,
    pub preview_digest: &'a str,
}

/// The write request after the trusted adapter has evaluated the inputs
/// it owns. The grant and floor are outcomes the caller obtained from
/// DSP-01 and DSP-08; this function does not choose a verb or a floor,
/// so it adds no authorization rule of its own.
pub struct FieldWriteRequest<'a> {
    /// Steps 1–4 inputs.
    pub ownership: FieldOwnershipRequest<'a>,
    /// Step 5: DSP-01 `authorize(principal, verb, repo)` for the §8 verb.
    pub grant: Result<(), super::operations::AuthorizationError>,
    /// Step 6: whether the request's source meets the DSP-08 floor.
    pub source_floor_met: bool,
    /// Step 7: every candidate the resolver returned for the target.
    pub resource_candidates: &'a [ResolvedRef],
    /// Step 8: the version or external revision the caller read.
    pub expected_version: Option<&'a str>,
    /// Step 8: the row version, or the revision the adapter read just
    /// before the call.
    pub current_version: Option<&'a str>,
    /// Step 9: the reason code and the effect it is asked to produce.
    pub reason: super::contracts::ReasonCode,
    pub effect: super::contracts::FieldEffectKind,
    /// Step 10: requested visibility, and the status code for a public
    /// status reason.
    pub visibility: super::journal::JournalVisibility,
    pub status_reason_value: Option<&'a str>,
    /// Step 11: whether the adapter classed this write as high impact
    /// (close or reopen, removing an unblocking relation, or owner
    /// policy), the digest of the preview, and any confirmation received.
    pub high_impact: bool,
    pub preview_digest: &'a str,
    pub confirmation: Option<FieldWriteConfirmation<'a>>,
}

/// AUTH-01 §5, all eleven steps, stopping at the first failure. Pure:
/// no store, journal, outbox or remote effect, so a dry run returns the
/// same result as the real request. Authority must be decided again at
/// intent write and just before any remote call.
pub fn decide_field_write(
    policy: &FieldWritePolicy<'_>,
    request: &FieldWriteRequest<'_>,
) -> FieldWriteDecision {
    let disposition = decide_disposition(policy, request);
    FieldWriteDecision {
        matrix_version: FIELD_AUTHORITY_SCHEMA_VERSION,
        disposition,
    }
}

fn decide_disposition(
    policy: &FieldWritePolicy<'_>,
    request: &FieldWriteRequest<'_>,
) -> FieldWriteDisposition {
    use FieldWriteDisposition::{Allowed, ConfirmationRequired, Refused, Routed};
    use FieldWriteRefusal::*;
    let ownership = check_field_ownership(&policy.ownership, &request.ownership);
    let class = match (ownership.disposition, request.ownership.field_class) {
        (OwnershipDisposition::Refused(refusal), _) => return Refused(Ownership(refusal)),
        (OwnershipDisposition::Routed(owner), _) => return Routed(owner),
        (OwnershipDisposition::RequiresAuthorization, Some(class)) => class,
        // Ownership only reports RequiresAuthorization for a classified field.
        (OwnershipDisposition::RequiresAuthorization, None) => {
            return Refused(Ownership(OwnershipRefusal::FieldUnclassified));
        }
    };
    if let Err(error) = request.grant {
        return Refused(GrantMissing(error));
    }
    if !request.source_floor_met {
        return Refused(FloorNotMet);
    }
    let external = matches!(class, FieldClass::GitHubResource | FieldClass::ProjectField);
    let target = match class {
        FieldClass::GitHubResource | FieldClass::ProjectField => {
            let [resolved] = request.resource_candidates else {
                return Refused(AmbiguousResourceRef);
            };
            if class == FieldClass::GitHubResource {
                WriteTarget::GitHub(resolved.clone())
            } else {
                WriteTarget::Project(resolved.clone())
            }
        }
        FieldClass::FleetNote => WriteTarget::PrivateJournal,
        _ => WriteTarget::FleetRow,
    };
    let current = request.current_version.map(str::to_string);
    let versions_match = matches!(
        (request.expected_version, request.current_version),
        (Some(expected), Some(current)) if !expected.trim().is_empty() && expected == current
    );
    if !versions_match {
        return Refused(if external {
            ExternalRevisionStale { current }
        } else {
            VersionConflict { current }
        });
    }
    if request.reason.check_field_effect(request.effect).is_err() {
        return Refused(EffectNotPermitted);
    }
    let visible = match class {
        FieldClass::FleetNote => request.visibility == super::journal::JournalVisibility::Private,
        FieldClass::PublicStatusReason => request
            .status_reason_value
            .is_some_and(|value| policy.status_reason_registry.contains(&value)),
        _ => true,
    };
    if !visible {
        return Refused(VisibilityViolation);
    }
    if request.high_impact {
        let confirmed = request.confirmation.is_some_and(|confirmation| {
            !request.preview_digest.is_empty()
                && confirmation.preview_digest == request.preview_digest
                && request
                    .ownership
                    .operation_id
                    .is_some_and(|id| !id.trim().is_empty() && id == confirmation.operation_id)
        });
        if !confirmed {
            return ConfirmationRequired {
                preview_digest: request.preview_digest.to_string(),
            };
        }
    }
    Allowed(target)
}

// ---- AUTH-01 §7: read policy ----

/// Who is reading, as the caller established it. The grants are the
/// DSP-01 outcomes the caller obtained; this policy adds no rule of its
/// own about how a grant is earned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldReader<'a> {
    /// The reader's stable principal ref.
    pub principal_ref: &'a str,
    /// Whether the reader holds a grant on the work's repository.
    pub repository_grant: bool,
    /// Whether the reader holds an explicit grant on private notes.
    pub note_grant: bool,
    /// Whether the reader may read the work item at all.
    pub can_read_work: bool,
}

/// Why the field is being read. Hydration builds an agent's context
/// bundle (HYD-04) and is narrower than a direct read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadPurpose {
    /// A direct read by the reader.
    Direct,
    /// A context-bundle hydration.
    Hydration,
}

/// The rows of the §7 read table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadField<'a> {
    /// A `fleet_note` (journal `Private`), with its author.
    Note {
        /// The note author's principal ref.
        author_ref: &'a str,
    },
    /// A journal entry that is not a note. A `Private` visibility here is
    /// read as a note with no author, so only a note grant reads it.
    Journal(super::journal::JournalVisibility),
    /// A non-note field of the queue row.
    QueueRow,
    /// A `github_resource` or `project_field` value, which its source
    /// governs: `source_allows` is the source's own answer.
    Source {
        /// Whether the source lets this reader read the value.
        source_allows: bool,
    },
}

/// Whether one field may be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldReadDisposition {
    /// The field may be returned.
    Readable,
    /// The field must be absent from the result.
    Withheld,
}

/// The §7 decision for one field.
pub fn decide_field_read(
    reader: &FieldReader<'_>,
    purpose: ReadPurpose,
    field: &ReadField<'_>,
) -> FieldReadDisposition {
    use super::journal::JournalVisibility;
    let readable = match *field {
        ReadField::Note { author_ref } => {
            purpose == ReadPurpose::Direct
                && ((!author_ref.trim().is_empty() && author_ref == reader.principal_ref)
                    || reader.note_grant)
        }
        ReadField::Journal(JournalVisibility::Private) => {
            purpose == ReadPurpose::Direct && reader.note_grant
        }
        ReadField::Journal(JournalVisibility::Internal) | ReadField::QueueRow => {
            reader.repository_grant
        }
        ReadField::Journal(JournalVisibility::PublicProjection) => reader.can_read_work,
        ReadField::Source { source_allows } => source_allows,
    };
    if readable {
        FieldReadDisposition::Readable
    } else {
        FieldReadDisposition::Withheld
    }
}

/// A source the reader may not read at all: `forbidden / policy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceWithheld;

impl SourceWithheld {
    /// The wire code.
    pub fn code(self) -> &'static str {
        "forbidden"
    }

    /// The wire reason.
    pub fn reason(self) -> &'static str {
        "policy"
    }
}

/// What a policed read returns: the readable fields and the matrix
/// version applied. It says nothing about what was withheld.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldReadResult<T> {
    /// The matrix version the decision applied.
    pub matrix_version: &'static str,
    /// The readable fields, in input order.
    pub fields: Vec<T>,
}

/// Apply the §7 policy to one source's fields. A reader who cannot read
/// the work is refused the whole source. Otherwise each withheld field
/// is dropped, not redacted, so the result is the same as if the field
/// had never existed.
pub fn read_fields<'f, T>(
    reader: &FieldReader<'_>,
    purpose: ReadPurpose,
    fields: impl IntoIterator<Item = (ReadField<'f>, T)>,
) -> Result<FieldReadResult<T>, SourceWithheld> {
    if !reader.can_read_work {
        return Err(SourceWithheld);
    }
    let fields = fields
        .into_iter()
        .filter(|(field, _)| {
            decide_field_read(reader, purpose, field) == FieldReadDisposition::Readable
        })
        .map(|(_, value)| value)
        .collect();
    Ok(FieldReadResult {
        matrix_version: FIELD_AUTHORITY_SCHEMA_VERSION,
        fields,
    })
}

// ---- AUTH-01 §11: audit-only migration stage ----

/// Where one writer stands in the §11 migration. Writers switch to
/// [`WriterStage::Enforce`] one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriterStage {
    /// Record the decision next to what the writer did; refuse nothing.
    AuditOnly,
    /// Act on the decision.
    Enforce,
}

impl WriterStage {
    /// Rollback always returns a writer to audit only. It adds no
    /// authority: an audit-only gate carries no write target.
    pub fn rollback(self) -> Self {
        WriterStage::AuditOnly
    }
}

/// What the writer does after the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldWriteGate {
    /// Audit only: the writer carries on exactly as it does today. This
    /// carries no target, so the audit never adds a write the writer
    /// would not already have made.
    Unchanged,
    /// Enforcing: the decision's own outcome.
    Decided(FieldWriteDisposition),
}

/// The record a writer keeps next to what it did (§11 stage 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldWriteAudit {
    /// The matrix version the decision applied.
    pub matrix_version: &'static str,
    /// The writer this record is for.
    pub writer: String,
    /// The writer's stage when it ran.
    pub stage: WriterStage,
    /// What the decision returned.
    pub would: FieldWriteDisposition,
    /// What the writer was told to do.
    pub gate: FieldWriteGate,
}

impl FieldWriteAudit {
    /// The §10 code the decision refused with, if it refused.
    pub fn would_refuse(&self) -> Option<&'static str> {
        match &self.would {
            FieldWriteDisposition::Refused(refusal) => Some(refusal.code()),
            _ => None,
        }
    }
}

/// Run the AUTH-01 decision for one writer at its migration stage.
pub fn gate_field_write(
    writer: &str,
    stage: WriterStage,
    policy: &FieldWritePolicy<'_>,
    request: &FieldWriteRequest<'_>,
) -> FieldWriteAudit {
    let decision = decide_field_write(policy, request);
    let gate = match stage {
        WriterStage::AuditOnly => FieldWriteGate::Unchanged,
        WriterStage::Enforce => FieldWriteGate::Decided(decision.disposition.clone()),
    };
    FieldWriteAudit {
        matrix_version: decision.matrix_version,
        writer: writer.to_string(),
        stage,
        would: decision.disposition,
        gate,
    }
}

/// Why a writer may not switch to enforce yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnforcementNotReady {
    /// No audit-only record for this writer under the current matrix.
    NoAudit,
    /// Refusal codes the audit shows that nobody has explained, sorted.
    Unexplained(Vec<&'static str>),
}

/// Whether one writer's audit supports switching it to enforce (§11):
/// once the audit shows no unexplained refusal. Only that writer's
/// audit-only records under the current matrix version count, and an
/// empty audit is no evidence.
pub fn enforcement_readiness(
    writer: &str,
    audits: &[FieldWriteAudit],
    explained: &[&str],
) -> Result<(), EnforcementNotReady> {
    let evidence: Vec<&FieldWriteAudit> = audits
        .iter()
        .filter(|audit| {
            audit.writer == writer
                && audit.stage == WriterStage::AuditOnly
                && audit.matrix_version == FIELD_AUTHORITY_SCHEMA_VERSION
        })
        .collect();
    if evidence.is_empty() {
        return Err(EnforcementNotReady::NoAudit);
    }
    let mut unexplained: Vec<&'static str> = evidence
        .iter()
        .filter_map(|audit| audit.would_refuse())
        .filter(|code| !explained.contains(code))
        .collect();
    unexplained.sort_unstable();
    unexplained.dedup();
    if unexplained.is_empty() {
        Ok(())
    } else {
        Err(EnforcementNotReady::Unexplained(unexplained))
    }
}

/// The exact start marker of a Fleet-managed body section.
pub const SECTION_START: &str = "<!-- fleet:managed-section:start -->";
/// The exact end marker of a Fleet-managed body section.
pub const SECTION_END: &str = "<!-- fleet:managed-section:end -->";

/// Whether the target API/adapter has a *verified* conditional
/// write (compare-and-swap) for body updates. Verification means
/// evidence against the documented API contract, not a pre-read
/// comparison performed by the caller.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConditionalWriteCapability {
    /// No conditional-write capability has been proven. This is
    /// the state of the documented GitHub body update contract
    /// today, and the default for every new target.
    #[default]
    Unverified,
    /// A conditional write was proven; `evidence` names the proof
    /// (contract citation or capability test run) so the claim is
    /// auditable rather than asserted.
    Verified {
        /// What established the capability.
        evidence: String,
    },
}

impl ConditionalWriteCapability {
    /// True only for a proven capability with recorded evidence.
    pub fn is_verified(&self) -> bool {
        match self {
            ConditionalWriteCapability::Verified { evidence } => !evidence.trim().is_empty(),
            ConditionalWriteCapability::Unverified => false,
        }
    }
}

/// The separate, explicit approval that alone can enable the
/// weaker best-effort mode. It is not a capability and never
/// upgrades the guarantee: it only acknowledges the risk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestEffortOptIn {
    /// Who approved best-effort mode (an owner identity, recorded
    /// so the approval is attributable).
    pub approved_by: String,
    /// The approval must explicitly acknowledge that a human edit
    /// in the read/PATCH gap can be clobbered. Anything less is
    /// not an opt-in.
    pub acknowledges_human_clobber_risk: bool,
}

impl BestEffortOptIn {
    /// An opt-in counts only with an attributable approver and an
    /// explicit human-clobber-risk acknowledgment.
    pub fn is_valid(&self) -> bool {
        self.acknowledges_human_clobber_risk && !self.approved_by.trim().is_empty()
    }
}

/// The honest guarantee a planned update carries. Callers must
/// surface this label as-is; in particular the no-CAS variants
/// must never be relabelled as optimistic locking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guarantee {
    /// No update may be attempted at all.
    Unsupported,
    /// Best-effort marked-section update under an explicit opt-in:
    /// outside-section bytes are preserved exactly and the section
    /// is baseline-checked, but a human edit in the read/PATCH gap
    /// can still be clobbered. The race is disclosed, not hidden.
    BestEffortNoCas,
    /// The API/adapter proved a conditional write; the update is
    /// applied only if the remote value still matches the
    /// baseline the plan was made against.
    VerifiedConditionalWrite,
}

impl Guarantee {
    /// The user-facing label for this guarantee.
    pub fn label(&self) -> &'static str {
        match self {
            Guarantee::Unsupported => "unsupported",
            Guarantee::BestEffortNoCas => "best-effort (no CAS; human-clobber race disclosed)",
            Guarantee::VerifiedConditionalWrite => "verified conditional write",
        }
    }
}

/// A body split at its managed-section markers. All three parts
/// are exact slices of the original body: concatenating
/// `outside_prefix + SECTION_START + section + SECTION_END +
/// outside_suffix` reproduces the body byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBody {
    /// Bytes before the start marker, preserved exactly.
    pub outside_prefix: String,
    /// Bytes between the markers (the managed section itself).
    pub section: String,
    /// Bytes after the end marker, preserved exactly.
    pub outside_suffix: String,
}

impl ParsedBody {
    /// Reassemble a body with `new_section` in place of the
    /// current section, preserving outside bytes exactly.
    pub fn with_section(&self, new_section: &str) -> String {
        let mut out = String::with_capacity(
            self.outside_prefix.len()
                + SECTION_START.len()
                + new_section.len()
                + SECTION_END.len()
                + self.outside_suffix.len(),
        );
        out.push_str(&self.outside_prefix);
        out.push_str(SECTION_START);
        out.push_str(new_section);
        out.push_str(SECTION_END);
        out.push_str(&self.outside_suffix);
        out
    }
}

/// Why a body has no well-formed managed section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MalformedMarkers {
    /// No start marker.
    MissingStart,
    /// No end marker.
    MissingEnd,
    /// More than one start or end marker: the managed section is
    /// ambiguous and must not be guessed at.
    DuplicateMarkers,
    /// The end marker precedes the start marker.
    EndBeforeStart,
}

/// Split `body` at its managed-section markers. Refuses anything
/// but exactly one start marker followed by exactly one end
/// marker: a malformed section is a conflict to surface, never a
/// shape to repair silently.
pub fn parse_managed_section(body: &str) -> Result<ParsedBody, MalformedMarkers> {
    let starts: Vec<usize> = body.match_indices(SECTION_START).map(|(i, _)| i).collect();
    let ends: Vec<usize> = body.match_indices(SECTION_END).map(|(i, _)| i).collect();
    if starts.len() > 1 || ends.len() > 1 {
        return Err(MalformedMarkers::DuplicateMarkers);
    }
    let start = starts
        .first()
        .copied()
        .ok_or(MalformedMarkers::MissingStart)?;
    let end = ends.first().copied().ok_or(MalformedMarkers::MissingEnd)?;
    if end < start {
        return Err(MalformedMarkers::EndBeforeStart);
    }
    Ok(ParsedBody {
        outside_prefix: body[..start].to_string(),
        section: body[start + SECTION_START.len()..end].to_string(),
        outside_suffix: body[end + SECTION_END.len()..].to_string(),
    })
}

/// Why an update was not planned. Every variant is non-mutating:
/// the remote body stays exactly as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Default state: no verified conditional-write capability
    /// and no valid best-effort opt-in. The update is unsupported,
    /// not merely risky.
    DeniedUnsupported,
    /// The baseline or current body has no well-formed managed
    /// section.
    MalformedMarkers(MalformedMarkers),
    /// Bytes outside the managed section differ from the baseline
    /// snapshot. The update would have to reason about content it
    /// does not own, so it refuses.
    OutsideBytesAltered,
    /// The section itself changed since the baseline snapshot —
    /// a concurrent edit (human or Fleet) landed in the gap.
    ConcurrentEdit,
}

/// An update an adapter may apply: the full replacement body
/// (outside bytes preserved exactly from the *current* body,
/// which was verified equal to the baseline outside the section)
/// and the honest guarantee it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedUpdate {
    /// Full body to send, with the new section in place.
    pub body: String,
    /// The guarantee this update actually has.
    pub guarantee: Guarantee,
}

/// Decide whether a managed body section update may proceed, and
/// plan it if so.
///
/// Order is deliberate: the capability gate comes first, so an
/// unsupported target is denied even against a raced or malformed
/// body — the denial is about the guarantee, not the input. Only
/// a verified capability or a valid best-effort opt-in reaches
/// the structural checks (markers, outside bytes, concurrent
/// edit), each of which refuses without planning a mutation.
pub fn plan_update(
    capability: &ConditionalWriteCapability,
    best_effort_opt_in: Option<&BestEffortOptIn>,
    baseline_body: &str,
    current_body: &str,
    new_section: &str,
) -> Result<PlannedUpdate, Refusal> {
    let guarantee = if capability.is_verified() {
        Guarantee::VerifiedConditionalWrite
    } else if best_effort_opt_in.is_some_and(BestEffortOptIn::is_valid) {
        Guarantee::BestEffortNoCas
    } else {
        return Err(Refusal::DeniedUnsupported);
    };
    let baseline = parse_managed_section(baseline_body).map_err(Refusal::MalformedMarkers)?;
    let current = parse_managed_section(current_body).map_err(Refusal::MalformedMarkers)?;
    if current.outside_prefix != baseline.outside_prefix
        || current.outside_suffix != baseline.outside_suffix
    {
        return Err(Refusal::OutsideBytesAltered);
    }
    if current.section != baseline.section {
        return Err(Refusal::ConcurrentEdit);
    }
    // Replacement text must not introduce a second managed boundary.
    // Otherwise a successful plan would produce a body that cannot be
    // parsed or reconciled on the next update.
    if new_section.contains(SECTION_START) || new_section.contains(SECTION_END) {
        return Err(Refusal::MalformedMarkers(
            MalformedMarkers::DuplicateMarkers,
        ));
    }
    Ok(PlannedUpdate {
        body: current.with_section(new_section),
        guarantee,
    })
}

/// What a PATCH whose acknowledgment was lost to a timeout means.
/// The write may or may not have applied; claiming either without
/// a re-read would be inventing an outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutResolution {
    /// The re-read body carries the intended section and the
    /// baseline's outside bytes: the PATCH did apply.
    Applied,
    /// The re-read body is still exactly the baseline: the PATCH
    /// did not apply, and a fresh plan may be made against it.
    NotApplied,
    /// The re-read body differs from both: someone else edited
    /// the body in the gap. Surface a conflict; do not retry over
    /// their edit.
    Diverged,
    /// No re-read is available yet: the outcome is still unknown
    /// and no retry is sound.
    StillUnknown,
}

/// Reconcile a timed-out PATCH by re-reading. `current_body` is
/// the freshly read body, or `None` if the re-read has not
/// happened — in which case the resolution stays unknown.
pub fn reconcile_after_patch_timeout(
    baseline_body: &str,
    intended_section: &str,
    current_body: Option<&str>,
) -> TimeoutResolution {
    let Some(current_body) = current_body else {
        return TimeoutResolution::StillUnknown;
    };
    let Ok(baseline) = parse_managed_section(baseline_body) else {
        return TimeoutResolution::Diverged;
    };
    let Ok(current) = parse_managed_section(current_body) else {
        return TimeoutResolution::Diverged;
    };
    if current.outside_prefix != baseline.outside_prefix
        || current.outside_suffix != baseline.outside_suffix
    {
        return TimeoutResolution::Diverged;
    }
    if current.section == intended_section {
        TimeoutResolution::Applied
    } else if current.section == baseline.section {
        TimeoutResolution::NotApplied
    } else {
        TimeoutResolution::Diverged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> super::super::contracts::AuthenticatedPrincipal {
        super::super::contracts::AuthenticatedPrincipal {
            principal_ref: "agent".into(),
            capabilities: vec!["*".into(), "priority.write".into()],
        }
    }

    fn request(
        principal: &super::super::contracts::AuthenticatedPrincipal,
    ) -> FieldOwnershipRequest<'_> {
        FieldOwnershipRequest {
            principal: Some(principal),
            operation_id: Some("op-1"),
            field_class: Some(FieldClass::ProjectField),
            at_creation: false,
            dry_run: false,
        }
    }

    /// Oracle: AUTH-01 §6: a full capability list cannot replace the
    /// configured sole-writer identity; missing policy fails closed too.
    #[test]
    fn pmo_auth_rejects_unscoped_project_write() {
        let agent = agent();
        for writer in [None, Some(""), Some("   "), Some("pm-orchestrator")] {
            let decision = check_field_ownership(
                &FieldOwnershipPolicy {
                    project_writer_principal_ref: writer,
                },
                &request(&agent),
            );
            assert_eq!(decision.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
            assert_eq!(
                decision.disposition,
                OwnershipDisposition::Refused(OwnershipRefusal::ProjectSoleWriter)
            );
        }
        let decision = check_field_ownership(
            &FieldOwnershipPolicy {
                project_writer_principal_ref: Some("agent"),
            },
            &request(&agent),
        );
        assert_eq!(
            decision.disposition,
            OwnershipDisposition::RequiresAuthorization
        );
    }

    /// Oracle: AUTH-01 §5 first failure wins for routed/provenance fields too.
    #[test]
    fn pmo_auth_missing_operation_id_precedes_ownership() {
        let agent = agent();
        let policy = FieldOwnershipPolicy {
            project_writer_principal_ref: Some("sole"),
        };
        for field_class in [
            FieldClass::FleetLifecycle,
            FieldClass::FleetPriority,
            FieldClass::FleetRelation,
            FieldClass::GitHubManagedSection,
            FieldClass::GitHubManagedComment,
            FieldClass::CreationProvenance,
            FieldClass::ProjectField,
        ] {
            let mut req = request(&agent);
            req.field_class = Some(field_class);
            req.operation_id = None;
            let decision = check_field_ownership(&policy, &req);
            assert_eq!(decision.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
            assert_eq!(
                decision.disposition,
                OwnershipDisposition::Refused(OwnershipRefusal::OperationIdRequired)
            );
        }
        for principal_ref in ["", "  "] {
            let principal = super::super::contracts::AuthenticatedPrincipal {
                principal_ref: principal_ref.into(),
                capabilities: vec![],
            };
            assert_eq!(
                check_field_ownership(&policy, &request(&principal)).disposition,
                OwnershipDisposition::Refused(OwnershipRefusal::Unauthenticated)
            );
        }
        for principal_ref in ["Sole", " sole", "sole "] {
            let principal = super::super::contracts::AuthenticatedPrincipal {
                principal_ref: principal_ref.into(),
                capabilities: vec![],
            };
            assert_eq!(
                check_field_ownership(&policy, &request(&principal)).disposition,
                OwnershipDisposition::Refused(OwnershipRefusal::ProjectSoleWriter)
            );
        }
        for (refusal, code) in [
            (OwnershipRefusal::Unauthenticated, "UNAUTHENTICATED"),
            (
                OwnershipRefusal::OperationIdRequired,
                "OPERATION_ID_REQUIRED",
            ),
            (OwnershipRefusal::FieldUnclassified, "FIELD_UNCLASSIFIED"),
            (
                OwnershipRefusal::ProvenanceWriteOnce,
                "PROVENANCE_WRITE_ONCE",
            ),
            (OwnershipRefusal::ProjectSoleWriter, "PROJECT_SOLE_WRITER"),
        ] {
            assert_eq!(refusal.code(), code);
        }
    }

    /// Oracle: AUTH-01 §3 routes, never authorizes, priority writes;
    /// PRI-01 must still fail closed without a current owner policy.
    #[test]
    fn pmo_auth_protected_priority_requires_owner_policy() {
        use super::super::contracts::WorkRef;
        use super::super::priority::{
            PriorityError, PriorityField, PriorityWrite, WriteSource, check_priority_write,
        };
        let agent = agent();
        let mut req = request(&agent);
        req.field_class = Some(FieldClass::FleetPriority);
        let policy = FieldOwnershipPolicy {
            project_writer_principal_ref: None,
        };
        assert_eq!(
            check_field_ownership(&policy, &req).disposition,
            OwnershipDisposition::Routed(FieldOwner::Priority)
        );
        // Even a claimed owner source is not a policy or authenticated owner.
        for source in [WriteSource::ManualWrite, WriteSource::OwnerAction] {
            let write = PriorityWrite {
                work: WorkRef {
                    authority_id: "fleet".into(),
                    work_id: "1".into(),
                },
                owner_policy_ref: None,
                source,
                field: PriorityField::Membership,
            };
            assert_eq!(
                check_priority_write(&write, None, None, Some(&agent)),
                Err(PriorityError::OwnerPolicyUnavailable)
            );
        }
    }

    /// Oracle: AUTH-01 §5 first failure wins. Exhaust the finite model
    /// across authentication, operation ID, classification and dry-run.
    #[test]
    fn pmo_auth_ownership_refusal_order_model() {
        let agent = agent();
        let policy = FieldOwnershipPolicy {
            project_writer_principal_ref: None,
        };
        for authenticated in [false, true] {
            for operation_id in [None, Some(""), Some("  "), Some("op")] {
                for field_class in [None, Some(FieldClass::ProjectField)] {
                    for dry_run in [false, true] {
                        let req = FieldOwnershipRequest {
                            principal: authenticated.then_some(&agent),
                            operation_id,
                            field_class,
                            at_creation: false,
                            dry_run,
                        };
                        let expected = if !authenticated {
                            OwnershipRefusal::Unauthenticated
                        } else if !dry_run && operation_id.unwrap_or("").trim().is_empty() {
                            OwnershipRefusal::OperationIdRequired
                        } else if field_class.is_none() {
                            OwnershipRefusal::FieldUnclassified
                        } else {
                            OwnershipRefusal::ProjectSoleWriter
                        };
                        assert_eq!(
                            check_field_ownership(&policy, &req).disposition,
                            OwnershipDisposition::Refused(expected)
                        );
                    }
                }
            }
        }
    }

    /// Oracle: AUTH-01 §3 ownership table. Every class is represented;
    /// neither routing nor passing preflight yields a mutation permit.
    #[test]
    fn pmo_auth_ownership_closed_matrix() {
        use FieldClass::*;
        use OwnershipDisposition::*;
        let rows = [
            (FleetDescriptive, RequiresAuthorization),
            (FleetLifecycle, Routed(FieldOwner::Lifecycle)),
            (FleetPriority, Routed(FieldOwner::Priority)),
            (FleetRelation, Routed(FieldOwner::Relations)),
            (FleetNote, RequiresAuthorization),
            (PublicStatusReason, RequiresAuthorization),
            (
                CreationProvenance,
                Refused(OwnershipRefusal::ProvenanceWriteOnce),
            ),
            (GitHubResource, RequiresAuthorization),
            (GitHubManagedSection, Routed(FieldOwner::ManagedSection)),
            (GitHubManagedComment, Routed(FieldOwner::ManagedComment)),
            (ProjectField, Refused(OwnershipRefusal::ProjectSoleWriter)),
        ];
        let agent = agent();
        let policy = FieldOwnershipPolicy {
            project_writer_principal_ref: None,
        };
        for (field, expected) in rows {
            for dry_run in [false, true] {
                let mut req = request(&agent);
                req.field_class = Some(field);
                req.dry_run = dry_run;
                let decision = check_field_ownership(&policy, &req);
                assert_eq!(decision.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
                assert_eq!(decision.disposition, expected);
            }
        }
        let mut req = request(&agent);
        req.field_class = Some(CreationProvenance);
        req.at_creation = true;
        assert_eq!(
            check_field_ownership(&policy, &req).disposition,
            RequiresAuthorization
        );
    }

    // ---- AUTH-01 §5 steps 5–11: decide_field_write ----

    use super::super::contracts::{FieldEffectKind, ReasonCode};
    use super::super::journal::JournalVisibility;
    use super::super::operations::AuthorizationError;

    const REGISTRY: &[&str] = &["blocked", "waiting_on_review", "in_progress"];

    fn resolved(kind: ResourceKind, remote_id: &str) -> ResolvedRef {
        ResolvedRef {
            provider: "github".into(),
            host: "github.com".into(),
            repository_id: "R_1".into(),
            kind,
            remote_id: remote_id.into(),
        }
    }

    fn write_policy(writer: Option<&str>) -> FieldWritePolicy<'_> {
        FieldWritePolicy {
            ownership: FieldOwnershipPolicy {
                project_writer_principal_ref: writer,
            },
            status_reason_registry: REGISTRY,
        }
    }

    /// A request that passes every step for a Fleet descriptive field.
    fn write<'a>(
        principal: &'a super::super::contracts::AuthenticatedPrincipal,
        field_class: FieldClass,
        candidates: &'a [ResolvedRef],
    ) -> FieldWriteRequest<'a> {
        FieldWriteRequest {
            ownership: FieldOwnershipRequest {
                principal: Some(principal),
                operation_id: Some("op-1"),
                field_class: Some(field_class),
                at_creation: false,
                dry_run: false,
            },
            grant: Ok(()),
            source_floor_met: true,
            resource_candidates: candidates,
            expected_version: Some("v7"),
            current_version: Some("v7"),
            reason: ReasonCode::ManualExactUrgency,
            effect: FieldEffectKind::Base,
            visibility: JournalVisibility::Private,
            status_reason_value: None,
            high_impact: false,
            preview_digest: "",
            confirmation: None,
        }
    }

    fn disposition(
        policy: &FieldWritePolicy<'_>,
        req: &FieldWriteRequest<'_>,
    ) -> FieldWriteDisposition {
        let decision = decide_field_write(policy, req);
        assert_eq!(decision.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
        decision.disposition
    }

    fn refused(refusal: FieldWriteRefusal) -> FieldWriteDisposition {
        FieldWriteDisposition::Refused(refusal)
    }

    /// Oracle: AUTH-01 §3 consequence 1. An allowed queue title write has
    /// exactly one target, the queue row, even when the caller also holds a
    /// resolved ref to the PR the title was seeded from.
    #[test]
    fn pmo_auth_queue_title_does_not_mutate_pr_title() {
        let agent = agent();
        let policy = write_policy(None);
        let pr = [resolved(ResourceKind::PullRequest, "42")];
        for candidates in [&[][..], &pr[..]] {
            assert_eq!(
                disposition(
                    &policy,
                    &write(&agent, FieldClass::FleetDescriptive, candidates)
                ),
                FieldWriteDisposition::Allowed(WriteTarget::FleetRow)
            );
        }
        // Renaming the PR is its own github_resource write, with its own target.
        assert_eq!(
            disposition(&policy, &write(&agent, FieldClass::GitHubResource, &pr)),
            FieldWriteDisposition::Allowed(WriteTarget::GitHub(pr[0].clone()))
        );
    }

    /// Oracle: AUTH-01 §6. A bare number resolves to nothing and an
    /// issue-or-PR ref resolves to two candidates; both fail at step 7,
    /// before any version is compared.
    #[test]
    fn pmo_auth_ambiguous_github_ref_refused() {
        let agent = agent();
        let both = [
            resolved(ResourceKind::Issue, "42"),
            resolved(ResourceKind::PullRequest, "42"),
        ];
        for writer in [None, Some("agent")] {
            let policy = write_policy(writer);
            for class in [FieldClass::GitHubResource, FieldClass::ProjectField] {
                if class == FieldClass::ProjectField && writer.is_none() {
                    continue;
                }
                for candidates in [&[][..], &both[..]] {
                    let mut req = write(&agent, class, candidates);
                    req.current_version = Some("moved");
                    assert_eq!(
                        disposition(&policy, &req),
                        refused(FieldWriteRefusal::AmbiguousResourceRef)
                    );
                }
            }
        }
        let one = [resolved(ResourceKind::Issue, "42")];
        assert_eq!(
            disposition(
                &write_policy(Some("agent")),
                &write(&agent, FieldClass::ProjectField, &one)
            ),
            FieldWriteDisposition::Allowed(WriteTarget::Project(one[0].clone()))
        );
    }

    /// Oracle: AUTH-01 §5 step 8. A missing version is a conflict, never
    /// "latest wins"; GitHub and Project fields report a stale external
    /// revision, Fleet fields a row version conflict.
    #[test]
    fn pmo_auth_stale_external_revision_refused() {
        let agent = agent();
        let policy = write_policy(None);
        let one = [resolved(ResourceKind::Issue, "42")];
        for (expected, current) in [
            (Some("r1"), Some("r2")),
            (None, Some("r2")),
            (Some("r1"), None),
            (None, None),
            (Some(""), Some("")),
        ] {
            let mut req = write(&agent, FieldClass::GitHubResource, &one);
            req.expected_version = expected;
            req.current_version = current;
            assert_eq!(
                disposition(&policy, &req),
                refused(FieldWriteRefusal::ExternalRevisionStale {
                    current: current.map(str::to_string)
                })
            );
            let mut req = write(&agent, FieldClass::FleetDescriptive, &[]);
            req.expected_version = expected;
            req.current_version = current;
            assert_eq!(
                disposition(&policy, &req),
                refused(FieldWriteRefusal::VersionConflict {
                    current: current.map(str::to_string)
                })
            );
        }
    }

    /// Oracle: AUTH-01 §6 "status reason leaks note". The status reason has
    /// no text input: note text offered as a status value is refused, and
    /// neither the decision nor its wire code carries any of the text.
    #[test]
    fn pmo_auth_status_reason_never_carries_note_text() {
        let agent = agent();
        let policy = write_policy(None);
        let note = "private: waiting on the landlord's lawyer";
        for value in [
            Some(note),
            None,
            Some(""),
            Some("Blocked"),
            Some("blocked "),
        ] {
            let mut req = write(&agent, FieldClass::PublicStatusReason, &[]);
            req.status_reason_value = value;
            req.visibility = JournalVisibility::PublicProjection;
            let decision = decide_field_write(&policy, &req);
            assert_eq!(
                decision.disposition,
                refused(FieldWriteRefusal::VisibilityViolation)
            );
            assert!(!format!("{decision:?}").contains("landlord"));
            assert_eq!(
                FieldWriteRefusal::VisibilityViolation.code(),
                "VISIBILITY_VIOLATION"
            );
        }
        let mut req = write(&agent, FieldClass::PublicStatusReason, &[]);
        req.status_reason_value = Some("blocked");
        assert_eq!(
            disposition(&policy, &req),
            FieldWriteDisposition::Allowed(WriteTarget::FleetRow)
        );
        // A note may only be written private.
        for visibility in [
            JournalVisibility::Internal,
            JournalVisibility::PublicProjection,
        ] {
            let mut req = write(&agent, FieldClass::FleetNote, &[]);
            req.visibility = visibility;
            assert_eq!(
                disposition(&policy, &req),
                refused(FieldWriteRefusal::VisibilityViolation)
            );
        }
        assert_eq!(
            disposition(&policy, &write(&agent, FieldClass::FleetNote, &[])),
            FieldWriteDisposition::Allowed(WriteTarget::PrivateJournal)
        );
    }

    /// Oracle: AUTH-01 §5 step 2 holds through the full decision.
    #[test]
    fn pmo_auth_missing_operation_id_refused() {
        let agent = agent();
        let policy = write_policy(None);
        for operation_id in [None, Some(""), Some("  ")] {
            let mut req = write(&agent, FieldClass::FleetDescriptive, &[]);
            req.ownership.operation_id = operation_id;
            assert_eq!(
                disposition(&policy, &req),
                refused(FieldWriteRefusal::Ownership(
                    OwnershipRefusal::OperationIdRequired
                ))
            );
        }
    }

    /// Oracle: AUTH-01 §3. An unknown field is never a free-form Fleet field.
    #[test]
    fn pmo_auth_unclassified_field_refused() {
        let agent = agent();
        let mut req = write(&agent, FieldClass::FleetDescriptive, &[]);
        req.ownership.field_class = None;
        assert_eq!(
            disposition(&write_policy(None), &req),
            refused(FieldWriteRefusal::Ownership(
                OwnershipRefusal::FieldUnclassified
            ))
        );
    }

    /// Oracle: AUTH-01 §3. Provenance is written once, at creation.
    #[test]
    fn pmo_auth_creation_provenance_write_once() {
        let agent = agent();
        let policy = write_policy(None);
        let mut req = write(&agent, FieldClass::CreationProvenance, &[]);
        assert_eq!(
            disposition(&policy, &req),
            refused(FieldWriteRefusal::Ownership(
                OwnershipRefusal::ProvenanceWriteOnce
            ))
        );
        req.ownership.at_creation = true;
        assert_eq!(
            disposition(&policy, &req),
            FieldWriteDisposition::Allowed(WriteTarget::FleetRow)
        );
    }

    /// Oracle: AUTH-01 §3 consequence 2. Routed is not allowed, whatever
    /// grant the caller holds.
    #[test]
    fn pmo_auth_routed_classes_are_never_allowed() {
        let agent = agent();
        let policy = write_policy(Some("agent"));
        for (class, owner) in [
            (FieldClass::FleetLifecycle, FieldOwner::Lifecycle),
            (FieldClass::FleetPriority, FieldOwner::Priority),
            (FieldClass::FleetRelation, FieldOwner::Relations),
            (FieldClass::GitHubManagedSection, FieldOwner::ManagedSection),
            (FieldClass::GitHubManagedComment, FieldOwner::ManagedComment),
        ] {
            assert_eq!(
                disposition(&policy, &write(&agent, class, &[])),
                FieldWriteDisposition::Routed(owner)
            );
        }
    }

    /// Oracle: AUTH-01 §5. Exhaust steps 5–10 over a finite model: the
    /// refusal is always the earliest failing step, and a request with no
    /// failure is allowed on exactly one target.
    #[test]
    fn pmo_auth_refusal_order_is_most_basic_first() {
        let agent = agent();
        let policy = write_policy(None);
        let one = [resolved(ResourceKind::Issue, "9")];
        let both = [
            resolved(ResourceKind::Issue, "9"),
            resolved(ResourceKind::PullRequest, "9"),
        ];
        for grant_ok in [false, true] {
            for floor in [false, true] {
                for ref_ok in [false, true] {
                    for version_ok in [false, true] {
                        for effect_ok in [false, true] {
                            let candidates: &[ResolvedRef] = if ref_ok { &one } else { &both };
                            let mut req = write(&agent, FieldClass::GitHubResource, candidates);
                            if !grant_ok {
                                req.grant = Err(AuthorizationError::VerbDenied);
                            }
                            req.source_floor_met = floor;
                            if !version_ok {
                                req.current_version = Some("v8");
                            }
                            if !effect_ok {
                                req.reason = ReasonCode::ProjectionEcho;
                            }
                            let expected = if !grant_ok {
                                refused(FieldWriteRefusal::GrantMissing(
                                    AuthorizationError::VerbDenied,
                                ))
                            } else if !floor {
                                refused(FieldWriteRefusal::FloorNotMet)
                            } else if !ref_ok {
                                refused(FieldWriteRefusal::AmbiguousResourceRef)
                            } else if !version_ok {
                                refused(FieldWriteRefusal::ExternalRevisionStale {
                                    current: Some("v8".into()),
                                })
                            } else if !effect_ok {
                                refused(FieldWriteRefusal::EffectNotPermitted)
                            } else {
                                FieldWriteDisposition::Allowed(WriteTarget::GitHub(one[0].clone()))
                            };
                            assert_eq!(disposition(&policy, &req), expected);
                        }
                    }
                }
            }
        }
        // Step 9 before step 10, on a class that has a visibility rule.
        let mut req = write(&agent, FieldClass::FleetNote, &[]);
        req.reason = ReasonCode::ProjectionEcho;
        req.visibility = JournalVisibility::PublicProjection;
        assert_eq!(
            disposition(&policy, &req),
            refused(FieldWriteRefusal::EffectNotPermitted)
        );
        // Steps 1–4 come before the grant: an unauthenticated request with
        // no grant reports UNAUTHENTICATED.
        let mut req = write(&agent, FieldClass::FleetDescriptive, &[]);
        req.ownership.principal = None;
        req.grant = Err(AuthorizationError::NoGrant);
        req.source_floor_met = false;
        assert_eq!(
            disposition(&policy, &req),
            refused(FieldWriteRefusal::Ownership(
                OwnershipRefusal::Unauthenticated
            ))
        );
        for (refusal, code) in [
            (
                FieldWriteRefusal::GrantMissing(AuthorizationError::ResourceDenied),
                "GRANT_MISSING",
            ),
            (FieldWriteRefusal::FloorNotMet, "FLOOR_NOT_MET"),
            (
                FieldWriteRefusal::AmbiguousResourceRef,
                "AMBIGUOUS_RESOURCE_REF",
            ),
            (
                FieldWriteRefusal::VersionConflict { current: None },
                "VERSION_CONFLICT",
            ),
            (
                FieldWriteRefusal::ExternalRevisionStale { current: None },
                "EXTERNAL_REVISION_STALE",
            ),
            (
                FieldWriteRefusal::EffectNotPermitted,
                "EFFECT_NOT_PERMITTED",
            ),
            (
                FieldWriteRefusal::VisibilityViolation,
                "VISIBILITY_VIOLATION",
            ),
            (
                FieldWriteRefusal::Ownership(OwnershipRefusal::ProjectSoleWriter),
                "PROJECT_SOLE_WRITER",
            ),
        ] {
            assert_eq!(refusal.code(), code);
        }
    }

    /// Oracle: AUTH-01 §5. A dry run runs every step and returns what the
    /// real request would; the decision is pure, so repeating it is equal.
    #[test]
    fn pmo_auth_dry_run_has_no_effect() {
        let agent = agent();
        let policy = write_policy(None);
        let one = [resolved(ResourceKind::Issue, "42")];
        for class in [
            FieldClass::FleetDescriptive,
            FieldClass::FleetNote,
            FieldClass::GitHubResource,
            FieldClass::ProjectField,
        ] {
            for stale in [false, true] {
                let mut real = write(&agent, class, &one);
                if stale {
                    real.current_version = Some("other");
                }
                let mut dry = write(&agent, class, &one);
                dry.ownership.dry_run = true;
                dry.ownership.operation_id = None;
                dry.current_version = real.current_version;
                let first = decide_field_write(&policy, &dry);
                assert_eq!(first, decide_field_write(&policy, &dry));
                assert_eq!(first, decide_field_write(&policy, &real));
            }
        }
    }

    /// Oracle: AUTH-01 §8. A high-impact write is confirmed only by a
    /// confirmation bound to the same operation id and preview digest.
    #[test]
    fn pmo_auth_high_impact_write_requires_bound_confirmation() {
        let agent = agent();
        let policy = write_policy(None);
        let one = [resolved(ResourceKind::Issue, "42")];
        let required = FieldWriteDisposition::ConfirmationRequired {
            preview_digest: "sha256:preview".into(),
        };
        for confirmation in [
            None,
            Some(FieldWriteConfirmation {
                operation_id: "op-2",
                preview_digest: "sha256:preview",
            }),
            Some(FieldWriteConfirmation {
                operation_id: "op-1",
                preview_digest: "sha256:other",
            }),
        ] {
            let mut req = write(&agent, FieldClass::GitHubResource, &one);
            req.high_impact = true;
            req.preview_digest = "sha256:preview";
            req.confirmation = confirmation;
            assert_eq!(disposition(&policy, &req), required);
        }
        let mut req = write(&agent, FieldClass::GitHubResource, &one);
        req.high_impact = true;
        req.preview_digest = "sha256:preview";
        req.confirmation = Some(FieldWriteConfirmation {
            operation_id: "op-1",
            preview_digest: "sha256:preview",
        });
        assert_eq!(
            disposition(&policy, &req),
            FieldWriteDisposition::Allowed(WriteTarget::GitHub(one[0].clone()))
        );
        // A refusal still comes before the confirmation step.
        req.source_floor_met = false;
        assert_eq!(
            disposition(&policy, &req),
            refused(FieldWriteRefusal::FloorNotMet)
        );
    }

    fn baseline_body() -> String {
        format!("human intro\n{SECTION_START}\nmanaged v1\n{SECTION_END}\nhuman outro\n")
    }

    fn verified() -> ConditionalWriteCapability {
        ConditionalWriteCapability::Verified {
            evidence: "capability test against the documented API contract".to_string(),
        }
    }

    /// Oracle for AUTH-04 (code#9431): a concurrent human edit
    /// lands between the GET and the PATCH. Without a verified
    /// conditional-write capability the update is unsupported /
    /// default-denied — the race is exactly the case the default
    /// exists for. With a verified capability the same race is a
    /// typed concurrent-edit conflict, and without the race the
    /// verified update plans cleanly.
    #[test]
    fn pmo_auth_managed_body_requires_verified_conditional_write_capability() {
        let baseline = baseline_body();
        // The concurrent human GET/PATCH race: the section changed
        // after our baseline snapshot was taken.
        let raced = baseline.replace("managed v1", "human edit in the gap");

        let denied = plan_update(
            &ConditionalWriteCapability::Unverified,
            None,
            &baseline,
            &raced,
            "\nmanaged v2\n",
        );
        assert_eq!(denied, Err(Refusal::DeniedUnsupported));
        assert_eq!(Guarantee::Unsupported.label(), "unsupported");

        // Even an unraced update is denied by default: unsupported
        // is the absence of a guarantee, not a property of the
        // input body.
        let denied_clean = plan_update(
            &ConditionalWriteCapability::Unverified,
            None,
            &baseline,
            &baseline,
            "\nmanaged v2\n",
        );
        assert_eq!(denied_clean, Err(Refusal::DeniedUnsupported));

        // Verified capability: the race surfaces as a conflict,
        // and the clean update plans with the verified guarantee.
        let conflict = plan_update(&verified(), None, &baseline, &raced, "\nmanaged v2\n");
        assert_eq!(conflict, Err(Refusal::ConcurrentEdit));
        let planned = plan_update(&verified(), None, &baseline, &baseline, "\nmanaged v2\n")
            .expect("verified capability with a clean baseline must plan");
        assert_eq!(planned.guarantee, Guarantee::VerifiedConditionalWrite);
        assert!(planned.body.contains("managed v2"));
    }

    #[test]
    fn outside_bytes_altered_refuses_even_with_verified_capability() {
        let baseline = baseline_body();
        let altered = baseline.replace("human outro", "human rewrote the outro");
        let refused = plan_update(&verified(), None, &baseline, &altered, "\nmanaged v2\n");
        assert_eq!(refused, Err(Refusal::OutsideBytesAltered));
    }

    #[test]
    fn malformed_markers_refuse_the_update() {
        let baseline = baseline_body();
        for body in [
            "no markers at all".to_string(),
            format!("only start {SECTION_START} section"),
            format!("only end section {SECTION_END}"),
            format!("{SECTION_END} backwards {SECTION_START}"),
            format!("{SECTION_START} one {SECTION_START} two {SECTION_END}"),
            format!("{SECTION_START} one {SECTION_END} two {SECTION_END}"),
        ] {
            let refused = plan_update(&verified(), None, &baseline, &body, "\nmanaged v2\n");
            assert!(
                matches!(refused, Err(Refusal::MalformedMarkers(_))),
                "body {body:?} must refuse as malformed, got {refused:?}"
            );
        }
    }

    #[test]
    fn best_effort_requires_explicit_opt_in_and_is_never_called_optimistic_locking() {
        let baseline = baseline_body();
        // An opt-in that does not acknowledge the human-clobber
        // risk, or names no approver, is not an opt-in.
        for opt_in in [
            BestEffortOptIn {
                approved_by: "owner".to_string(),
                acknowledges_human_clobber_risk: false,
            },
            BestEffortOptIn {
                approved_by: String::new(),
                acknowledges_human_clobber_risk: true,
            },
        ] {
            let denied = plan_update(
                &ConditionalWriteCapability::Unverified,
                Some(&opt_in),
                &baseline,
                &baseline,
                "\nmanaged v2\n",
            );
            assert_eq!(denied, Err(Refusal::DeniedUnsupported));
        }
        // A valid opt-in plans the update, labelled honestly.
        let opt_in = BestEffortOptIn {
            approved_by: "owner".to_string(),
            acknowledges_human_clobber_risk: true,
        };
        let planned = plan_update(
            &ConditionalWriteCapability::Unverified,
            Some(&opt_in),
            &baseline,
            &baseline,
            "\nmanaged v2\n",
        )
        .expect("valid opt-in must plan a best-effort update");
        assert_eq!(planned.guarantee, Guarantee::BestEffortNoCas);
        for guarantee in [
            Guarantee::Unsupported,
            Guarantee::BestEffortNoCas,
            Guarantee::VerifiedConditionalWrite,
        ] {
            assert!(
                !guarantee.label().contains("optimistic"),
                "no-CAS guarantees must never be labelled optimistic locking"
            );
        }
    }

    #[test]
    fn planned_update_preserves_outside_bytes_exactly() {
        let baseline = baseline_body();
        let planned = plan_update(&verified(), None, &baseline, &baseline, "\nmanaged v2\n")
            .expect("clean verified update must plan");
        assert_eq!(
            planned.body,
            format!("human intro\n{SECTION_START}\nmanaged v2\n{SECTION_END}\nhuman outro\n")
        );
    }

    /// Oracle for AUTH-04 marker integrity (#9208): a planned
    /// replacement section must be a section, not a second body.
    /// A section containing either managed marker would produce a
    /// body the module's own parser refuses, so the planner must
    /// refuse rather than hand the adapter an unparseable body.
    #[test]
    fn pmo_auth_planned_replacement_never_embeds_managed_markers() {
        let baseline = baseline_body();
        for new_section in [
            format!("managed v2 {SECTION_START}"),
            format!("managed v2 {SECTION_END}"),
            format!("{SECTION_START} managed v2 {SECTION_END}"),
        ] {
            let refused = plan_update(&verified(), None, &baseline, &baseline, &new_section);
            assert!(
                matches!(
                    refused,
                    Err(Refusal::MalformedMarkers(
                        MalformedMarkers::DuplicateMarkers
                    ))
                ),
                "replacement {new_section:?} must refuse, got {refused:?}"
            );
        }
    }

    proptest::proptest! {
        /// Oracle: every accepted plan round-trips through the parser,
        /// preserving both unowned regions and exactly the requested text.
        #[test]
        fn pmo_auth_planned_section_round_trips(new_section in ".*") {
            let baseline = baseline_body();
            let planned = plan_update(&verified(), None, &baseline, &baseline, &new_section);
            if let Ok(planned) = planned {
                let parsed = parse_managed_section(&planned.body).unwrap();
                let original = parse_managed_section(&baseline).unwrap();
                proptest::prop_assert_eq!(parsed.section, new_section);
                proptest::prop_assert_eq!(parsed.outside_prefix, original.outside_prefix);
                proptest::prop_assert_eq!(parsed.outside_suffix, original.outside_suffix);
            }
        }
    }

    #[test]
    fn timeout_after_patch_is_unknown_until_reconciled() {
        let baseline = baseline_body();
        // No re-read yet: still unknown, never assumed either way.
        assert_eq!(
            reconcile_after_patch_timeout(&baseline, "\nmanaged v2\n", None),
            TimeoutResolution::StillUnknown
        );
        // Re-read shows the intended section: it applied.
        let applied = baseline.replace("managed v1", "managed v2");
        assert_eq!(
            reconcile_after_patch_timeout(&baseline, "\nmanaged v2\n", Some(&applied)),
            TimeoutResolution::Applied
        );
        // Re-read shows the untouched baseline: it did not apply.
        assert_eq!(
            reconcile_after_patch_timeout(&baseline, "\nmanaged v2\n", Some(&baseline)),
            TimeoutResolution::NotApplied
        );
        // Re-read shows a third state: someone else edited; the
        // timeout must not become a retry over their edit.
        let diverged = baseline.replace("managed v1", "someone else was here");
        assert_eq!(
            reconcile_after_patch_timeout(&baseline, "\nmanaged v2\n", Some(&diverged)),
            TimeoutResolution::Diverged
        );
    }

    // ---- AUTH-01 §7: read policy ----

    fn reader(
        repository_grant: bool,
        note_grant: bool,
        can_read_work: bool,
    ) -> FieldReader<'static> {
        FieldReader {
            principal_ref: "agent:reader",
            repository_grant,
            note_grant,
            can_read_work,
        }
    }

    #[test]
    fn pmo_auth_read_policy_withholds_private_notes() {
        let stranger = reader(true, false, true);
        let author = FieldReader {
            principal_ref: "agent:author",
            ..stranger
        };
        let grantee = reader(true, true, true);
        let fields = || {
            vec![
                (ReadField::QueueRow, "title"),
                (
                    ReadField::Note {
                        author_ref: "agent:author",
                    },
                    "private note text",
                ),
                (
                    ReadField::Journal(JournalVisibility::Internal),
                    "internal entry",
                ),
            ]
        };
        let without_note = || {
            vec![
                (ReadField::QueueRow, "title"),
                (
                    ReadField::Journal(JournalVisibility::Internal),
                    "internal entry",
                ),
            ]
        };

        // Withheld from a reader with a repository grant but no note grant,
        // and absent rather than redacted: the result is the one the
        // reader would get had the note never existed.
        let read = read_fields(&stranger, ReadPurpose::Direct, fields()).unwrap();
        assert_eq!(read.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
        assert_eq!(read.fields, vec!["title", "internal entry"]);
        assert_eq!(
            read,
            read_fields(&stranger, ReadPurpose::Direct, without_note()).unwrap()
        );

        // The author and a note grantee read it directly.
        for who in [&author, &grantee] {
            let read = read_fields(who, ReadPurpose::Direct, fields()).unwrap();
            assert!(read.fields.contains(&"private note text"));
        }

        // Hydration never carries it, whoever is reading.
        for who in [&stranger, &author, &grantee] {
            let read = read_fields(who, ReadPurpose::Hydration, fields()).unwrap();
            assert!(!read.fields.contains(&"private note text"));
            assert_eq!(
                read,
                read_fields(who, ReadPurpose::Hydration, without_note()).unwrap()
            );
        }

        // A blank author ref never matches a blank principal ref.
        let blank = FieldReader {
            principal_ref: "",
            ..stranger
        };
        assert_eq!(
            decide_field_read(
                &blank,
                ReadPurpose::Direct,
                &ReadField::Note { author_ref: "" }
            ),
            FieldReadDisposition::Withheld
        );
    }

    #[test]
    fn pmo_auth_read_policy_matches_the_table() {
        use FieldReadDisposition::{Readable, Withheld};
        let yes = |b: bool| if b { Readable } else { Withheld };
        for repository_grant in [false, true] {
            for note_grant in [false, true] {
                for can_read_work in [false, true] {
                    let r = reader(repository_grant, note_grant, can_read_work);
                    for purpose in [ReadPurpose::Direct, ReadPurpose::Hydration] {
                        let direct = purpose == ReadPurpose::Direct;
                        let d = |field: ReadField<'_>| decide_field_read(&r, purpose, &field);
                        assert_eq!(
                            d(ReadField::Note {
                                author_ref: "agent:other"
                            }),
                            yes(direct && note_grant)
                        );
                        assert_eq!(
                            d(ReadField::Journal(JournalVisibility::Private)),
                            yes(direct && note_grant)
                        );
                        assert_eq!(
                            d(ReadField::Journal(JournalVisibility::Internal)),
                            yes(repository_grant)
                        );
                        assert_eq!(
                            d(ReadField::Journal(JournalVisibility::PublicProjection)),
                            yes(can_read_work)
                        );
                        assert_eq!(d(ReadField::QueueRow), yes(repository_grant));
                        for source_allows in [false, true] {
                            assert_eq!(d(ReadField::Source { source_allows }), yes(source_allows));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pmo_auth_read_policy_source_withheld_whole_is_forbidden_policy() {
        let blocked = reader(true, true, false);
        for purpose in [ReadPurpose::Direct, ReadPurpose::Hydration] {
            let refused = read_fields(&blocked, purpose, [(ReadField::QueueRow, 1)]).unwrap_err();
            assert_eq!((refused.code(), refused.reason()), ("forbidden", "policy"));
        }
        // An empty but readable source is not a refusal.
        let open = reader(false, false, true);
        let read = read_fields::<u8>(&open, ReadPurpose::Direct, []).unwrap();
        assert!(read.fields.is_empty());
    }

    // ---- AUTH-01 §11: audit-only migration stage ----

    #[test]
    fn pmo_auth_audit_only_refuses_nothing() {
        let agent = agent();
        let policy = write_policy(Some("agent:project-writer"));
        let one = [resolved(ResourceKind::Issue, "I_1")];
        let mut stale = write(&agent, FieldClass::GitHubResource, &one);
        stale.current_version = Some("v8");
        let requests = [
            write(&agent, FieldClass::FleetDescriptive, &[]),
            write(&agent, FieldClass::GitHubResource, &[]),
            stale,
            write(&agent, FieldClass::FleetPriority, &[]),
            write(&agent, FieldClass::ProjectField, &one),
        ];
        for request in &requests {
            let audit = gate_field_write("queue-title", WriterStage::AuditOnly, &policy, request);
            let decision = decide_field_write(&policy, request);
            assert_eq!(audit.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
            assert_eq!(audit.gate, FieldWriteGate::Unchanged);
            assert_eq!(audit.would, decision.disposition);
            let expected = match &decision.disposition {
                FieldWriteDisposition::Refused(refusal) => Some(refusal.code()),
                _ => None,
            };
            assert_eq!(audit.would_refuse(), expected);
        }
        let codes: Vec<_> = requests
            .iter()
            .map(|r| {
                gate_field_write("queue-title", WriterStage::AuditOnly, &policy, r).would_refuse()
            })
            .collect();
        assert_eq!(
            codes,
            vec![
                None,
                Some("AMBIGUOUS_RESOURCE_REF"),
                Some("EXTERNAL_REVISION_STALE"),
                None,
                Some("PROJECT_SOLE_WRITER"),
            ]
        );
    }

    #[test]
    fn pmo_auth_enforce_gate_is_the_decision() {
        let agent = agent();
        let policy = write_policy(None);
        for class in [
            FieldClass::FleetDescriptive,
            FieldClass::FleetPriority,
            FieldClass::GitHubResource,
        ] {
            let request = write(&agent, class, &[]);
            let audit = gate_field_write("queue-title", WriterStage::Enforce, &policy, &request);
            assert_eq!(
                audit.gate,
                FieldWriteGate::Decided(decide_field_write(&policy, &request).disposition)
            );
            assert_eq!(audit.gate, FieldWriteGate::Decided(audit.would.clone()));
        }
    }

    #[test]
    fn pmo_auth_rollback_adds_no_authority() {
        let agent = agent();
        let policy = write_policy(Some("agent:project-writer"));
        let one = [resolved(ResourceKind::PullRequest, "PR_1")];
        for stage in [WriterStage::AuditOnly, WriterStage::Enforce] {
            assert_eq!(stage.rollback(), WriterStage::AuditOnly);
            // A second Project writer and a routed priority write stay
            // refused and routed in the record, and the rolled-back gate
            // hands the writer no target of its own.
            for request in [
                write(&agent, FieldClass::ProjectField, &one),
                write(&agent, FieldClass::FleetPriority, &[]),
            ] {
                let audit = gate_field_write("w", stage.rollback(), &policy, &request);
                assert_eq!(audit.gate, FieldWriteGate::Unchanged);
                assert!(!matches!(audit.would, FieldWriteDisposition::Allowed(_)));
            }
        }
    }

    #[test]
    fn pmo_auth_enforcement_needs_an_explained_audit() {
        let agent = agent();
        let policy = write_policy(None);
        let ok = write(&agent, FieldClass::FleetDescriptive, &[]);
        let ambiguous = write(&agent, FieldClass::GitHubResource, &[]);
        let audit = |writer: &str, stage, request: &FieldWriteRequest<'_>| {
            gate_field_write(writer, stage, &policy, request)
        };

        assert_eq!(
            enforcement_readiness("title", &[], &[]),
            Err(EnforcementNotReady::NoAudit)
        );
        // Another writer's record, an enforcing record and a record under
        // another matrix version are not evidence for this writer.
        let mut old = audit("title", WriterStage::AuditOnly, &ambiguous);
        old.matrix_version = "fleet.field-authority/v0";
        let ignored = [
            audit("other", WriterStage::AuditOnly, &ok),
            audit("title", WriterStage::Enforce, &ok),
            old,
        ];
        assert_eq!(
            enforcement_readiness("title", &ignored, &[]),
            Err(EnforcementNotReady::NoAudit)
        );

        let records = [
            audit("title", WriterStage::AuditOnly, &ok),
            audit("title", WriterStage::AuditOnly, &ambiguous),
            audit("title", WriterStage::AuditOnly, &ambiguous),
        ];
        assert_eq!(
            enforcement_readiness("title", &records, &[]),
            Err(EnforcementNotReady::Unexplained(vec![
                "AMBIGUOUS_RESOURCE_REF"
            ]))
        );
        assert_eq!(
            enforcement_readiness("title", &records, &["AMBIGUOUS_RESOURCE_REF"]),
            Ok(())
        );
        assert_eq!(enforcement_readiness("title", &records[..1], &[]), Ok(()));
    }
}

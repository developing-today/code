//! Versioned namespace registry state and the authorization seam
//! (slice A9116-registry-state, issue #10257; parent #9116; design
//! `part-a-addressing/versioned-design.md` section A-9116.1,
//! statements S4.2–S4.10 and S4.18).
//!
//! The record slice (A9116-registry-record, `id_core::
//! namespace_definition`) defines what a namespace definition *is*.
//! This slice defines how a local registry *changes*: a
//! [`RegistryState`] is a [`LocalRegistry`] plus a generation counter
//! and an audit log, and the only way to change it is a mutation.
//!
//! # The state machine
//!
//! A mutation is one of create, update or revoke. Every mutation:
//!
//! 1. is authorized first — the injected [`RegistryAuthorizer`]
//!    judges the injected [`MutationContext`] before anything else
//!    is checked, so an unauthorized caller learns nothing, not even
//!    whether its expected generation was right;
//! 2. names the generation it expects — a mismatch is
//!    [`RegistryStateError::GenerationConflict`] and changes nothing,
//!    which is what makes two writers racing one registry safe: the
//!    loser's next attempt conflicts instead of silently overwriting;
//! 3. applies through the record layer, so a create of a taken name
//!    is the record's `DuplicateNamespace` and a mutation of a
//!    missing name is its `UnknownNamespace`;
//! 4. on success, increments the generation by exactly one and
//!    appends an [`AuditEntry`] naming the new generation, the
//!    mutation, the namespace and the context that authorized it.
//!
//! A failed mutation changes nothing: not the definitions, not the
//! generation, not the audit log. An update may not change a
//! namespace's core — handlers cannot change core identity
//! (A-9116.1) — that is [`RegistryStateError::CoreChange`]; revoke
//! and re-create instead.
//!
//! # The authorization seam
//!
//! This slice does not define tenancy or authentication. The caller
//! injects a [`MutationContext`] — the principal and the tenant and
//! authorization scopes it acts under, the same scopes the port
//! contract's operation envelope carries (`id_core::port::
//! OperationEnvelope`) under the authenticated tenant/scope context
//! contract (#9083) — and a [`RegistryAuthorizer`] that judges it.
//! [`AdminScopeAuthorizer`] is the shipped judge: it authorizes a
//! mutation exactly when the context's authorization scope equals
//! the registry's configured admin scope. Deployments with a richer
//! authority model implement the trait; the state machine's ordering
//! (authorize, then generation, then apply) never changes.
//!
//! # Persistence
//!
//! A state encodes as one canonical CBOR map (A-9114.3): `v` (state
//! version, 2), `registry_kind` (`server` or `handle`), `registry`,
//! `generation`, `definitions` (record values, as the record slice
//! encodes them), `audit` and `leases`. Every key is critical: an
//! unknown key, a missing key or another version rejects — except
//! version 1, the pre-lease encoding, which is read with every
//! registration permanent. Decoding re-validates every definition
//! through the record layer. Persisting the bytes is the caller's
//! store concern; resolving through the last verified generation is
//! the rollback path.
//!
//! # Leases (IDEA-0476, issue #18841)
//!
//! A registration may carry a *lease*: a term after which the entry
//! stops appearing in directory reads unless the lease is renewed —
//! the Jini leasing lesson, mirroring the expiring delegation
//! grants in `id_caps`. Granting and renewing are ordinary
//! mutations (authorized, generation-checked, audited) through
//! [`RegistryState::grant_lease`] and
//! [`RegistryState::renew_lease`]. Time is a caller-supplied logical
//! timestamp in seconds (`now`): the state machine never reads a
//! clock, so expiry is deterministic and testable. A namespace with
//! no lease is permanent. [`RegistryState::resolve_live`] and
//! [`RegistryState::live_definitions`] are the directory reads: an
//! entry whose lease has expired at `now` is absent from them,
//! exactly as if it had been revoked, while the generation reads
//! ([`RegistryState::resolve`], [`RegistryState::definitions`])
//! still show the record until it is revoked or re-granted.
//!
//! # Resolution cache (IDEA-0009, issue #22060)
//!
//! A [`ResolutionCache`] memoizes resolutions against this state.
//! Each entry is the full [`NamespaceResolutionContext`] —
//! authority, registry/namespace identity, handler/schema version
//! and registry generation — and an entry is reusable only at the
//! generation it was captured at: any mutation steps the
//! generation, so a stale context can never be silently reused
//! against a changed registry.
//!
//! This state is the *local configuration* registry only. The
//! existing Iroh namespace registries are a different mechanism and
//! coexist untouched: nothing here reads or writes them, and no ID
//! minted under them changes meaning.

use std::fmt;

use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, LocalRegistry, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId,
};

/// The state version this module writes. Version 1 states (no
/// `leases` field) are still read, with every registration
/// permanent; see [`LEGACY_STATE_VERSION`].
pub const STATE_VERSION: u64 = 2;

/// The pre-lease state version, read-only.
pub const LEGACY_STATE_VERSION: u64 = 1;

/// Longest principal or scope text in a [`MutationContext`].
pub const MAX_CONTEXT_LEN: usize = 255;

const STATE_FIELDS: [&str; 7] = [
    "v",
    "registry_kind",
    "registry",
    "generation",
    "definitions",
    "audit",
    "leases",
];

const LEGACY_STATE_FIELDS: [&str; 6] = [
    "v",
    "registry_kind",
    "registry",
    "generation",
    "definitions",
    "audit",
];

const LEASE_FIELDS: [&str; 2] = ["namespace", "expires_at"];

const AUDIT_FIELDS: [&str; 6] = [
    "generation",
    "mutation",
    "namespace",
    "principal",
    "tenant",
    "scope",
];

/// Which mutation a [`RegistryState`] transition performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MutationKind {
    /// Define a namespace that does not exist yet.
    Create,
    /// Replace the definition of an existing namespace.
    Update,
    /// Remove a namespace's definition.
    Revoke,
    /// Grant a lease on an existing namespace.
    Lease,
    /// Renew (extend) an existing live lease.
    Renew,
}

impl MutationKind {
    /// The mutation token, as written in audit entries and state bytes.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Revoke => "revoke",
            Self::Lease => "lease",
            Self::Renew => "renew",
        }
    }

    /// The mutation a token names.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Invalid`] for any other token.
    pub fn from_token(token: &str) -> Result<Self, RegistryStateError> {
        match token {
            "create" => Ok(Self::Create),
            "update" => Ok(Self::Update),
            "revoke" => Ok(Self::Revoke),
            "lease" => Ok(Self::Lease),
            "renew" => Ok(Self::Renew),
            _ => Err(RegistryStateError::Invalid {
                field: "mutation",
                problem: "is not create, update, revoke, lease or renew",
            }),
        }
    }
}

impl fmt::Display for MutationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.token())
    }
}

/// The injected context a mutation is judged and audited under: who
/// acts, and the tenant and authorization scopes they act within.
/// Authentication of the principal is the caller's contract (#9083);
/// this type only requires the texts to be well formed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationContext {
    principal: String,
    tenant_scope: String,
    authorization_scope: String,
}

fn checked_context(field: &'static str, text: &str) -> Result<(), RegistryStateError> {
    if !text.is_empty()
        && text.len() <= MAX_CONTEXT_LEN
        && text.bytes().all(|byte| byte.is_ascii_graphic())
    {
        Ok(())
    } else {
        Err(RegistryStateError::InvalidContext {
            field,
            problem: "is not 1 to 255 visible ASCII characters",
        })
    }
}

impl MutationContext {
    /// A mutation context.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::InvalidContext`] when any text is empty,
    /// overlong or not visible ASCII.
    pub fn new(
        principal: impl Into<String>,
        tenant_scope: impl Into<String>,
        authorization_scope: impl Into<String>,
    ) -> Result<Self, RegistryStateError> {
        let principal = principal.into();
        let tenant_scope = tenant_scope.into();
        let authorization_scope = authorization_scope.into();
        checked_context("principal", &principal)?;
        checked_context("tenant_scope", &tenant_scope)?;
        checked_context("authorization_scope", &authorization_scope)?;
        Ok(Self {
            principal,
            tenant_scope,
            authorization_scope,
        })
    }

    /// Who acts.
    #[must_use]
    pub fn principal(&self) -> &str {
        &self.principal
    }

    /// The tenant scope acted within.
    #[must_use]
    pub fn tenant_scope(&self) -> &str {
        &self.tenant_scope
    }

    /// The authorization scope asserted for the caller.
    #[must_use]
    pub fn authorization_scope(&self) -> &str {
        &self.authorization_scope
    }
}

/// The authorization seam: judges whether a [`MutationContext`] may
/// perform a mutation on a registry. Implementations must be
/// fail-closed — any doubt is a refusal — and must not mutate
/// anything themselves.
pub trait RegistryAuthorizer {
    /// Authorizes, or refuses with
    /// [`RegistryStateError::Unauthorized`].
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`] when the context does not
    /// hold authority over the registry for this mutation.
    fn authorize(
        &self,
        context: &MutationContext,
        registry: &RegistryId,
        mutation: MutationKind,
    ) -> Result<(), RegistryStateError>;
}

/// The shipped authorizer: a mutation is authorized exactly when the
/// context's authorization scope equals the admin scope configured
/// for the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminScopeAuthorizer {
    admin_scope: String,
}

impl AdminScopeAuthorizer {
    /// An authorizer for one admin scope.
    #[must_use]
    pub fn new(admin_scope: impl Into<String>) -> Self {
        Self {
            admin_scope: admin_scope.into(),
        }
    }

    /// The admin scope it requires.
    #[must_use]
    pub fn admin_scope(&self) -> &str {
        &self.admin_scope
    }
}

impl RegistryAuthorizer for AdminScopeAuthorizer {
    fn authorize(
        &self,
        context: &MutationContext,
        registry: &RegistryId,
        mutation: MutationKind,
    ) -> Result<(), RegistryStateError> {
        if context.authorization_scope() == self.admin_scope {
            Ok(())
        } else {
            Err(RegistryStateError::Unauthorized {
                registry: registry.clone(),
                mutation,
                authorization_scope: context.authorization_scope().to_owned(),
            })
        }
    }
}

/// Why a registry-state operation failed. A failed mutation leaves
/// the state exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryStateError {
    /// The context does not hold authority over this registry.
    Unauthorized {
        /// The registry the mutation targeted.
        registry: RegistryId,
        /// The mutation refused.
        mutation: MutationKind,
        /// The authorization scope the context asserted.
        authorization_scope: String,
    },
    /// The mutation expected another generation: a concurrent
    /// mutation landed first, or the caller is behind.
    GenerationConflict {
        /// The generation the caller expected.
        expected: u64,
        /// The generation the state is actually at.
        actual: u64,
    },
    /// An update tried to move a namespace to the other core.
    CoreChange {
        /// The namespace.
        namespace: NamespaceId,
        /// The core it is defined on.
        expected: CoreKind,
        /// The core the update named.
        found: CoreKind,
    },
    /// An update tried to change a namespace's store profile. The
    /// profile binding is create-time only (#18871): changing engine
    /// is revoke + re-create, never an update.
    StoreProfileChange {
        /// The namespace.
        namespace: NamespaceId,
        /// The profile it is bound to.
        expected: String,
        /// The profile the update named.
        found: String,
    },
    /// A lease was granted or renewed on a namespace that already
    /// holds a live lease; renew it instead.
    LeaseLive {
        /// The namespace.
        namespace: NamespaceId,
        /// When the live lease expires.
        expires_at: u64,
    },
    /// A renewal named a namespace that holds no lease.
    NoLease {
        /// The namespace.
        namespace: NamespaceId,
    },
    /// A lease has expired at the read's `now` (or, for a renewal,
    /// before it): the entry is absent from directory reads.
    LeaseExpired {
        /// The namespace.
        namespace: NamespaceId,
        /// When the lease expired.
        expires_at: u64,
        /// The timestamp the operation judged expiry at.
        now: u64,
    },
    /// A mutation context text is not well formed.
    InvalidContext {
        /// Which field.
        field: &'static str,
        /// What is wrong with it.
        problem: &'static str,
    },
    /// A state or audit value is malformed.
    Invalid {
        /// Which field.
        field: &'static str,
        /// What is wrong with it.
        problem: &'static str,
    },
    /// The state bytes have another version.
    UnsupportedVersion {
        /// The version found.
        version: u64,
    },
    /// The state bytes have a key this reader does not know.
    UnknownField {
        /// The key.
        field: String,
    },
    /// The record layer refused.
    Record(NamespaceError),
    /// The state bytes are not canonical CBOR.
    Cbor(CborError),
}

impl From<NamespaceError> for RegistryStateError {
    fn from(error: NamespaceError) -> Self {
        Self::Record(error)
    }
}

impl From<CborError> for RegistryStateError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl fmt::Display for RegistryStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized {
                registry,
                mutation,
                authorization_scope,
            } => write!(
                f,
                "scope {authorization_scope} holds no {mutation} authority over registry {registry}"
            ),
            Self::GenerationConflict { expected, actual } => {
                write!(f, "expected generation {expected}, state is at {actual}")
            }
            Self::CoreChange {
                namespace,
                expected,
                found,
            } => write!(
                f,
                "namespace {namespace} is defined on core {expected}; an update cannot move it to {found}"
            ),
            Self::StoreProfileChange {
                namespace,
                expected,
                found,
            } => write!(
                f,
                "namespace {namespace} is bound to store profile {expected}; \
                 an update cannot change it to {found} (revoke and re-create instead)"
            ),
            Self::LeaseLive {
                namespace,
                expires_at,
            } => write!(
                f,
                "namespace {namespace} already holds a live lease expiring at {expires_at}; renew it instead"
            ),
            Self::NoLease { namespace } => {
                write!(f, "namespace {namespace} holds no lease to renew")
            }
            Self::LeaseExpired {
                namespace,
                expires_at,
                now,
            } => write!(
                f,
                "lease on namespace {namespace} expired at {expires_at} (now {now})"
            ),
            Self::InvalidContext { field, problem } => {
                write!(f, "context field {field} {problem}")
            }
            Self::Invalid { field, problem } => write!(f, "field {field} {problem}"),
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported registry state version {version}")
            }
            Self::UnknownField { field } => write!(f, "unknown registry state field {field}"),
            Self::Record(error) => write!(f, "{error}"),
            Self::Cbor(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RegistryStateError {}

/// One audited mutation: the generation it produced, what it did,
/// and the context it was authorized under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    /// The generation this mutation produced.
    pub generation: u64,
    /// What the mutation did.
    pub mutation: MutationKind,
    /// The namespace it touched.
    pub namespace: NamespaceId,
    /// Who acted.
    pub principal: String,
    /// The tenant scope acted within.
    pub tenant_scope: String,
    /// The authorization scope asserted.
    pub authorization_scope: String,
}

impl AuditEntry {
    fn to_value(&self) -> Value {
        let mut entries = vec![
            (text("generation"), Value::UInt(self.generation)),
            (text("mutation"), text(self.mutation.token())),
            (text("namespace"), text(self.namespace.as_str())),
            (text("principal"), text(&self.principal)),
            (text("tenant"), text(&self.tenant_scope)),
            (text("scope"), text(&self.authorization_scope)),
        ];
        entries.sort_by_cached_key(|(key, _)| encode_canonical(key).unwrap_or_default());
        Value::Map(entries)
    }

    fn from_value(value: &Value) -> Result<Self, RegistryStateError> {
        let fields = field_map(value, &AUDIT_FIELDS)?;
        Ok(Self {
            generation: uint_field(&fields, "generation")?,
            mutation: MutationKind::from_token(string_field(&fields, "mutation")?)?,
            namespace: NamespaceId::new(string_field(&fields, "namespace")?)?,
            principal: string_field(&fields, "principal")?.to_owned(),
            tenant_scope: string_field(&fields, "tenant")?.to_owned(),
            authorization_scope: string_field(&fields, "scope")?.to_owned(),
        })
    }
}

/// One registration's lease: the logical timestamp (seconds, on
/// the caller's clock) at which the entry stops appearing in
/// directory reads unless renewed. A namespace with no lease record
/// is permanent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseRecord {
    /// When the lease expires: the entry is live for
    /// `now < expires_at` and expired for `now >= expires_at`.
    pub expires_at: u64,
}

impl LeaseRecord {
    /// Whether the lease is live at `now`.
    #[must_use]
    pub const fn is_live(self, now: u64) -> bool {
        now < self.expires_at
    }

    /// The remaining term in milliseconds at the grantor's logical clock.
    /// `None` means the duration cannot be represented in milliseconds.
    #[must_use]
    pub const fn remaining_ttl_ms(self, now: u64) -> Option<u64> {
        self.expires_at.saturating_sub(now).checked_mul(1_000)
    }

    fn to_value(self, namespace: &NamespaceId) -> Value {
        let mut entries = vec![
            (text("namespace"), text(namespace.as_str())),
            (text("expires_at"), Value::UInt(self.expires_at)),
        ];
        entries.sort_by_cached_key(|(key, _)| encode_canonical(key).unwrap_or_default());
        Value::Map(entries)
    }

    fn from_value(value: &Value) -> Result<(NamespaceId, Self), RegistryStateError> {
        let fields = field_map(value, &LEASE_FIELDS)?;
        Ok((
            NamespaceId::new(string_field(&fields, "namespace")?)?,
            Self {
                expires_at: uint_field(&fields, "expires_at")?,
            },
        ))
    }
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// The keys of a state or audit map, every one required and known.
fn field_map<'a>(
    value: &'a Value,
    known: &[&'static str],
) -> Result<std::collections::BTreeMap<&'a str, &'a Value>, RegistryStateError> {
    let Value::Map(entries) = value else {
        return Err(RegistryStateError::Invalid {
            field: "record",
            problem: "is not a map",
        });
    };
    let mut fields = std::collections::BTreeMap::new();
    for (key, value) in entries {
        let Value::Text(key) = key else {
            return Err(RegistryStateError::Invalid {
                field: "record",
                problem: "has a key that is not text",
            });
        };
        if !known.contains(&key.as_str()) {
            return Err(RegistryStateError::UnknownField { field: key.clone() });
        }
        fields.insert(key.as_str(), value);
    }
    for name in known {
        if !fields.contains_key(name) {
            return Err(RegistryStateError::Invalid {
                field: *name,
                problem: "is missing",
            });
        }
    }
    Ok(fields)
}

fn uint_field(
    fields: &std::collections::BTreeMap<&str, &Value>,
    field: &'static str,
) -> Result<u64, RegistryStateError> {
    match fields.get(field) {
        Some(Value::UInt(number)) => Ok(*number),
        _ => Err(RegistryStateError::Invalid {
            field,
            problem: "is not an unsigned integer",
        }),
    }
}

fn string_field<'a>(
    fields: &std::collections::BTreeMap<&'a str, &'a Value>,
    field: &'static str,
) -> Result<&'a str, RegistryStateError> {
    match fields.get(field) {
        Some(Value::Text(text)) => Ok(text.as_str()),
        _ => Err(RegistryStateError::Invalid {
            field,
            problem: "is not text",
        }),
    }
}

/// Immutable key for one successful namespace resolution.
///
/// Equality covers every contextual dimension: normalized server authority,
/// local registry, namespace, handler/schema contract, and registry generation.
/// This is a snapshot only; callers compare it with a fresh value when they
/// need to check whether their prior resolution is still current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespaceResolutionContext {
    server_authority: ServerAuthority,
    registry_id: RegistryId,
    namespace_id: NamespaceId,
    handler: id_core::namespace_definition::Token,
    schema_version: u64,
    registry_generation: u64,
}

impl NamespaceResolutionContext {
    /// The normalized server authority used for this resolution.
    #[must_use]
    pub const fn server_authority(&self) -> &ServerAuthority {
        &self.server_authority
    }
    /// The local registry that resolved the namespace.
    #[must_use]
    pub const fn registry_id(&self) -> &RegistryId {
        &self.registry_id
    }
    /// The namespace selected in that registry.
    #[must_use]
    pub const fn namespace_id(&self) -> &NamespaceId {
        &self.namespace_id
    }
    /// The registered handler identifier.
    #[must_use]
    pub const fn handler(&self) -> &id_core::namespace_definition::Token {
        &self.handler
    }
    /// The handler schema version.
    #[must_use]
    pub const fn schema_version(&self) -> u64 {
        self.schema_version
    }
    /// The registry generation captured at resolution time.
    #[must_use]
    pub const fn registry_generation(&self) -> u64 {
        self.registry_generation
    }
}

/// A resolution cache backed by a [`RegistryState`] (IDEA-0009,
/// issue #22060).
///
/// Resolving a namespace on every read re-walks the registry; this
/// cache memoizes the [`NamespaceResolutionContext`] of each
/// successful resolution, keyed by the authority and namespace it
/// was resolved under. Every cached entry therefore carries the
/// full context the checklist names — authority, registry and
/// namespace identity, handler and schema version, and the
/// registry generation it was captured at.
///
/// The cache never outlives the state it was resolved from: every
/// mutation steps the generation by exactly one, so an entry is
/// current exactly when its generation still equals the state's.
/// [`ResolutionCache::resolve`] re-checks that on every hit and
/// re-resolves instead of serving a stale entry;
/// [`ResolutionCache::validate`] is the explicit check for a
/// context a caller is already holding — a stale generation is
/// [`RegistryStateError::GenerationConflict`], never a silent
/// reuse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolutionCache {
    entries: Vec<NamespaceResolutionContext>,
}

impl ResolutionCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many resolutions are cached.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is cached yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The cached context for `authority` + `namespace`, if any.
    /// The entry may be stale: pass it to
    /// [`ResolutionCache::validate`] against the current state
    /// before trusting it.
    #[must_use]
    pub fn get(
        &self,
        authority: &ServerAuthority,
        namespace: &NamespaceId,
    ) -> Option<&NamespaceResolutionContext> {
        self.entries.iter().find(|entry| {
            entry.server_authority() == authority && entry.namespace_id() == namespace
        })
    }

    /// Checks a resolution context against the current state: it
    /// is reusable only while the state is still at the generation
    /// the context was captured at and a fresh resolution still
    /// produces exactly that context.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::GenerationConflict`] when the context
    /// is from an older (or newer) generation than the state's,
    /// the record's `UnknownNamespace` when the namespace no
    /// longer resolves, or [`RegistryStateError::Invalid`] when a
    /// same-generation context does not match a fresh resolution
    /// (a context minted by another registry).
    pub fn validate(
        &self,
        state: &RegistryState,
        context: &NamespaceResolutionContext,
    ) -> Result<(), RegistryStateError> {
        if context.registry_generation() != state.generation() {
            return Err(RegistryStateError::GenerationConflict {
                expected: context.registry_generation(),
                actual: state.generation(),
            });
        }
        let fresh =
            state.resolve_context(context.server_authority().clone(), context.namespace_id())?;
        if fresh == *context {
            Ok(())
        } else {
            Err(RegistryStateError::Invalid {
                field: "resolution_context",
                problem: "does not match a fresh resolution at this generation",
            })
        }
    }

    /// Resolves `namespace` under `authority` through the cache:
    /// a cached entry that still validates against `state` is
    /// returned as-is; a missing or stale entry is re-resolved
    /// from the state and the cache is refreshed with the fresh
    /// context. A namespace that no longer resolves is an error,
    /// never a stale hit.
    ///
    /// # Errors
    ///
    /// The record's `UnknownNamespace` when this registry does not
    /// define the name at the current generation.
    pub fn resolve(
        &mut self,
        state: &RegistryState,
        authority: ServerAuthority,
        namespace: &NamespaceId,
    ) -> Result<NamespaceResolutionContext, RegistryStateError> {
        if let Some(cached) = self.get(&authority, namespace).cloned() {
            if self.validate(state, &cached).is_ok() {
                return Ok(cached);
            }
        }
        let fresh = state.resolve_context(authority, namespace)?;
        if let Some(entry) = self.entries.iter_mut().find(|entry| {
            entry.server_authority() == fresh.server_authority()
                && entry.namespace_id() == fresh.namespace_id()
        }) {
            *entry = fresh.clone();
        } else {
            self.entries.push(fresh.clone());
        }
        Ok(fresh)
    }

    /// Drops every entry that no longer validates against `state`
    /// and returns how many were dropped.
    pub fn invalidate_stale(&mut self, state: &RegistryState) -> usize {
        let before = self.entries.len();
        // Validity is judged against the borrowed state first, so
        // the retain pass below borrows nothing but the verdicts.
        let verdicts: Vec<bool> = self
            .entries
            .iter()
            .map(|entry| self.validate(state, entry).is_ok())
            .collect();
        let mut verdicts = verdicts.into_iter();
        self.entries.retain(|_| verdicts.next() == Some(true));
        before - self.entries.len()
    }
}

/// A local registry's versioned state: its definitions, the
/// generation they are at, and the audit log of how they got there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryState {
    registry: LocalRegistry,
    generation: u64,
    audit: Vec<AuditEntry>,
    leases: std::collections::BTreeMap<NamespaceId, LeaseRecord>,
}

impl RegistryState {
    /// An empty registry state at generation 0.
    #[must_use]
    pub fn new(registry_id: RegistryId) -> Self {
        Self {
            registry: LocalRegistry::new(registry_id),
            generation: 0,
            audit: Vec::new(),
            leases: std::collections::BTreeMap::new(),
        }
    }

    /// The registry this state versions.
    #[must_use]
    pub fn registry_id(&self) -> &RegistryId {
        self.registry.id()
    }

    /// The definitions, as the record layer holds them.
    #[must_use]
    pub const fn local_registry(&self) -> &LocalRegistry {
        &self.registry
    }

    /// The current generation. Every successful mutation increments
    /// it by exactly one; nothing else changes it.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The definition of `namespace` at the current generation.
    ///
    /// # Errors
    ///
    /// The record's `UnknownNamespace` when this registry does not
    /// define it at this generation.
    pub fn resolve(
        &self,
        namespace: &NamespaceId,
    ) -> Result<&NamespaceDefinition, RegistryStateError> {
        Ok(self.registry.resolve(namespace)?)
    }

    /// Resolves a namespace and captures the complete contextual key for that
    /// result. The supplied authority is normalized by `ServerAuthority`'s
    /// parser; this state does not infer it from the registry ID.
    ///
    /// This has the same definition-presence semantics as [`Self::resolve`];
    /// time-aware directory reads should continue to use [`Self::resolve_live`].
    pub fn resolve_context(
        &self,
        server_authority: ServerAuthority,
        namespace: &NamespaceId,
    ) -> Result<NamespaceResolutionContext, RegistryStateError> {
        let definition = self.resolve(namespace)?;
        Ok(NamespaceResolutionContext {
            server_authority,
            registry_id: self.registry_id().clone(),
            namespace_id: definition.namespace.clone(),
            handler: definition.handler.clone(),
            schema_version: definition.schema_version,
            registry_generation: self.generation,
        })
    }

    /// Every definition at the current generation, by name.
    pub fn definitions(&self) -> impl Iterator<Item = &NamespaceDefinition> {
        self.registry.definitions()
    }

    /// The registry as a listing at the current generation:
    /// resolved definitions plus any records the reader holds
    /// unresolved under the reader contract (IDEA-0507, in
    /// `id_core::namespace_definition`). Unresolved records are
    /// reader state, not registry state: they are not definitions,
    /// they do not move the generation, and the state encoding
    /// does not carry them.
    pub fn listings(&self) -> Vec<id_core::namespace_definition::Listing<'_>> {
        self.registry.listings()
    }

    /// The audit log, oldest first. One entry per successful
    /// mutation, in generation order.
    #[must_use]
    pub fn audit_log(&self) -> &[AuditEntry] {
        &self.audit
    }

    /// The lease held by `namespace`, if any. A namespace with no
    /// lease is permanent.
    #[must_use]
    pub fn lease(&self, namespace: &NamespaceId) -> Option<LeaseRecord> {
        self.leases.get(namespace).copied()
    }

    /// Whether `namespace` appears in directory reads at `now`:
    /// defined, and either permanent or holding a lease live at
    /// `now`.
    #[must_use]
    pub fn is_live(&self, namespace: &NamespaceId, now: u64) -> bool {
        self.registry.resolve(namespace).is_ok()
            && self
                .leases
                .get(namespace)
                .is_none_or(|lease| lease.is_live(now))
    }

    /// The definition of `namespace` as a directory read at `now`:
    /// an entry whose lease has expired at `now` is absent, exactly
    /// as if it had been revoked.
    ///
    /// # Errors
    ///
    /// The record's `UnknownNamespace` when this registry does not
    /// define the name, or [`RegistryStateError::LeaseExpired`]
    /// when it defines the name under a lease expired at `now`.
    pub fn resolve_live(
        &self,
        namespace: &NamespaceId,
        now: u64,
    ) -> Result<&NamespaceDefinition, RegistryStateError> {
        let definition = self.registry.resolve(namespace)?;
        if let Some(lease) = self.leases.get(namespace) {
            if !lease.is_live(now) {
                return Err(RegistryStateError::LeaseExpired {
                    namespace: namespace.clone(),
                    expires_at: lease.expires_at,
                    now,
                });
            }
        }
        Ok(definition)
    }

    /// Every definition visible in directory reads at `now`, by
    /// name: permanent entries plus entries under a lease live at
    /// `now`.
    pub fn live_definitions(&self, now: u64) -> impl Iterator<Item = &NamespaceDefinition> {
        self.definitions()
            .filter(move |definition| self.is_live(&definition.namespace, now))
    }

    /// Creates a namespace definition.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`], then
    /// [`RegistryStateError::GenerationConflict`], then the record's
    /// `DuplicateNamespace` when the name is taken.
    pub fn create(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        definition: NamespaceDefinition,
    ) -> Result<u64, RegistryStateError> {
        let namespace = definition.namespace.clone();
        self.mutate(
            authorizer,
            context,
            expected_generation,
            MutationKind::Create,
            move |registry, _leases| {
                registry.define(definition)?;
                Ok(namespace)
            },
        )
    }

    /// Replaces the definition of an existing namespace. The core
    /// may not change.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`], then
    /// [`RegistryStateError::GenerationConflict`], then the record's
    /// `UnknownNamespace` when the name is not defined, then
    /// [`RegistryStateError::CoreChange`] when the replacement names
    /// the other core.
    pub fn update(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        definition: NamespaceDefinition,
    ) -> Result<u64, RegistryStateError> {
        let namespace = definition.namespace.clone();
        self.mutate(
            authorizer,
            context,
            expected_generation,
            MutationKind::Update,
            move |registry, _leases| {
                let existing = registry.resolve(&namespace)?;
                if existing.core != definition.core {
                    return Err(RegistryStateError::CoreChange {
                        namespace: namespace.clone(),
                        expected: existing.core,
                        found: definition.core,
                    });
                }
                if existing.store_profile != definition.store_profile {
                    return Err(RegistryStateError::StoreProfileChange {
                        namespace: namespace.clone(),
                        expected: existing.store_profile.as_str().to_owned(),
                        found: definition.store_profile.as_str().to_owned(),
                    });
                }
                *registry = rebuilt(registry, Some(&definition), None)?;
                Ok(namespace)
            },
        )
    }

    /// Removes a namespace's definition.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`], then
    /// [`RegistryStateError::GenerationConflict`], then the record's
    /// `UnknownNamespace` when the name is not defined.
    pub fn revoke(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        namespace: &NamespaceId,
    ) -> Result<u64, RegistryStateError> {
        let namespace = namespace.clone();
        self.mutate(
            authorizer,
            context,
            expected_generation,
            MutationKind::Revoke,
            move |registry, leases| {
                registry.resolve(&namespace)?;
                *registry = rebuilt(registry, None, Some(&namespace))?;
                leases.remove(&namespace);
                Ok(namespace)
            },
        )
    }

    /// Grants a lease on an existing namespace: the entry stays in
    /// directory reads until `now + term_seconds`, then expires
    /// unless renewed. Granting on a namespace that already holds a
    /// *live* lease is refused — renew that lease instead; granting
    /// on one whose lease has expired starts a fresh term at `now`.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`], then
    /// [`RegistryStateError::GenerationConflict`], then the record's
    /// `UnknownNamespace` when the name is not defined, then
    /// [`RegistryStateError::LeaseLive`] when a live lease is held,
    /// or [`RegistryStateError::Invalid`] when the term is zero or
    /// the expiry overflows.
    pub fn grant_lease(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        namespace: &NamespaceId,
        now: u64,
        term_seconds: u64,
    ) -> Result<u64, RegistryStateError> {
        let namespace = namespace.clone();
        self.mutate(
            authorizer,
            context,
            expected_generation,
            MutationKind::Lease,
            move |registry, leases| {
                registry.resolve(&namespace)?;
                if term_seconds == 0 {
                    return Err(RegistryStateError::Invalid {
                        field: "lease_term",
                        problem: "is zero",
                    });
                }
                if let Some(lease) = leases.get(&namespace) {
                    if lease.is_live(now) {
                        return Err(RegistryStateError::LeaseLive {
                            namespace: namespace.clone(),
                            expires_at: lease.expires_at,
                        });
                    }
                }
                let expires_at =
                    now.checked_add(term_seconds)
                        .ok_or(RegistryStateError::Invalid {
                            field: "lease_term",
                            problem: "overflows the expiry timestamp",
                        })?;
                leases.insert(namespace.clone(), LeaseRecord { expires_at });
                Ok(namespace)
            },
        )
    }

    /// Renews a live lease: its expiry extends by `term_seconds`
    /// from the current expiry (not from `now`), so renewing early
    /// never shortens the term. A lease that has already expired at
    /// `now` cannot be renewed — grant a fresh lease instead.
    ///
    /// # Errors
    ///
    /// [`RegistryStateError::Unauthorized`], then
    /// [`RegistryStateError::GenerationConflict`], then the record's
    /// `UnknownNamespace` when the name is not defined, then
    /// [`RegistryStateError::NoLease`] when no lease is held,
    /// [`RegistryStateError::LeaseExpired`] when it has expired at
    /// `now`, or [`RegistryStateError::Invalid`] when the term is
    /// zero or the extended expiry overflows.
    pub fn renew_lease(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        namespace: &NamespaceId,
        now: u64,
        term_seconds: u64,
    ) -> Result<u64, RegistryStateError> {
        let namespace = namespace.clone();
        self.mutate(
            authorizer,
            context,
            expected_generation,
            MutationKind::Renew,
            move |registry, leases| {
                registry.resolve(&namespace)?;
                if term_seconds == 0 {
                    return Err(RegistryStateError::Invalid {
                        field: "lease_term",
                        problem: "is zero",
                    });
                }
                let Some(lease) = leases.get_mut(&namespace) else {
                    return Err(RegistryStateError::NoLease {
                        namespace: namespace.clone(),
                    });
                };
                if !lease.is_live(now) {
                    return Err(RegistryStateError::LeaseExpired {
                        namespace: namespace.clone(),
                        expires_at: lease.expires_at,
                        now,
                    });
                }
                lease.expires_at = lease.expires_at.checked_add(term_seconds).ok_or(
                    RegistryStateError::Invalid {
                        field: "lease_term",
                        problem: "overflows the expiry timestamp",
                    },
                )?;
                Ok(namespace)
            },
        )
    }

    /// The one transition every mutation goes through: authorize,
    /// check the generation, apply, then — only on success — step
    /// the generation once and audit.
    fn mutate(
        &mut self,
        authorizer: &dyn RegistryAuthorizer,
        context: &MutationContext,
        expected_generation: u64,
        mutation: MutationKind,
        apply: impl FnOnce(
            &mut LocalRegistry,
            &mut std::collections::BTreeMap<NamespaceId, LeaseRecord>,
        ) -> Result<NamespaceId, RegistryStateError>,
    ) -> Result<u64, RegistryStateError> {
        authorizer.authorize(context, self.registry.id(), mutation)?;
        if expected_generation != self.generation {
            return Err(RegistryStateError::GenerationConflict {
                expected: expected_generation,
                actual: self.generation,
            });
        }
        let namespace = apply(&mut self.registry, &mut self.leases)?;
        self.generation += 1;
        self.audit.push(AuditEntry {
            generation: self.generation,
            mutation,
            namespace,
            principal: context.principal().to_owned(),
            tenant_scope: context.tenant_scope().to_owned(),
            authorization_scope: context.authorization_scope().to_owned(),
        });
        Ok(self.generation)
    }

    /// The state as a canonical CBOR value.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let (registry_kind, registry_id) = match self.registry.id() {
            RegistryId::Server(id) => ("server", id.as_str()),
            RegistryId::Handle(id) => ("handle", id.as_str()),
        };
        let mut entries = vec![
            (text("v"), Value::UInt(STATE_VERSION)),
            (text("registry_kind"), text(registry_kind)),
            (text("registry"), text(registry_id)),
            (text("generation"), Value::UInt(self.generation)),
            (
                text("definitions"),
                Value::Array(
                    self.definitions()
                        .map(NamespaceDefinition::to_value)
                        .collect(),
                ),
            ),
            (
                text("audit"),
                Value::Array(self.audit.iter().map(AuditEntry::to_value).collect()),
            ),
            (
                text("leases"),
                Value::Array(
                    self.leases
                        .iter()
                        .map(|(namespace, lease)| lease.to_value(namespace))
                        .collect(),
                ),
            ),
        ];
        entries.sort_by_cached_key(|(key, _)| encode_canonical(key).unwrap_or_default());
        Value::Map(entries)
    }

    /// The canonical state bytes.
    ///
    /// # Errors
    ///
    /// None in practice; the value model is closed.
    pub fn encode(&self) -> Result<Vec<u8>, RegistryStateError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// Reads a state from canonical bytes.
    ///
    /// # Errors
    ///
    /// Non-canonical bytes, an unknown or missing field, another
    /// version, or a definition or audit entry the record layer
    /// refuses.
    pub fn decode(bytes: &[u8]) -> Result<Self, RegistryStateError> {
        Self::from_value(&decode_canonical(bytes)?)
    }

    /// Reads a state from a decoded value.
    ///
    /// # Errors
    ///
    /// As [`RegistryState::decode`].
    pub fn from_value(value: &Value) -> Result<Self, RegistryStateError> {
        // Peek at `v` before the strict field check: the known key
        // set differs by version (v1 has no `leases` field).
        let version = match value {
            Value::Map(entries) => entries
                .iter()
                .find(|(key, _)| *key == text("v"))
                .and_then(|(_, version)| match version {
                    Value::UInt(version) => Some(*version),
                    _ => None,
                })
                .ok_or(RegistryStateError::Invalid {
                    field: "v",
                    problem: "is missing or is not an unsigned integer",
                })?,
            _ => {
                return Err(RegistryStateError::Invalid {
                    field: "record",
                    problem: "is not a map",
                });
            }
        };
        let known_fields: &[&'static str] = match version {
            STATE_VERSION => &STATE_FIELDS,
            LEGACY_STATE_VERSION => &LEGACY_STATE_FIELDS,
            _ => return Err(RegistryStateError::UnsupportedVersion { version }),
        };
        let fields = field_map(value, known_fields)?;
        if uint_field(&fields, "v")? != version {
            return Err(RegistryStateError::Invalid {
                field: "v",
                problem: "disagrees with itself",
            });
        }
        let registry_id = match string_field(&fields, "registry_kind")? {
            "server" => RegistryId::server(string_field(&fields, "registry")?)?,
            "handle" => RegistryId::handle(string_field(&fields, "registry")?)?,
            _ => {
                return Err(RegistryStateError::Invalid {
                    field: "registry_kind",
                    problem: "is not server or handle",
                });
            }
        };
        let mut registry = LocalRegistry::new(registry_id);
        match fields.get("definitions") {
            Some(Value::Array(definitions)) => {
                for definition in definitions {
                    registry.define(NamespaceDefinition::from_value(definition)?)?;
                }
            }
            _ => {
                return Err(RegistryStateError::Invalid {
                    field: "definitions",
                    problem: "is not an array",
                });
            }
        }
        let mut audit = Vec::new();
        match fields.get("audit") {
            Some(Value::Array(entries)) => {
                for entry in entries {
                    audit.push(AuditEntry::from_value(entry)?);
                }
            }
            _ => {
                return Err(RegistryStateError::Invalid {
                    field: "audit",
                    problem: "is not an array",
                });
            }
        }
        let mut leases = std::collections::BTreeMap::new();
        if version == STATE_VERSION {
            match fields.get("leases") {
                Some(Value::Array(entries)) => {
                    for entry in entries {
                        let (namespace, lease) = LeaseRecord::from_value(entry)?;
                        if registry.resolve(&namespace).is_err() {
                            return Err(RegistryStateError::Invalid {
                                field: "leases",
                                problem: "names a namespace the state does not define",
                            });
                        }
                        if leases.insert(namespace, lease).is_some() {
                            return Err(RegistryStateError::Invalid {
                                field: "leases",
                                problem: "names a namespace twice",
                            });
                        }
                    }
                }
                _ => {
                    return Err(RegistryStateError::Invalid {
                        field: "leases",
                        problem: "is not an array",
                    });
                }
            }
        }
        Ok(Self {
            registry,
            generation: uint_field(&fields, "generation")?,
            audit,
            leases,
        })
    }
}

/// A registry with one definition replaced and/or one removed,
/// rebuilt through the record layer so its invariants (unique
/// names, validated records) are re-checked on the way in.
fn rebuilt(
    registry: &LocalRegistry,
    replace: Option<&NamespaceDefinition>,
    remove: Option<&NamespaceId>,
) -> Result<LocalRegistry, RegistryStateError> {
    let mut next = LocalRegistry::new(registry.id().clone());
    for definition in registry.definitions() {
        if Some(&definition.namespace) == remove {
            continue;
        }
        if let Some(replacement) = replace.filter(|r| r.namespace == definition.namespace) {
            next.define(replacement.clone())?;
        } else {
            next.define(definition.clone())?;
        }
    }
    Ok(next)
}

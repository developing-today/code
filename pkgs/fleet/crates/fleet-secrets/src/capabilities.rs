//! Typed provider-operation capability descriptors (#19788,
//! V3-S02/V3-S13 surface from the fleet-ca crate/API architecture,
//! #9157).
//!
//! The distinction this module exists to pin: **a provider that
//! does not support an operation is a different fact from a
//! configured scope that does not permit it.** Callers get one
//! check — [`ProviderCapabilities::check`] — whose outcome is a
//! typed [`CapabilityCheck`], never a bare boolean and never a
//! success-shaped value for a refused operation.
//!
//! Authority discipline: actions are independent. There is no
//! implication graph — a descriptor (or a scope) that permits
//! [`ProviderAction::Read`] says nothing about writes or private
//! export, and this module offers no conversion that widens one
//! action into another. A generic secret-read capability can
//! therefore never become authority for
//! [`ProviderAction::Create`], [`ProviderAction::Update`],
//! [`ProviderAction::Delete`], [`ProviderAction::ExportPrivate`],
//! or [`ProviderAction::Sign`] by construction, not by convention.
//!
//! The check is pure: it takes no provider port, performs no I/O,
//! and inspects no credential material. An unsupported or
//! out-of-scope action is refused by the check itself, before any
//! provider call can be made — callers run the check first and
//! only touch a port on [`CapabilityCheck::Supported`].
//!
//! Everything reported here is value-free: provider identity,
//! version, action sets, scope names, and numeric limits only —
//! the same discipline as [`crate::SecretError`] and
//! [`crate::provider::ProviderError`].

use std::collections::BTreeSet;

/// One provider operation a caller might attempt. The vocabulary
/// is closed and typed on purpose (architecture v1 §3): a generic
/// "secrets" capability is too broad to check against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderAction {
    /// Resolve one secret value by name (the existing resolver
    /// `get` behaviour). Grants nothing else.
    Read,
    /// List secret names/metadata without reading values (the
    /// existing resolver `list` behaviour).
    ListMetadata,
    /// Create a new secret at the provider.
    Create,
    /// Update an existing secret at the provider.
    Update,
    /// Delete a secret at the provider.
    Delete,
    /// Export private key material out of the provider. Separate
    /// from [`ProviderAction::Read`] by design: reading a
    /// reference or a public value is never export authority.
    ExportPrivate,
    /// Ask the provider to sign with a key it holds.
    Sign,
}

impl ProviderAction {
    /// Every action in the vocabulary, in declaration order. The
    /// capability-matrix oracle iterates this set so a new action
    /// cannot silently escape the matrix.
    pub const ALL: [ProviderAction; 7] = [
        ProviderAction::Read,
        ProviderAction::ListMetadata,
        ProviderAction::Create,
        ProviderAction::Update,
        ProviderAction::Delete,
        ProviderAction::ExportPrivate,
        ProviderAction::Sign,
    ];

    /// The stable golden string for this action: exactly `read`,
    /// `list-metadata`, `create`, `update`, `delete`,
    /// `export-private`, or `sign`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderAction::Read => "read",
            ProviderAction::ListMetadata => "list-metadata",
            ProviderAction::Create => "create",
            ProviderAction::Update => "update",
            ProviderAction::Delete => "delete",
            ProviderAction::ExportPrivate => "export-private",
            ProviderAction::Sign => "sign",
        }
    }

    /// True for the actions that change or expose provider state
    /// beyond reading a value: writes, deletion, private export,
    /// and signing. `Read` and `ListMetadata` are not writes.
    pub fn is_write_or_export(&self) -> bool {
        matches!(
            self,
            ProviderAction::Create
                | ProviderAction::Update
                | ProviderAction::Delete
                | ProviderAction::ExportPrivate
                | ProviderAction::Sign
        )
    }
}

/// A provider's identity as reported in a descriptor: the provider
/// name and, when the provider reports one, its version. Identity
/// is metadata only — no endpoint credential, token, or vault
/// secret ever appears here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderIdentity {
    provider: String,
    version: Option<String>,
}

impl ProviderIdentity {
    pub fn new(provider: impl Into<String>, version: Option<String>) -> ProviderIdentity {
        ProviderIdentity {
            provider: provider.into(),
            version,
        }
    }

    /// The provider name (e.g. `bitwarden`, `1password`).
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// The provider-reported version, when it reports one.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }
}

/// Numeric limits a provider reports for a descriptor's scope of
/// validity. `None` means the provider did not report that limit —
/// it is never read as zero and never as unlimited authority; it
/// only bounds what a report may claim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderLimits {
    /// Largest single secret value, in bytes, when reported.
    pub max_value_bytes: Option<u64>,
    /// Number of secrets in scope, when reported.
    pub max_secrets: Option<u64>,
}

impl ProviderLimits {
    /// No limits reported.
    pub const fn unreported() -> ProviderLimits {
        ProviderLimits {
            max_value_bytes: None,
            max_secrets: None,
        }
    }
}

/// The configured scope a caller operates under: the actions local
/// configuration/policy permits, under an optional scope name
/// (a vault, project, or profile name — an identifier, never a
/// credential). Scope is the second, independent half of the
/// check: a provider may support an action this scope forbids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredScope {
    name: Option<String>,
    permitted: BTreeSet<ProviderAction>,
}

impl ConfiguredScope {
    pub fn new(
        name: Option<String>,
        permitted: impl IntoIterator<Item = ProviderAction>,
    ) -> ConfiguredScope {
        ConfiguredScope {
            name,
            permitted: permitted.into_iter().collect(),
        }
    }

    /// A scope that permits reading values and listing metadata,
    /// and nothing else — the resolver `get/list` shape.
    pub fn read_only(name: Option<String>) -> ConfiguredScope {
        ConfiguredScope::new(name, [ProviderAction::Read, ProviderAction::ListMetadata])
    }

    /// The scope name, when the configuration names one.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// True when this scope permits `action`. Permission for one
    /// action implies nothing about any other action.
    pub fn permits(&self, action: ProviderAction) -> bool {
        self.permitted.contains(&action)
    }

    /// The permitted actions, in vocabulary order.
    pub fn permitted_actions(&self) -> impl Iterator<Item = ProviderAction> + '_ {
        self.permitted.iter().copied()
    }
}

/// The typed outcome of one capability check. The three outcomes
/// are distinct types of fact and are never collapsed:
/// [`CapabilityCheck::Unsupported`] is a statement about the
/// provider, [`CapabilityCheck::InsufficientScope`] is a statement
/// about the configured scope, and only
/// [`CapabilityCheck::Supported`] may proceed to a provider call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityCheck {
    /// The provider supports the action and the scope permits it.
    Supported,
    /// The provider does not support the action at all. Reported
    /// regardless of scope: widening the scope cannot fix it.
    Unsupported { action: ProviderAction },
    /// The provider supports the action, but the configured scope
    /// does not permit it.
    InsufficientScope { action: ProviderAction },
}

impl CapabilityCheck {
    /// The stable golden tag: exactly `supported`, `unsupported`,
    /// or `insufficient-scope`.
    pub fn tag(&self) -> &'static str {
        match self {
            CapabilityCheck::Supported => "supported",
            CapabilityCheck::Unsupported { .. } => "unsupported",
            CapabilityCheck::InsufficientScope { .. } => "insufficient-scope",
        }
    }

    /// True only for [`CapabilityCheck::Supported`].
    pub fn is_supported(&self) -> bool {
        matches!(self, CapabilityCheck::Supported)
    }

    /// The checked action, for a refused outcome; `None` when
    /// supported.
    pub fn refused_action(&self) -> Option<ProviderAction> {
        match self {
            CapabilityCheck::Supported => None,
            CapabilityCheck::Unsupported { action }
            | CapabilityCheck::InsufficientScope { action } => Some(*action),
        }
    }
}

impl std::fmt::Display for CapabilityCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CapabilityCheck::Supported => write!(f, "operation supported and in scope"),
            CapabilityCheck::Unsupported { action } => {
                write!(f, "provider operation unsupported: {}", action.as_str())
            }
            CapabilityCheck::InsufficientScope { action } => {
                write!(f, "configured scope does not permit: {}", action.as_str())
            }
        }
    }
}

/// One provider's capability descriptor: who the provider is, the
/// actions it supports, and the limits it reports. A descriptor is
/// a report, not a handle — it holds no credential material and
/// can perform no provider operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCapabilities {
    identity: ProviderIdentity,
    supported: BTreeSet<ProviderAction>,
    limits: ProviderLimits,
}

impl ProviderCapabilities {
    pub fn new(
        identity: ProviderIdentity,
        supported: impl IntoIterator<Item = ProviderAction>,
        limits: ProviderLimits,
    ) -> ProviderCapabilities {
        ProviderCapabilities {
            identity,
            supported: supported.into_iter().collect(),
            limits,
        }
    }

    /// A read-shaped descriptor: supports exactly
    /// [`ProviderAction::Read`] and
    /// [`ProviderAction::ListMetadata`] — the current resolver
    /// `get/list` behaviour, with no write, export, or signing
    /// authority implied.
    pub fn read_only(identity: ProviderIdentity, limits: ProviderLimits) -> ProviderCapabilities {
        ProviderCapabilities::new(
            identity,
            [ProviderAction::Read, ProviderAction::ListMetadata],
            limits,
        )
    }

    /// The provider identity this descriptor reports.
    pub fn identity(&self) -> &ProviderIdentity {
        &self.identity
    }

    /// The limits this descriptor reports.
    pub fn limits(&self) -> ProviderLimits {
        self.limits
    }

    /// True when the provider supports `action`. Support for one
    /// action implies nothing about any other action.
    pub fn supports(&self, action: ProviderAction) -> bool {
        self.supported.contains(&action)
    }

    /// The supported actions, in vocabulary order.
    pub fn supported_actions(&self) -> impl Iterator<Item = ProviderAction> + '_ {
        self.supported.iter().copied()
    }

    /// The single capability check. Order is the contract:
    /// provider support is judged first, so an action the provider
    /// cannot perform is [`CapabilityCheck::Unsupported`] even
    /// under a scope that would also refuse it; scope is judged
    /// second, so a supported action outside the configured scope
    /// is [`CapabilityCheck::InsufficientScope`]. The check is
    /// pure — it consults no provider port — so both refusals
    /// happen before any provider call.
    pub fn check(&self, action: ProviderAction, scope: &ConfiguredScope) -> CapabilityCheck {
        if !self.supports(action) {
            return CapabilityCheck::Unsupported { action };
        }
        if !scope.permits(action) {
            return CapabilityCheck::InsufficientScope { action };
        }
        CapabilityCheck::Supported
    }
}

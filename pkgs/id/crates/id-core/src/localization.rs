//! Shared, host-side localization catalog for packaged ID apps (#21857.1).
//!
//! The first slice uses Fluent FTL. The host validates an overlay against the
//! packaged message IDs and variables, resolves one locale, and returns plain
//! text plus publisher provenance. The Roc guest receives no localization
//! parser and no writable checklist state through this API.
//!
//! Format decision: Fluent gives the shared Rust host an established parser and
//! formatter with message IDs, variables, selectors, and locale-aware plural
//! selection. The two checklist renderers consume the same resolved output.
//! `MessageFormat` 2 is a Unicode standard, but its documented ICU Java runtime
//! is a technical preview; this slice keeps one formatter for both ID surfaces.
//! See the maintained decision in `pkgs/id/book/design/first-apps.md`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr as _;
use std::sync::Arc;

use fluent_bundle::types::{FluentNumber, FluentNumberOptions, FluentValue};
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use unic_langid::LanguageIdentifier;

/// Stable identifier for the supported message format.
pub const FLUENT_FORMAT_VERSION: &str = "fluent/1";

/// Values passed to Fluent messages by the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MessageArgument {
    /// User-visible text supplied by the host.
    Text(String),
    /// A non-negative count for plural selection.
    Number(u32),
}

/// Named message arguments. The argument names are declared by the packaged
/// base message and cannot be introduced by a community overlay.
pub type MessageArguments = BTreeMap<String, MessageArgument>;

/// Packaged message catalog plus the IDs the application allows a community
/// overlay to translate.
#[derive(Clone, Debug)]
pub struct MessageCatalog {
    app_id: String,
    base_locale: LanguageIdentifier,
    base_resource: Arc<FluentResource>,
    overlay_policy: Arc<OverlayPolicy>,
}

#[derive(Clone, Debug)]
struct OverlayPolicy {
    app_release: String,
    format_version: String,
    translatable_ids: BTreeSet<String>,
    protected_ids: BTreeSet<String>,
    variables_by_id: BTreeMap<String, BTreeSet<String>>,
}

/// Untrusted, user-selected overlay data. It is not used until
/// [`MessageCatalog::validate_overlay`] accepts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommunityOverlay {
    /// Stable overlay record identity.
    pub overlay_id: String,
    /// Publisher identity to show when the overlay is selected.
    pub publisher_id: String,
    /// BCP 47 language tag.
    pub locale: String,
    /// Checklist release this overlay targets.
    pub app_release: String,
    /// Fluent format version this overlay targets.
    pub format_version: String,
    /// FTL resource with translated message values.
    pub source: String,
}

/// Overlay data bound to the validating app after checking its release, format,
/// message IDs, and allowed variables.
#[derive(Clone, Debug)]
pub struct ValidatedOverlay {
    app_id: String,
    overlay_id: String,
    publisher_id: String,
    app_release: String,
    format_version: String,
    locale: LanguageIdentifier,
    resource: Arc<FluentResource>,
    message_ids: BTreeSet<String>,
    overlay_policy: Arc<OverlayPolicy>,
}

impl ValidatedOverlay {
    /// The locale this overlay translates into.
    #[must_use]
    pub const fn locale(&self) -> &LanguageIdentifier {
        &self.locale
    }

    /// The overlay's stable record identity.
    #[must_use]
    pub fn overlay_id(&self) -> &str {
        &self.overlay_id
    }

    /// The publisher shown when the overlay is selected.
    #[must_use]
    pub fn publisher_id(&self) -> &str {
        &self.publisher_id
    }

    /// The application identity this validated overlay is bound to.
    #[must_use]
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// The application release targeted by this validated overlay.
    #[must_use]
    pub fn app_release(&self) -> &str {
        &self.app_release
    }

    /// The Fluent format version targeted by this validated overlay.
    #[must_use]
    pub fn format_version(&self) -> &str {
        &self.format_version
    }

    /// Number of validated translatable messages supplied by this overlay.
    #[must_use]
    pub fn message_count(&self) -> usize {
        self.message_ids.len()
    }

    /// Returns `true` if this overlay supplies a translation for `message_id`.
    #[must_use]
    pub fn has_message(&self, message_id: &str) -> bool {
        self.message_ids.contains(message_id)
    }
}

/// Whether a result came from the package, an overlay, or a named fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionStatus {
    /// The requested locale is the packaged locale.
    PackagedBase,
    /// An explicitly selected community overlay supplied this message.
    CommunityOverlay,
    /// The selected overlay lacks this translatable message; use the base.
    MissingMessageFallback,
    /// No selected overlay supports the requested locale; use the base.
    UnsupportedLocaleFallback,
}

impl ResolutionStatus {
    /// Returns `true` when resolution fell back to the packaged base locale.
    #[must_use]
    pub const fn is_fallback(self) -> bool {
        matches!(
            self,
            Self::MissingMessageFallback | Self::UnsupportedLocaleFallback
        )
    }

    /// Returns `true` when a selected community overlay supplied the message.
    #[must_use]
    pub const fn used_overlay(self) -> bool {
        matches!(self, Self::CommunityOverlay)
    }
}

/// Provenance carried with every resolved message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MessageProvenance {
    /// The message came from the packaged checklist release.
    Packaged {
        /// App identity owning the base catalog.
        app_id: String,
        /// Packaged app release.
        app_release: String,
        /// Catalog format version.
        format_version: String,
        /// Locale whose base resource was formatted.
        locale: String,
    },
    /// The message came from a selected community overlay.
    Community {
        /// Stable overlay record identity.
        overlay_id: String,
        /// Publisher identity.
        publisher_id: String,
        /// App release targeted by the overlay.
        app_release: String,
        /// Catalog format version.
        format_version: String,
        /// Locale whose overlay resource was formatted.
        locale: String,
    },
}

impl MessageProvenance {
    /// Returns `true` when the message came from a community overlay.
    #[must_use]
    pub const fn is_community(&self) -> bool {
        matches!(self, Self::Community { .. })
    }

    /// The locale whose resource produced the formatted message.
    #[must_use]
    pub fn locale(&self) -> &str {
        match self {
            Self::Packaged { locale, .. } | Self::Community { locale, .. } => locale,
        }
    }

    /// The application release associated with the message source.
    #[must_use]
    pub fn app_release(&self) -> &str {
        match self {
            Self::Packaged { app_release, .. } | Self::Community { app_release, .. } => app_release,
        }
    }
}

/// Resolved host text with explicit fallback state and source provenance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedMessage {
    /// Stable message ID from the packaged checklist catalog.
    pub message_id: String,
    /// Locale requested by the reader.
    pub requested_locale: String,
    /// Locale that supplied the formatted text.
    pub resolved_locale: String,
    /// Whether an overlay or a named fallback supplied the message.
    pub status: ResolutionStatus,
    /// Localizer provenance for the displayed message.
    pub provenance: MessageProvenance,
    /// Plain, formatted text for either host renderer.
    pub text: String,
}

impl ResolvedMessage {
    /// Returns `true` when resolution fell back to the packaged base locale.
    #[must_use]
    pub const fn is_fallback(&self) -> bool {
        self.status.is_fallback()
    }

    /// Returns `true` when a selected community overlay supplied this message.
    #[must_use]
    pub const fn used_overlay(&self) -> bool {
        self.status.used_overlay()
    }
}

/// Why a catalog or overlay could not be used.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LocalizationError {
    /// A locale tag is malformed.
    #[error("invalid locale tag {0:?}")]
    InvalidLocale(String),
    /// A Fluent resource has invalid syntax or unsupported constructs.
    #[error("invalid Fluent resource: {0}")]
    InvalidResource(String),
    /// A base message set is not partitioned into allowed and protected IDs.
    #[error("catalog message IDs do not match the declared translatable/protected sets")]
    MessageSetMismatch,
    /// A message ID is both translatable and protected.
    #[error("message ID is both translatable and protected: {0}")]
    ConflictingMessageClass(String),
    /// The catalog does not define this ID.
    #[error("message ID is not in the packaged catalog: {0}")]
    UnknownMessage(String),
    /// An overlay names a protected action or system message.
    #[error("community overlay cannot translate protected message: {0}")]
    ProtectedMessage(String),
    /// An overlay names a message that is not translatable.
    #[error("community overlay contains non-translatable message: {0}")]
    NonTranslatableMessage(String),
    /// An overlay introduced an argument not declared by the packaged message.
    #[error("community overlay uses undeclared variable {variable:?} in {message:?}")]
    UndeclaredVariable {
        /// Message that contains the variable.
        message: String,
        /// Undeclared variable.
        variable: String,
    },
    /// The resource contains an attribute, term, function, reference, or other
    /// construct outside the first slice's safe FTL subset.
    #[error("unsupported Fluent construct in message {0:?}")]
    UnsupportedConstruct(String),
    /// Overlay metadata is incomplete or targets another app release.
    #[error("invalid community overlay metadata: {0}")]
    InvalidOverlay(String),
    /// Formatting failed because the host arguments do not satisfy the pattern.
    #[error("Fluent formatting failed for message {message:?}: {details}")]
    FormatFailure {
        /// Message that could not be formatted.
        message: String,
        /// Fluent formatter diagnostics.
        details: String,
    },
}

impl MessageCatalog {
    /// The application that owns this catalog.
    #[must_use]
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// The packaged base locale.
    #[must_use]
    pub const fn base_locale(&self) -> &LanguageIdentifier {
        &self.base_locale
    }

    /// Packaged application release targeted by this catalog.
    #[must_use]
    pub fn app_release(&self) -> &str {
        &self.overlay_policy.app_release
    }

    /// Fluent format version enforced by this catalog.
    #[must_use]
    pub fn format_version(&self) -> &str {
        &self.overlay_policy.format_version
    }

    /// Number of translatable message IDs declared in this catalog.
    #[must_use]
    pub fn translatable_count(&self) -> usize {
        self.overlay_policy.translatable_ids.len()
    }

    /// Number of protected (non-overridable) message IDs declared in this catalog.
    #[must_use]
    pub fn protected_count(&self) -> usize {
        self.overlay_policy.protected_ids.len()
    }

    /// Validate a packaged base catalog and its translatable/protected IDs.
    pub fn new(
        app_id: impl Into<String>,
        app_release: impl Into<String>,
        format_version: impl Into<String>,
        base_locale: &str,
        base_source: impl Into<String>,
        translatable_ids: BTreeSet<String>,
        protected_ids: BTreeSet<String>,
    ) -> Result<Self, LocalizationError> {
        let app_id = app_id.into();
        let app_release = app_release.into();
        let format_version = format_version.into();
        if app_id.trim().is_empty() || app_release.trim().is_empty() {
            return Err(LocalizationError::InvalidOverlay(
                "app ID and app release are required".to_owned(),
            ));
        }
        if format_version != FLUENT_FORMAT_VERSION {
            return Err(LocalizationError::InvalidOverlay(format!(
                "unsupported format version {format_version:?}"
            )));
        }
        let base_locale = parse_locale(base_locale)?;
        if !translatable_ids.is_disjoint(&protected_ids) {
            let conflict = translatable_ids
                .intersection(&protected_ids)
                .next()
                .cloned()
                .unwrap_or_default();
            return Err(LocalizationError::ConflictingMessageClass(conflict));
        }
        let base_resource = Arc::new(parse_resource(base_source.into())?);
        let variables_by_id = resource_message_variables(&base_resource)?;
        let declared_ids: BTreeSet<String> =
            translatable_ids.union(&protected_ids).cloned().collect();
        let packaged_ids: BTreeSet<String> = variables_by_id.keys().cloned().collect();
        if declared_ids != packaged_ids {
            return Err(LocalizationError::MessageSetMismatch);
        }
        Ok(Self {
            app_id,
            base_locale,
            base_resource,
            overlay_policy: Arc::new(OverlayPolicy {
                app_release,
                format_version,
                translatable_ids,
                protected_ids,
                variables_by_id,
            }),
        })
    }

    /// Parse and validate an untrusted overlay before it can be resolved.
    pub fn validate_overlay(
        &self,
        overlay: CommunityOverlay,
    ) -> Result<ValidatedOverlay, LocalizationError> {
        if overlay.overlay_id.trim().is_empty() || overlay.publisher_id.trim().is_empty() {
            return Err(LocalizationError::InvalidOverlay(
                "overlay ID and publisher ID are required".to_owned(),
            ));
        }
        if overlay.app_release != self.overlay_policy.app_release {
            return Err(LocalizationError::InvalidOverlay(format!(
                "overlay release {:?} does not match app release {:?}",
                overlay.app_release, self.overlay_policy.app_release
            )));
        }
        if overlay.format_version != self.overlay_policy.format_version {
            return Err(LocalizationError::InvalidOverlay(format!(
                "overlay format {:?} does not match catalog format {:?}",
                overlay.format_version, self.overlay_policy.format_version
            )));
        }
        let locale = parse_locale(&overlay.locale)?;
        let resource = Arc::new(parse_resource(overlay.source)?);
        let message_variables = resource_message_variables(&resource)?;
        for (message_id, variables) in &message_variables {
            if self.overlay_policy.protected_ids.contains(message_id) {
                return Err(LocalizationError::ProtectedMessage(message_id.clone()));
            }
            if !self.overlay_policy.translatable_ids.contains(message_id) {
                return Err(LocalizationError::NonTranslatableMessage(
                    message_id.clone(),
                ));
            }
            let allowed = self
                .overlay_policy
                .variables_by_id
                .get(message_id)
                .ok_or_else(|| LocalizationError::UnknownMessage(message_id.clone()))?;
            if let Some(variable) = variables.difference(allowed).next() {
                return Err(LocalizationError::UndeclaredVariable {
                    message: message_id.clone(),
                    variable: variable.clone(),
                });
            }
        }
        Ok(ValidatedOverlay {
            app_id: self.app_id.clone(),
            overlay_id: overlay.overlay_id,
            publisher_id: overlay.publisher_id,
            app_release: overlay.app_release,
            format_version: overlay.format_version,
            locale,
            resource,
            message_ids: message_variables.keys().cloned().collect(),
            overlay_policy: Arc::clone(&self.overlay_policy),
        })
    }

    /// Resolve one message from an explicitly selected overlay or the
    /// packaged base, preserving missing-key and unsupported-locale states.
    pub fn resolve(
        &self,
        requested_locale: &str,
        selected_overlay: Option<&ValidatedOverlay>,
        message_id: &str,
        arguments: &MessageArguments,
    ) -> Result<ResolvedMessage, LocalizationError> {
        if !self.overlay_policy.variables_by_id.contains_key(message_id) {
            return Err(LocalizationError::UnknownMessage(message_id.to_owned()));
        }
        // A catalog's immutable clones share its validation scope. An
        // independently initialized catalog must still verify the policy.
        let selected_overlay = selected_overlay
            .map(|overlay| self.overlay_for_catalog(overlay))
            .transpose()?;
        let requested = LanguageIdentifier::from_str(requested_locale).ok();
        let overlay_matches = selected_overlay.as_deref().filter(|overlay| {
            requested
                .as_ref()
                .is_some_and(|locale| locale == &overlay.locale)
        });
        if let Some(overlay) = overlay_matches {
            if overlay.message_ids.contains(message_id) {
                let text =
                    format_message(&overlay.resource, &overlay.locale, message_id, arguments)?;
                return Ok(ResolvedMessage {
                    message_id: message_id.to_owned(),
                    requested_locale: requested_locale.to_owned(),
                    resolved_locale: overlay.locale.to_string(),
                    status: ResolutionStatus::CommunityOverlay,
                    provenance: MessageProvenance::Community {
                        overlay_id: overlay.overlay_id.clone(),
                        publisher_id: overlay.publisher_id.clone(),
                        app_release: overlay.app_release.clone(),
                        format_version: overlay.format_version.clone(),
                        locale: overlay.locale.to_string(),
                    },
                    text,
                });
            }
            let text = format_message(
                &self.base_resource,
                &self.base_locale,
                message_id,
                arguments,
            )?;
            return Ok(ResolvedMessage {
                message_id: message_id.to_owned(),
                requested_locale: requested_locale.to_owned(),
                resolved_locale: self.base_locale.to_string(),
                status: ResolutionStatus::MissingMessageFallback,
                provenance: self.packaged_provenance(),
                text,
            });
        }
        let status = if requested.as_ref() == Some(&self.base_locale) {
            ResolutionStatus::PackagedBase
        } else {
            ResolutionStatus::UnsupportedLocaleFallback
        };
        let text = format_message(
            &self.base_resource,
            &self.base_locale,
            message_id,
            arguments,
        )?;
        Ok(ResolvedMessage {
            message_id: message_id.to_owned(),
            requested_locale: requested_locale.to_owned(),
            resolved_locale: self.base_locale.to_string(),
            status,
            provenance: self.packaged_provenance(),
            text,
        })
    }

    fn overlay_for_catalog<'a>(
        &self,
        overlay: &'a ValidatedOverlay,
    ) -> Result<Cow<'a, ValidatedOverlay>, LocalizationError> {
        if overlay.app_id != self.app_id {
            return Err(LocalizationError::InvalidOverlay(
                "selected overlay belongs to a different application".to_owned(),
            ));
        }
        if Arc::ptr_eq(&self.overlay_policy, &overlay.overlay_policy) {
            Ok(Cow::Borrowed(overlay))
        } else {
            self.validate_overlay(CommunityOverlay {
                overlay_id: overlay.overlay_id.clone(),
                publisher_id: overlay.publisher_id.clone(),
                locale: overlay.locale.to_string(),
                app_release: overlay.app_release.clone(),
                format_version: overlay.format_version.clone(),
                source: overlay.resource.source().to_owned(),
            })
            .map(Cow::Owned)
        }
    }

    fn packaged_provenance(&self) -> MessageProvenance {
        MessageProvenance::Packaged {
            app_id: self.app_id.clone(),
            app_release: self.overlay_policy.app_release.clone(),
            format_version: self.overlay_policy.format_version.clone(),
            locale: self.base_locale.to_string(),
        }
    }
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn parse_locale(value: &str) -> Result<LanguageIdentifier, LocalizationError> {
    LanguageIdentifier::from_str(value)
        .map_err(|_| LocalizationError::InvalidLocale(value.to_owned()))
}

fn parse_resource(source: String) -> Result<FluentResource, LocalizationError> {
    FluentResource::try_new(source)
        .map_err(|(_, errors)| LocalizationError::InvalidResource(format!("{errors:?}")))
}

fn resource_message_variables(
    resource: &FluentResource,
) -> Result<BTreeMap<String, BTreeSet<String>>, LocalizationError> {
    let mut messages = BTreeMap::new();
    for entry in resource.entries() {
        match entry {
            Entry::Message(message) => {
                if !message.attributes.is_empty() {
                    return Err(LocalizationError::UnsupportedConstruct(
                        message.id.name.to_owned(),
                    ));
                }
                let value = message.value.as_ref().ok_or_else(|| {
                    LocalizationError::UnsupportedConstruct(message.id.name.to_owned())
                })?;
                let variables = pattern_variables(value, message.id.name)?;
                if messages
                    .insert(message.id.name.to_owned(), variables)
                    .is_some()
                {
                    return Err(LocalizationError::InvalidResource(format!(
                        "duplicate message ID {:?}",
                        message.id.name
                    )));
                }
            }
            Entry::Term(term) => {
                return Err(LocalizationError::UnsupportedConstruct(
                    term.id.name.to_owned(),
                ));
            }
            Entry::Junk { .. } => {
                return Err(LocalizationError::InvalidResource(
                    "Fluent parser returned a junk entry".to_owned(),
                ));
            }
            Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => {}
        }
    }
    Ok(messages)
}

fn pattern_variables(
    pattern: &Pattern<&str>,
    message_id: &str,
) -> Result<BTreeSet<String>, LocalizationError> {
    let mut variables = BTreeSet::new();
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_variables(expression, message_id, &mut variables)?;
        }
    }
    Ok(variables)
}

fn expression_variables(
    expression: &Expression<&str>,
    message_id: &str,
    variables: &mut BTreeSet<String>,
) -> Result<(), LocalizationError> {
    match expression {
        Expression::Inline(expression) => inline_variables(expression, message_id, variables),
        Expression::Select { selector, variants } => {
            let InlineExpression::VariableReference { id } = selector else {
                return Err(LocalizationError::UnsupportedConstruct(
                    message_id.to_owned(),
                ));
            };
            variables.insert(id.name.to_owned());
            if variants.is_empty() || !variants.iter().any(|variant| variant.default) {
                return Err(LocalizationError::UnsupportedConstruct(
                    message_id.to_owned(),
                ));
            }
            for variant in variants {
                variables.extend(pattern_variables(&variant.value, message_id)?);
            }
            Ok(())
        }
    }
}

fn inline_variables(
    expression: &InlineExpression<&str>,
    message_id: &str,
    variables: &mut BTreeSet<String>,
) -> Result<(), LocalizationError> {
    match expression {
        InlineExpression::VariableReference { id } => {
            variables.insert(id.name.to_owned());
            Ok(())
        }
        InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => Ok(()),
        InlineExpression::Placeable { expression } => {
            expression_variables(expression, message_id, variables)
        }
        InlineExpression::FunctionReference { .. }
        | InlineExpression::MessageReference { .. }
        | InlineExpression::TermReference { .. } => Err(LocalizationError::UnsupportedConstruct(
            message_id.to_owned(),
        )),
    }
}

fn format_message(
    resource: &FluentResource,
    locale: &LanguageIdentifier,
    message_id: &str,
    arguments: &MessageArguments,
) -> Result<String, LocalizationError> {
    let mut bundle = FluentBundle::new(vec![locale.clone()]);
    bundle
        .add_builtins()
        .map_err(|error| LocalizationError::InvalidResource(format!("{error:?}")))?;
    bundle
        .add_resource(resource)
        .map_err(|errors| LocalizationError::InvalidResource(format!("{errors:?}")))?;
    let message = bundle
        .get_message(message_id)
        .ok_or_else(|| LocalizationError::UnknownMessage(message_id.to_owned()))?;
    let pattern = message
        .value()
        .ok_or_else(|| LocalizationError::UnsupportedConstruct(message_id.to_owned()))?;
    let mut fluent_arguments = FluentArgs::new();
    for (key, value) in arguments {
        match value {
            MessageArgument::Text(value) => fluent_arguments.set(key.as_str(), value.as_str()),
            MessageArgument::Number(value) => fluent_arguments.set(
                key.as_str(),
                FluentValue::Number(FluentNumber::new(
                    f64::from(*value),
                    FluentNumberOptions::default(),
                )),
            ),
        }
    }
    let mut errors = Vec::new();
    let formatted = bundle
        .format_pattern(pattern, Some(&fluent_arguments), &mut errors)
        .into_owned();
    if !errors.is_empty() {
        return Err(LocalizationError::FormatFailure {
            message: message_id.to_owned(),
            details: format!("{errors:?}"),
        });
    }
    Ok(formatted)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use std::borrow::Cow;
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use super::{
        CommunityOverlay, FLUENT_FORMAT_VERSION, LocalizationError, MessageArgument,
        MessageArguments, MessageCatalog, MessageProvenance, ResolutionStatus,
    };

    fn catalog() -> MessageCatalog {
        MessageCatalog::new(
            "checklist",
            "0.1.0",
            FLUENT_FORMAT_VERSION,
            "en-US",
            r"
checklist-title = Checklist for { $name }
item-count = { $count ->
    [one] { $count } item
   *[other] { $count } items
}
empty-state = No items yet
long-label = { $value }
add-action = Add item
capability-prompt = Allow checklist storage
",
            BTreeSet::from([
                "checklist-title".to_owned(),
                "item-count".to_owned(),
                "empty-state".to_owned(),
                "long-label".to_owned(),
            ]),
            BTreeSet::from(["add-action".to_owned(), "capability-prompt".to_owned()]),
        )
        .expect("packaged checklist catalog is valid")
    }

    fn arabic_overlay() -> CommunityOverlay {
        CommunityOverlay {
            overlay_id: "checklist-ar-v1".to_owned(),
            publisher_id: "community:ar-reviewers".to_owned(),
            locale: "ar".to_owned(),
            app_release: "0.1.0".to_owned(),
            format_version: FLUENT_FORMAT_VERSION.to_owned(),
            source: r"
checklist-title = قائمة { $name }
item-count = { $count ->
    [zero] لا عناصر
    [one] عنصر واحد
    [two] عنصران
    [few] { $count } عناصر
    [many] { $count } عنصرًا
   *[other] { $count } عنصر
}
long-label = عنوان عربي طويل { $value }
"
            .to_owned(),
        }
    }

    #[test]
    fn formatted_views_reuse_the_validated_resource_and_keep_fallback() {
        let catalog = catalog();
        let overlay = catalog.validate_overlay(arabic_overlay()).unwrap();
        let cloned = catalog.clone();
        assert!(Arc::ptr_eq(&catalog.base_resource, &cloned.base_resource));
        assert!(Arc::ptr_eq(&overlay.resource, &overlay.clone().resource));
        let args = MessageArguments::from([("count".to_owned(), MessageArgument::Number(2))]);
        let translated = cloned
            .resolve("ar", Some(&overlay), "item-count", &args)
            .unwrap();
        let fallback = cloned
            .resolve("ar", Some(&overlay), "empty-state", &args)
            .unwrap();
        assert_eq!(translated.text, "عنصران");
        assert_eq!(translated.status, ResolutionStatus::CommunityOverlay);
        assert_eq!(fallback.text, "No items yet");
        assert_eq!(fallback.status, ResolutionStatus::MissingMessageFallback);
    }

    #[test]
    fn overlay_validation_is_reused_only_within_the_same_catalog_scope() {
        let original = catalog();
        let selected = original.validate_overlay(arabic_overlay()).unwrap();
        assert!(matches!(
            original.overlay_for_catalog(&selected).unwrap(),
            Cow::Borrowed(value) if std::ptr::eq(value, &selected)
        ));
        assert!(matches!(
            original.overlay_for_catalog(&selected).unwrap(),
            Cow::Borrowed(_)
        ));
        let independent = catalog();
        assert!(matches!(
            independent.overlay_for_catalog(&selected).unwrap(),
            Cow::Owned(_)
        ));
        let args = MessageArguments::from([("count".to_owned(), MessageArgument::Number(2))]);
        let reused = original
            .resolve("ar", Some(&selected), "item-count", &args)
            .unwrap();
        let revalidated = independent
            .resolve("ar", Some(&selected), "item-count", &args)
            .unwrap();
        assert_eq!(reused.status, ResolutionStatus::CommunityOverlay);
        assert_eq!(reused.text, "عنصران");
        assert_eq!(reused, revalidated);
    }

    #[test]
    fn fluent_overlay_formats_plural_and_carries_publisher_provenance() {
        // Oracle: Fluent selects the Arabic `two` variant for count 2, and
        // the result keeps the selected overlay's identity and publisher.
        let catalog = catalog();
        let overlay = catalog
            .validate_overlay(arabic_overlay())
            .expect("the translated FTL uses only declared message IDs and variables");
        let arguments = MessageArguments::from([
            ("count".to_owned(), MessageArgument::Number(2)),
            ("name".to_owned(), MessageArgument::Text("Nadia".to_owned())),
        ]);

        let title = catalog
            .resolve("ar", Some(&overlay), "checklist-title", &arguments)
            .expect("the selected overlay formats");
        let count = catalog
            .resolve("ar", Some(&overlay), "item-count", &arguments)
            .expect("the selected plural formats");

        assert_eq!(title.status, ResolutionStatus::CommunityOverlay);
        assert!(title.text.contains("قائمة"));
        assert_eq!(count.status, ResolutionStatus::CommunityOverlay);
        assert!(count.text.contains("عنصران"));
        assert_eq!(
            count.provenance,
            MessageProvenance::Community {
                overlay_id: "checklist-ar-v1".to_owned(),
                publisher_id: "community:ar-reviewers".to_owned(),
                app_release: "0.1.0".to_owned(),
                format_version: FLUENT_FORMAT_VERSION.to_owned(),
                locale: "ar".to_owned(),
            }
        );
    }

    #[test]
    fn test_explicit_overlay_matches_canonical_locale_but_not_other_scripts_or_regions() {
        let catalog = catalog();
        let overlay = catalog
            .validate_overlay(CommunityOverlay {
                overlay_id: "checklist-zh-hant-tw-v1".to_owned(),
                publisher_id: "community:zh-reviewers".to_owned(),
                locale: "zH-haNT-tW".to_owned(),
                app_release: "0.1.0".to_owned(),
                format_version: FLUENT_FORMAT_VERSION.to_owned(),
                source: "empty-state = 尚無項目".to_owned(),
            })
            .unwrap();
        let args = MessageArguments::new();
        let requested = "ZH-HANT-tw";
        let displayed = catalog
            .resolve(requested, Some(&overlay), "empty-state", &args)
            .unwrap();
        assert_eq!(displayed.requested_locale, requested);
        assert_eq!(displayed.resolved_locale, "zh-Hant-TW");
        assert_eq!(displayed.status, ResolutionStatus::CommunityOverlay);
        assert_eq!(displayed.text, "尚無項目");
        assert!(matches!(
            displayed.provenance,
            MessageProvenance::Community { locale, .. } if locale == "zh-Hant-TW"
        ));

        for different in ["zh-Hans-TW", "zh-Hant-HK", "zh-Hant", "zh"] {
            let fallback = catalog
                .resolve(different, Some(&overlay), "empty-state", &args)
                .unwrap();
            assert_eq!(fallback.requested_locale, different);
            assert_eq!(fallback.resolved_locale, "en-US");
            assert_eq!(fallback.status, ResolutionStatus::UnsupportedLocaleFallback);
            assert_eq!(fallback.text, "No items yet");
            assert!(matches!(
                fallback.provenance,
                MessageProvenance::Packaged { locale, .. } if locale == "en-US"
            ));
        }
    }

    #[test]
    fn missing_message_and_unsupported_locale_have_distinct_fallback_states() {
        // Oracle: missing overlay keys fall back to base for a supported locale;
        // a locale with no selected overlay is reported as unsupported.
        let catalog = catalog();
        let overlay = catalog
            .validate_overlay(arabic_overlay())
            .expect("overlay is valid");
        let arguments = MessageArguments::from([(
            "value".to_owned(),
            MessageArgument::Text("item id stays with the app".to_owned()),
        )]);

        let missing = catalog
            .resolve(
                "ar",
                Some(&overlay),
                "empty-state",
                &MessageArguments::new(),
            )
            .expect("missing key falls back to the packaged catalog");
        let unsupported = catalog
            .resolve("fr-CA", None, "empty-state", &MessageArguments::new())
            .expect("unsupported locale has an explicit base fallback");
        let long = catalog
            .resolve("ar", Some(&overlay), "long-label", &arguments)
            .expect("long text is not truncated by the catalog");

        assert_eq!(missing.text, "No items yet");
        assert_eq!(missing.status, ResolutionStatus::MissingMessageFallback);
        assert_eq!(
            unsupported.status,
            ResolutionStatus::UnsupportedLocaleFallback
        );
        assert_eq!(unsupported.resolved_locale, "en-US");
        assert!(long.text.contains("عنوان عربي طويل"));
        assert!(long.text.contains("item id stays with the app"));
    }

    #[test]
    fn overlay_cannot_change_protected_messages_or_introduce_variables() {
        // Oracle: translations are limited to allow-listed message IDs and
        // variables declared by the packaged message.
        let catalog = catalog();
        let protected = CommunityOverlay {
            source: "add-action = Destroy checklist".to_owned(),
            ..arabic_overlay()
        };
        let extra_variable = CommunityOverlay {
            source: "checklist-title = أهلا { $private_note }".to_owned(),
            ..arabic_overlay()
        };

        assert!(matches!(
            catalog.validate_overlay(protected),
            Err(LocalizationError::ProtectedMessage(id)) if id == "add-action"
        ));
        assert!(matches!(
            catalog.validate_overlay(extra_variable),
            Err(LocalizationError::UndeclaredVariable { message, variable })
                if message == "checklist-title" && variable == "private_note"
        ));
        let record_key = CommunityOverlay {
            source: "checklist-item-id = replacement-id\nchecklist-event-id = forged-event"
                .to_owned(),
            ..arabic_overlay()
        };
        assert!(matches!(
            catalog.validate_overlay(record_key),
            Err(LocalizationError::NonTranslatableMessage(id))
                if id == "checklist-item-id" || id == "checklist-event-id"
        ));
    }

    proptest::proptest! {
        #[test]
        fn arbitrary_overlay_text_cannot_add_host_record_keys(value in "[A-Za-z0-9_-]{1,48}") {
            // Oracle: message keys outside the packaged allow-list are
            // rejected regardless of the translated value they contain.
            let catalog = catalog();
            let overlay = CommunityOverlay {
                source: format!("checklist-event-id = {value}"),
                ..arabic_overlay()
            };
            proptest::prop_assert!(matches!(
                catalog.validate_overlay(overlay),
                Err(LocalizationError::NonTranslatableMessage(_))
            ));
        }
    }

    #[test]
    fn overlays_are_bound_to_the_packaged_release_and_format_version() {
        // Oracle: overlays from another release or format are rejected before
        // the formatter can serve any of their text.
        let catalog = catalog();
        let wrong_release = CommunityOverlay {
            app_release: "0.2.0".to_owned(),
            ..arabic_overlay()
        };
        let wrong_format = CommunityOverlay {
            format_version: "fluent/2".to_owned(),
            ..arabic_overlay()
        };

        assert!(matches!(
            catalog.validate_overlay(wrong_release),
            Err(LocalizationError::InvalidOverlay(_))
        ));
        assert!(matches!(
            catalog.validate_overlay(wrong_format),
            Err(LocalizationError::InvalidOverlay(_))
        ));
    }

    #[test]
    fn validated_overlay_cannot_cross_catalog_trust_boundaries() {
        // Oracle: the receiving catalog, not the catalog that originally
        // validated the overlay, owns every protected ID and variable policy.
        let original = catalog();
        let overlay = original
            .validate_overlay(arabic_overlay())
            .expect("valid overlay");
        let arguments = MessageArguments::from([(
            "name".to_owned(),
            MessageArgument::Text("Nadia".to_owned()),
        )]);
        let mut protected = original.clone();
        let policy = Arc::make_mut(&mut protected.overlay_policy);
        policy.translatable_ids.remove("checklist-title");
        policy.protected_ids.insert("checklist-title".to_owned());
        assert!(matches!(
            protected.resolve("ar", Some(&overlay), "checklist-title", &arguments),
            Err(LocalizationError::ProtectedMessage(_))
        ));
        let mut next_release = original.clone();
        Arc::make_mut(&mut next_release.overlay_policy).app_release = "0.2.0".to_owned();
        assert!(matches!(
            next_release.resolve("ar", Some(&overlay), "checklist-title", &arguments),
            Err(LocalizationError::InvalidOverlay(_))
        ));
        let mut fewer_variables = original;
        Arc::make_mut(&mut fewer_variables.overlay_policy)
            .variables_by_id
            .insert("checklist-title".to_owned(), BTreeSet::new());
        assert!(matches!(
            fewer_variables.resolve("ar", Some(&overlay), "checklist-title", &arguments),
            Err(LocalizationError::UndeclaredVariable { .. })
        ));
    }

    #[test]
    fn selected_overlay_is_bound_to_its_app_at_the_same_release() {
        let original = catalog();
        let overlay = original
            .validate_overlay(arabic_overlay())
            .expect("valid selection");
        let arguments = MessageArguments::from([(
            "name".to_owned(),
            MessageArgument::Text("Nadia".to_owned()),
        )]);
        let mut other_app = original.clone();
        other_app.app_id = "separate-checklist".to_owned();
        assert!(matches!(
            other_app.resolve("ar", Some(&overlay), "checklist-title", &arguments),
            Err(LocalizationError::InvalidOverlay(_))
        ));

        let selected = original
            .resolve("ar", Some(&overlay), "checklist-title", &arguments)
            .expect("matching app uses the selected locale");
        assert_eq!(selected.status, ResolutionStatus::CommunityOverlay);
        let unselected = original
            .resolve("ar", None, "checklist-title", &arguments)
            .expect("packaged fallback if no overlay was selected");
        assert_eq!(
            unselected.status,
            ResolutionStatus::UnsupportedLocaleFallback
        );
    }

    #[test]
    fn packaged_plural_uses_base_locale_when_no_overlay_is_selected() {
        // Oracle: the packaged English one/other variants format count=2 as
        // the exact base message with packaged provenance.
        let catalog = catalog();
        let arguments = MessageArguments::from([("count".to_owned(), MessageArgument::Number(2))]);
        let message = catalog
            .resolve("en-US", None, "item-count", &arguments)
            .expect("base Fluent message formats");

        assert!(message.text.contains('2'));
        assert!(message.text.contains("items"));
        assert_eq!(message.status, ResolutionStatus::PackagedBase);
        assert_eq!(
            message.provenance,
            MessageProvenance::Packaged {
                app_id: "checklist".to_owned(),
                app_release: "0.1.0".to_owned(),
                format_version: FLUENT_FORMAT_VERSION.to_owned(),
                locale: "en-US".to_owned(),
            }
        );
    }

    #[test]
    fn catalog_overlay_and_resolution_inspection_helpers() -> Result<(), LocalizationError> {
        let catalog = catalog();
        assert_eq!(catalog.app_release(), "0.1.0");
        assert_eq!(catalog.format_version(), FLUENT_FORMAT_VERSION);
        assert_eq!(catalog.translatable_count(), 4);
        assert_eq!(catalog.protected_count(), 2);

        let overlay = catalog.validate_overlay(arabic_overlay())?;
        assert_eq!(overlay.app_id(), "checklist");
        assert_eq!(overlay.app_release(), "0.1.0");
        assert_eq!(overlay.format_version(), FLUENT_FORMAT_VERSION);
        assert_eq!(overlay.message_count(), 3);
        assert!(overlay.has_message("item-count"));
        assert!(!overlay.has_message("empty-state"));

        let args = MessageArguments::from([("count".to_owned(), MessageArgument::Number(2))]);
        let translated = catalog.resolve("ar", Some(&overlay), "item-count", &args)?;
        assert!(translated.used_overlay());
        assert!(!translated.is_fallback());
        assert!(translated.provenance.is_community());
        assert_eq!(translated.provenance.locale(), "ar");
        assert_eq!(translated.provenance.app_release(), "0.1.0");

        let fallback = catalog.resolve("ar", Some(&overlay), "empty-state", &args)?;
        assert!(!fallback.used_overlay());
        assert!(fallback.is_fallback());
        assert!(!fallback.provenance.is_community());
        assert_eq!(fallback.provenance.locale(), "en-US");
        assert_eq!(fallback.provenance.app_release(), "0.1.0");

        let unsupported = catalog.resolve("fr", Some(&overlay), "empty-state", &args)?;
        assert!(unsupported.is_fallback());
        assert!(!unsupported.used_overlay());

        let base = catalog.resolve("en-US", None, "empty-state", &args)?;
        assert!(!base.is_fallback());
        assert!(!base.used_overlay());
        Ok(())
    }
}

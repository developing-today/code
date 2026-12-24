//! Endpoint registration and owner configuration (design #5805, §2 and
//! §4; slice #13758).
//!
//! An endpoint is usable only after [`register`] accepts it. Registration
//! is two checks, both pure so they can be tested without a network:
//!
//! 1. **The owner's configuration** ([`EndpointConfig::validate`]): the
//!    source alias and the exposed schema are plain names, the base URL is
//!    HTTPS (plain `http://` only on a loopback host, §2) and carries no
//!    user info, query, or fragment, the credential reference is set, and
//!    every collection allowlist passes
//!    [`CollectionAllowlist::validate`] and names the exposed schema. This
//!    check needs nothing from the source, so a transport can run it before
//!    it sends a credential anywhere.
//! 2. **The live endpoint**, as reported by an [`EndpointProbe`] that the
//!    transport fills (#13763): the `PostgREST` `db-schemas` setting must
//!    list exactly the one exposed schema (§2, §4 layer 3), and the
//!    credential's role may hold nothing on that schema beyond `SELECT` on
//!    the relations named by the configured collections and `USAGE` on the
//!    schema itself — `INSERT`, `UPDATE`, `DELETE`, `EXECUTE`, or any
//!    other privilege is a registration error, and so is `SELECT` on a
//!    relation no collection configures (#15044): §4 requires each layer
//!    to check the others independently, so the database role itself must
//!    not be able to read an unlisted relation even if the adapter
//!    allowlist is bypassed or the credential is used separately
//!    (§4 layer 2, §9 invariant 9).
//!
//! A [`RegisteredEndpoint`] can only be built by [`register`], so holding
//! one is proof that both checks passed. Registration errors are for the
//! owner; none of them carries the credential reference.

use std::collections::BTreeSet;
use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::allowlist::{CollectionAllowlist, is_plain_identifier};
use crate::translate::Translator;

/// The owner's local configuration for one Postgres-over-HTTP endpoint.
///
/// It stays in local endpoint configuration and never goes into shared
/// provenance (§2): the ID-level reference
/// `id://foreign/postgres/<alias>/<schema>.<relation>` carries only the
/// alias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndpointConfig {
    /// The source alias used in `id://foreign/postgres/<alias>/...`.
    pub alias: String,
    /// The `PostgREST` base URL. HTTPS, or plain HTTP on a loopback host.
    pub base_url: String,
    /// The one schema the endpoint exposes, sent as `Accept-Profile`.
    pub schema: String,
    /// A reference to the JWT or API key, resolved just before each
    /// request. Never the secret itself, and never placed in a URL, log,
    /// or error.
    pub credential_ref: String,
    /// The owner's collection allowlists. Each must name `schema`.
    pub collections: Vec<CollectionAllowlist>,
}

/// One kind of Postgres object a privilege can be granted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    /// The exposed schema itself.
    Schema,
    /// A table, view, or materialized view in the exposed schema.
    Relation,
    /// A function or procedure in the exposed schema.
    Function,
    /// A sequence in the exposed schema.
    Sequence,
    /// Any other object (a type, a domain, a large object, ...).
    Other,
}

impl ObjectKind {
    /// Stable snake_case label for structured logs and telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Relation => "relation",
            Self::Function => "function",
            Self::Sequence => "sequence",
            Self::Other => "other",
        }
    }
}

/// A Postgres privilege, as reported by the probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Privilege {
    /// `SELECT`.
    Select,
    /// `INSERT`.
    Insert,
    /// `UPDATE`.
    Update,
    /// `DELETE`.
    Delete,
    /// `TRUNCATE`.
    Truncate,
    /// `REFERENCES`.
    References,
    /// `TRIGGER`.
    Trigger,
    /// `EXECUTE`.
    Execute,
    /// `USAGE`.
    Usage,
    /// `CREATE`.
    Create,
    /// `MAINTAIN`.
    Maintain,
}

impl Privilege {
    /// The privilege's SQL keyword.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Select => "SELECT",
            Self::Insert => "INSERT",
            Self::Update => "UPDATE",
            Self::Delete => "DELETE",
            Self::Truncate => "TRUNCATE",
            Self::References => "REFERENCES",
            Self::Trigger => "TRIGGER",
            Self::Execute => "EXECUTE",
            Self::Usage => "USAGE",
            Self::Create => "CREATE",
            Self::Maintain => "MAINTAIN",
        }
    }

    /// Whether this privilege is strictly read-only (`SELECT` or `USAGE`).
    #[must_use]
    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::Select | Self::Usage)
    }
}

/// One privilege the credential's role holds on an object in the exposed
/// schema, directly or through a role it inherits or `PUBLIC`.
///
/// The probe identifies an object by its bare name within the exposed
/// schema — grants carry no schema qualifier, because registration only
/// ever asks about the one exposed schema, and a relation grant matches
/// a configured collection by exact name equality. The probe reports the
/// role's *effective* privileges: a grant the role holds only through an
/// inherited role or through `PUBLIC` appears here exactly like a direct
/// grant, so the unlisted-relation check in [`check_probe`] covers
/// inherited and `PUBLIC` grants with no special case.
///
/// View-kind limitation: [`ObjectKind::Relation`] covers tables, views,
/// and materialized views indistinguishably — Postgres privilege
/// catalogs grant on all three the same way, and the probe does not
/// report which kind a named relation is. Registration therefore cannot
/// (and does not try to) refuse `SELECT` on a configured collection
/// because the underlying object is a table rather than a view; the
/// check is purely that the *name* is a configured collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleGrant {
    /// What kind of object the grant is on.
    pub kind: ObjectKind,
    /// The object's name within the exposed schema (the schema's own name
    /// for [`ObjectKind::Schema`]).
    pub object: String,
    /// The privilege held.
    pub privilege: Privilege,
}

/// What the transport read from the live endpoint at registration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndpointProbe {
    /// The schemas the `PostgREST` endpoint serves (its `db-schemas`
    /// setting, or the schema list its schema probe returns).
    pub db_schemas: Vec<String>,
    /// Every privilege the credential's role effectively holds on the
    /// exposed schema and the objects in it, including privileges held
    /// through inherited roles or `PUBLIC` (see [`RoleGrant`]).
    pub role_grants: Vec<RoleGrant>,
}

/// Why registration refused an endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistrationError {
    /// The source alias is empty or has characters other than ASCII
    /// letters, digits, `-`, and `_`.
    InvalidAlias,
    /// The exposed schema is not a plain identifier.
    InvalidSchema,
    /// The base URL is neither HTTPS nor plain HTTP on a loopback host.
    InsecureBaseUrl,
    /// The base URL cannot be parsed as `scheme://host[:port][/path]`.
    MalformedBaseUrl(&'static str),
    /// The base URL carries user info, which would put a credential in a
    /// URL (§9 invariant 4).
    BaseUrlUserinfo,
    /// The base URL carries a query or a fragment.
    BaseUrlQueryOrFragment,
    /// The credential reference is empty.
    MissingCredentialRef,
    /// No collection is configured.
    NoCollections,
    /// A collection allowlist failed [`CollectionAllowlist::validate`].
    InvalidCollection {
        /// The collection's relation name.
        relation: String,
        /// The validation failure.
        reason: String,
    },
    /// A collection names a schema other than the exposed one.
    CollectionSchemaMismatch {
        /// The collection's relation name.
        relation: String,
    },
    /// The same relation is configured twice.
    DuplicateCollection {
        /// The repeated relation name.
        relation: String,
    },
    /// A collection declares a row cap of zero.
    ZeroLimit {
        /// The collection's relation name.
        relation: String,
    },
    /// The endpoint does not serve the exposed schema at all.
    ExposedSchemaNotServed,
    /// The endpoint serves schemas besides the exposed one (§9
    /// invariant 9).
    ExtraSchemas {
        /// The extra schemas, sorted.
        schemas: Vec<String>,
    },
    /// The role holds a privilege beyond read access (§4, §9 invariant 9).
    ForbiddenPrivilege {
        /// The object the privilege is on.
        object: String,
        /// The privilege.
        privilege: Privilege,
    },
    /// The role holds `SELECT` on a relation no configured collection
    /// names (§4 layer 2, #15044). Kept distinct from
    /// [`Self::ForbiddenPrivilege`] so the owner can tell "the role can
    /// read something unlisted" apart from "the role can write".
    UnlistedRelationSelect {
        /// The relation's name within the exposed schema.
        relation: String,
    },
}

impl fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAlias => {
                f.write_str("source alias must be non-empty ASCII letters, digits, '-' or '_'")
            }
            Self::InvalidSchema => f.write_str("exposed schema is not a plain identifier"),
            Self::InsecureBaseUrl => {
                f.write_str("base URL must be https, or plain http only on a loopback host")
            }
            Self::MalformedBaseUrl(why) => write!(f, "base URL is malformed: {why}"),
            Self::BaseUrlUserinfo => {
                f.write_str("base URL must not carry user info; use credential_ref")
            }
            Self::BaseUrlQueryOrFragment => {
                f.write_str("base URL must not carry a query or a fragment")
            }
            Self::MissingCredentialRef => f.write_str("credential_ref is empty"),
            Self::NoCollections => f.write_str("no collection is configured"),
            Self::InvalidCollection { relation, reason } => {
                write!(f, "collection {relation:?} is invalid: {reason}")
            }
            Self::CollectionSchemaMismatch { relation } => write!(
                f,
                "collection {relation:?} names a schema other than the exposed schema"
            ),
            Self::DuplicateCollection { relation } => {
                write!(f, "collection {relation:?} is configured more than once")
            }
            Self::ZeroLimit { relation } => {
                write!(f, "collection {relation:?} declares a row cap of 0")
            }
            Self::ExposedSchemaNotServed => {
                f.write_str("the endpoint's db-schemas does not list the exposed schema")
            }
            Self::ExtraSchemas { schemas } => write!(
                f,
                "the endpoint's db-schemas lists schemas besides the exposed one: {}",
                schemas.join(", ")
            ),
            Self::ForbiddenPrivilege { object, privilege } => write!(
                f,
                "the role holds {} on {object:?}; only SELECT on configured collections and USAGE on the schema are allowed",
                privilege.name()
            ),
            Self::UnlistedRelationSelect { relation } => write!(
                f,
                "the role holds SELECT on relation {relation:?}, which no configured collection names; \
                 only SELECT on configured collections is allowed"
            ),
        }
    }
}

impl RegistrationError {
    /// Stable machine-readable error code for structured logs and metrics.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidAlias => "invalid_alias",
            Self::InvalidSchema => "invalid_schema",
            Self::InsecureBaseUrl => "insecure_base_url",
            Self::MalformedBaseUrl(_) => "malformed_base_url",
            Self::BaseUrlUserinfo => "base_url_userinfo",
            Self::BaseUrlQueryOrFragment => "base_url_query_or_fragment",
            Self::MissingCredentialRef => "missing_credential_ref",
            Self::NoCollections => "no_collections",
            Self::InvalidCollection { .. } => "invalid_collection",
            Self::CollectionSchemaMismatch { .. } => "collection_schema_mismatch",
            Self::DuplicateCollection { .. } => "duplicate_collection",
            Self::ZeroLimit { .. } => "zero_limit",
            Self::ExposedSchemaNotServed => "exposed_schema_not_served",
            Self::ExtraSchemas { .. } => "extra_schemas",
            Self::ForbiddenPrivilege { .. } => "forbidden_privilege",
            Self::UnlistedRelationSelect { .. } => "unlisted_relation_select",
        }
    }

    /// Whether this error originated in local owner configuration validation
    /// before any live endpoint probe ran.
    #[must_use]
    pub const fn is_config_error(&self) -> bool {
        !self.is_probe_error()
    }

    /// Whether this error originated from the live endpoint probe check.
    #[must_use]
    pub const fn is_probe_error(&self) -> bool {
        matches!(
            self,
            Self::ExposedSchemaNotServed
                | Self::ExtraSchemas { .. }
                | Self::ForbiddenPrivilege { .. }
                | Self::UnlistedRelationSelect { .. }
        )
    }
}

impl std::error::Error for RegistrationError {}

/// Whether `alias` is a usable source alias for an `id://` reference.
fn is_valid_alias(alias: &str) -> bool {
    !alias.is_empty()
        && alias
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Whether `host` (as written in a URL authority) is a loopback host.
fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Check the base URL's transport rules (§2) without a URL parser.
fn check_base_url(url: &str) -> Result<(), RegistrationError> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(RegistrationError::MalformedBaseUrl(
            "contains whitespace or control characters",
        ));
    }
    let (scheme, rest) = url
        .split_once("://")
        .ok_or(RegistrationError::MalformedBaseUrl("missing scheme"))?;
    let https = scheme.eq_ignore_ascii_case("https");
    if !https && !scheme.eq_ignore_ascii_case("http") {
        return Err(RegistrationError::InsecureBaseUrl);
    }
    if rest.contains('?') || rest.contains('#') {
        return Err(RegistrationError::BaseUrlQueryOrFragment);
    }
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.contains('@') {
        return Err(RegistrationError::BaseUrlUserinfo);
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority
            .find(']')
            .ok_or(RegistrationError::MalformedBaseUrl("unclosed IPv6 host"))?;
        let (host, after) = authority.split_at(end + 1);
        match after.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if after.is_empty() => (host, None),
            None => {
                return Err(RegistrationError::MalformedBaseUrl(
                    "unexpected text after IPv6 host",
                ));
            }
        }
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err(RegistrationError::MalformedBaseUrl("missing host"));
    }
    if let Some(port) = port
        && port.parse::<u16>().is_err()
    {
        return Err(RegistrationError::MalformedBaseUrl("invalid port"));
    }
    if !https && !is_loopback_host(host) {
        return Err(RegistrationError::InsecureBaseUrl);
    }
    Ok(())
}

impl EndpointConfig {
    /// Check the owner's configuration on its own, before anything is
    /// sent to the endpoint.
    pub fn validate(&self) -> Result<(), RegistrationError> {
        if !is_valid_alias(&self.alias) {
            return Err(RegistrationError::InvalidAlias);
        }
        if !is_plain_identifier(&self.schema) {
            return Err(RegistrationError::InvalidSchema);
        }
        check_base_url(&self.base_url)?;
        if self.credential_ref.trim().is_empty() {
            return Err(RegistrationError::MissingCredentialRef);
        }
        if self.collections.is_empty() {
            return Err(RegistrationError::NoCollections);
        }
        let mut seen = BTreeSet::new();
        for collection in &self.collections {
            collection
                .validate()
                .map_err(|reason| RegistrationError::InvalidCollection {
                    relation: collection.relation.clone(),
                    reason,
                })?;
            if collection.schema != self.schema {
                return Err(RegistrationError::CollectionSchemaMismatch {
                    relation: collection.relation.clone(),
                });
            }
            if collection.max_limit == Some(0) {
                return Err(RegistrationError::ZeroLimit {
                    relation: collection.relation.clone(),
                });
            }
            if !seen.insert(collection.relation.as_str()) {
                return Err(RegistrationError::DuplicateCollection {
                    relation: collection.relation.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Check what the probe read from the live endpoint against the exposed
/// schema and the configured collections.
fn check_probe(
    schema: &str,
    collections: &[CollectionAllowlist],
    probe: &EndpointProbe,
) -> Result<(), RegistrationError> {
    if !probe.db_schemas.iter().any(|s| s == schema) {
        return Err(RegistrationError::ExposedSchemaNotServed);
    }
    let extra: BTreeSet<&str> = probe
        .db_schemas
        .iter()
        .map(String::as_str)
        .filter(|s| *s != schema)
        .collect();
    if !extra.is_empty() {
        return Err(RegistrationError::ExtraSchemas {
            schemas: extra.into_iter().map(str::to_owned).collect(),
        });
    }
    // The relation names the role may SELECT: exactly the configured
    // collections. `config.validate` has already run, so every name here
    // is a plain identifier in the exposed schema.
    let listed: BTreeSet<&str> = collections.iter().map(|c| c.relation.as_str()).collect();
    for grant in &probe.role_grants {
        let allowed = matches!(
            (grant.kind, grant.privilege),
            (ObjectKind::Relation, Privilege::Select) | (ObjectKind::Schema, Privilege::Usage)
        );
        if !allowed {
            return Err(RegistrationError::ForbiddenPrivilege {
                object: grant.object.clone(),
                privilege: grant.privilege,
            });
        }
        // A SELECT grant is only allowed on a listed relation (#15044).
        // The probe reports effective grants, so this also refuses SELECT
        // inherited through another role or granted via PUBLIC.
        if grant.kind == ObjectKind::Relation
            && grant.privilege == Privilege::Select
            && !listed.contains(grant.object.as_str())
        {
            return Err(RegistrationError::UnlistedRelationSelect {
                relation: grant.object.clone(),
            });
        }
    }
    Ok(())
}

/// An endpoint that passed registration. Only [`register`] builds one.
#[derive(Debug, Clone)]
pub struct RegisteredEndpoint {
    config: EndpointConfig,
}

impl RegisteredEndpoint {
    /// The source alias.
    pub const fn alias(&self) -> &str {
        self.config.alias.as_str()
    }

    /// The `PostgREST` base URL.
    pub const fn base_url(&self) -> &str {
        self.config.base_url.as_str()
    }

    /// The exposed schema the registration checked; the only value ever
    /// sent as `Accept-Profile` (§9 invariant 2).
    pub const fn schema(&self) -> &str {
        self.config.schema.as_str()
    }

    /// The credential reference, for the transport to resolve just before
    /// each request.
    pub const fn credential_ref(&self) -> &str {
        self.config.credential_ref.as_str()
    }

    /// The registered collection allowlists.
    pub const fn collections(&self) -> &[CollectionAllowlist] {
        self.config.collections.as_slice()
    }

    /// Number of registered collection allowlists.
    #[must_use]
    pub const fn collection_count(&self) -> usize {
        self.config.collections.len()
    }

    /// Look up a registered collection allowlist by relation name.
    #[must_use]
    pub fn collection(&self, relation: &str) -> Option<&CollectionAllowlist> {
        self.config
            .collections
            .iter()
            .find(|collection| collection.relation == relation)
    }

    /// A query translator over the registered collections.
    pub fn translator(&self) -> Translator {
        Translator::new(self.config.collections.clone())
    }
}

/// Register an endpoint: check the owner's configuration, then check what
/// the probe read from the live endpoint. Every refusal happens here, so a
/// misconfigured endpoint never serves a query.
pub fn register(
    config: EndpointConfig,
    probe: &EndpointProbe,
) -> Result<RegisteredEndpoint, RegistrationError> {
    config.validate()?;
    check_probe(&config.schema, &config.collections, probe)?;
    Ok(RegisteredEndpoint { config })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::allowlist::ColumnDecl;

    fn sample_collection(relation: &str) -> CollectionAllowlist {
        CollectionAllowlist {
            schema: "api".to_owned(),
            relation: relation.to_owned(),
            columns: vec![ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            }],
            unique_key: vec!["id".to_owned()],
            max_limit: Some(50),
        }
    }

    #[test]
    fn object_kind_and_privilege_helpers_are_stable() {
        assert_eq!(ObjectKind::Schema.as_str(), "schema");
        assert_eq!(ObjectKind::Relation.as_str(), "relation");
        assert_eq!(ObjectKind::Function.as_str(), "function");
        assert_eq!(ObjectKind::Sequence.as_str(), "sequence");
        assert_eq!(ObjectKind::Other.as_str(), "other");

        assert!(Privilege::Select.is_read_only());
        assert!(Privilege::Usage.is_read_only());
        assert!(!Privilege::Insert.is_read_only());
        assert!(!Privilege::Update.is_read_only());
        assert!(!Privilege::Delete.is_read_only());
        assert!(!Privilege::Execute.is_read_only());
    }

    #[test]
    fn registration_error_codes_and_stage_classification() {
        let cfg_err = RegistrationError::InsecureBaseUrl;
        assert_eq!(cfg_err.code(), "insecure_base_url");
        assert!(cfg_err.is_config_error());
        assert!(!cfg_err.is_probe_error());

        let probe_err = RegistrationError::UnlistedRelationSelect {
            relation: "secrets".to_owned(),
        };
        assert_eq!(probe_err.code(), "unlisted_relation_select");
        assert!(probe_err.is_probe_error());
        assert!(!probe_err.is_config_error());
    }

    #[test]
    fn registered_endpoint_collection_lookup_and_count() {
        let config = EndpointConfig {
            alias: "books-db".to_owned(),
            base_url: "https://pg.example.com".to_owned(),
            schema: "api".to_owned(),
            credential_ref: "vault://pg/books".to_owned(),
            collections: vec![sample_collection("books"), sample_collection("authors")],
        };
        let probe = EndpointProbe {
            db_schemas: vec!["api".to_owned()],
            role_grants: vec![
                RoleGrant {
                    kind: ObjectKind::Schema,
                    object: "api".to_owned(),
                    privilege: Privilege::Usage,
                },
                RoleGrant {
                    kind: ObjectKind::Relation,
                    object: "books".to_owned(),
                    privilege: Privilege::Select,
                },
                RoleGrant {
                    kind: ObjectKind::Relation,
                    object: "authors".to_owned(),
                    privilege: Privilege::Select,
                },
            ],
        };
        let registered = register(config, &probe).unwrap();
        assert_eq!(registered.collection_count(), 2);
        assert_eq!(registered.collection("books").unwrap().relation, "books");
        assert!(registered.collection("missing").is_none());
    }
}

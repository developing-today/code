//! Context hydration contract: safe cross-repository source keys and
//! artifact paths (developing-today/code#9207 slice HYD-02).
//! Pure, persistence-free helpers: no storage, no network, no schema.
//! Identity is the resolved provider/host/stable-repository/resource tuple;
//! display locators never affect it. Artifact names use the HYD-02
//! `fleet.source-key/v1` digest and keep the full name digest within a bound.

use crate::work::contracts::{ContractError, WorkRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

/// Canonical source identity for one linked context source.
///
/// Never derived from a GitHub issue/PR number or locator alone: stable
/// repository/resource IDs are part of the key, so equal display numbers
/// from different repositories remain distinct.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceRef {
    /// `github` (the only registered provider in v1).
    pub provider: String,
    /// Lowercase API host, such as `github.com` or a GHES host.
    pub host: String,
    /// Stable decimal repository ID. Locator names are display-only.
    pub repository_id: String,
    /// A closed HYD-02 resource kind.
    pub resource_kind: String,
    /// Stable remote ID assigned by the provider (not a display number).
    pub remote_id: String,
    /// Pinned lowercase head SHA for a diff, absent for other kinds.
    pub qualifier: Option<String>,
    /// Locator fields are retained for presentation only and never hashed.
    pub display_owner: String,
    pub display_repository: String,
    pub display_number: String,
}

impl SourceRef {
    pub fn new(
        provider: impl Into<String>,
        host: impl Into<String>,
        repository_id: impl Into<String>,
        resource_kind: impl Into<String>,
        remote_id: impl Into<String>,
        qualifier: Option<String>,
        display_owner: impl Into<String>,
        display_repository: impl Into<String>,
        display_number: impl Into<String>,
    ) -> Result<Self, SourceError> {
        let provider = provider.into();
        let host = host.into();
        let repository_id = repository_id.into();
        let resource_kind = resource_kind.into();
        let remote_id = remote_id.into();
        if provider != "github" {
            return Err(SourceError::UnknownProvider(provider));
        }
        validate_host(&host)?;
        validate_decimal_id(&repository_id, "repository_id")?;
        validate_source_segment(&resource_kind, "resource_kind")?;
        if !matches!(
            resource_kind.as_str(),
            "repository"
                | "issue"
                | "pull_request"
                | "issue_comment"
                | "review"
                | "review_comment"
                | "check_run"
                | "commit"
                | "diff"
                | "timeline"
        ) {
            return Err(SourceError::UnknownKind(resource_kind));
        }
        if resource_kind == "diff" {
            validate_decimal_id(&remote_id, "remote_id")?;
            validate_sha(qualifier.as_deref().unwrap_or(""), "qualifier")?;
        } else {
            validate_remote_id(&remote_id, &resource_kind)?;
            if qualifier.is_some() {
                return Err(SourceError::UnexpectedQualifier);
            }
        }
        let source = SourceRef {
            provider,
            host,
            repository_id,
            resource_kind,
            remote_id,
            qualifier,
            display_owner: display_owner.into(),
            display_repository: display_repository.into(),
            display_number: display_number.into(),
        };
        source.validate()?;
        Ok(source)
    }

    /// Re-validate all structural and identity invariants on a `SourceRef`
    /// (including instances deserialized from untrusted offline replay bundles).
    pub fn validate(&self) -> Result<(), SourceError> {
        if self.provider != "github" {
            return Err(SourceError::UnknownProvider(self.provider.clone()));
        }
        validate_host(&self.host)?;
        validate_decimal_id(&self.repository_id, "repository_id")?;
        validate_source_segment(&self.resource_kind, "resource_kind")?;
        if !matches!(
            self.resource_kind.as_str(),
            "repository"
                | "issue"
                | "pull_request"
                | "issue_comment"
                | "review"
                | "review_comment"
                | "check_run"
                | "commit"
                | "diff"
                | "timeline"
        ) {
            return Err(SourceError::UnknownKind(self.resource_kind.clone()));
        }
        if self.resource_kind == "diff" {
            validate_decimal_id(&self.remote_id, "remote_id")?;
            validate_sha(self.qualifier.as_deref().unwrap_or(""), "qualifier")?;
        } else {
            validate_remote_id(&self.remote_id, &self.resource_kind)?;
            if self.qualifier.is_some() {
                return Err(SourceError::UnexpectedQualifier);
            }
        }
        if !self.display_number.is_empty()
            && !self.display_number.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(SourceError::BadDisplayNumber);
        }
        if matches!(
            self.resource_kind.as_str(),
            "issue" | "pull_request" | "diff" | "timeline"
        ) && self.display_number.is_empty()
        {
            return Err(SourceError::BadDisplayNumber);
        }
        Ok(())
    }

    /// Injective canonical tuple string. Locator fields are intentionally absent.
    pub fn source_key(&self) -> String {
        let mut key = format!(
            "{}:{}:r{}:{}:{}",
            self.provider, self.host, self.repository_id, self.resource_kind, self.remote_id
        );
        if let Some(qualifier) = &self.qualifier {
            key.push('@');
            key.push_str(qualifier);
        }
        key
    }

    /// Canonical HYD-02 digest, framed by domain, NUL, and JCS DTO bytes.
    pub fn key_digest(&self) -> String {
        // All DTO strings are validated ASCII; this alphabetically ordered
        // struct serializes to the JCS object form (compact, sorted keys).
        #[derive(Serialize)]
        struct Dto<'a> {
            host: &'a str,
            kind: &'a str,
            provider: &'a str,
            qualifier: Option<&'a str>,
            remote_id: &'a str,
            repository_id: &'a str,
            schema: &'static str,
        }
        let dto = Dto {
            host: &self.host,
            kind: &self.resource_kind,
            provider: &self.provider,
            qualifier: self.qualifier.as_deref(),
            remote_id: &self.remote_id,
            repository_id: &self.repository_id,
            schema: "fleet.source-key/v1",
        };
        let canonical = serde_json::to_vec(&dto).expect("source key DTO is serializable");
        let mut hasher = Sha256::new();
        hasher.update(b"fleet.source-key/v1\0");
        hasher.update(canonical);
        format!("sha256:{}", encode_hex_lower(&hasher.finalize()))
    }
}

fn validate_host(host: &str) -> Result<(), SourceError> {
    if host.is_empty()
        || host.len() > 253
        || host != host.to_ascii_lowercase()
        || !host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        || host.starts_with('.')
        || host.ends_with('.')
        || host.split('.').any(|part| {
            part.is_empty() || part.len() > 63 || part.starts_with('-') || part.ends_with('-')
        })
    {
        return Err(SourceError::BadHost(host.to_string()));
    }
    Ok(())
}

fn validate_decimal_id(value: &str, field: &str) -> Result<(), SourceError> {
    if value.is_empty()
        || !value.bytes().all(|b| b.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
        || value == "0"
    {
        return Err(SourceError::BadStableId {
            field: field.to_string(),
        });
    }
    Ok(())
}

fn validate_sha(value: &str, field: &str) -> Result<(), SourceError> {
    if !matches!(value.len(), 40 | 64)
        || !value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || value.bytes().all(|b| b == b'0')
    {
        return Err(SourceError::BadSha {
            field: field.to_string(),
        });
    }
    Ok(())
}

fn validate_remote_id(value: &str, kind: &str) -> Result<(), SourceError> {
    if kind == "commit" {
        validate_sha(value, "remote_id")
    } else {
        validate_decimal_id(value, "remote_id")
    }
}

/// Segment validation: reject path separators, `..`, control characters
/// and anything that could escape the artifact root or be confused across
/// repositories.
fn validate_source_segment(value: &str, field: &str) -> Result<(), SourceError> {
    if value.is_empty() {
        return Err(SourceError::EmptySegment {
            field: field.to_string(),
        });
    }
    if value.contains('/') || value.contains('\\') {
        return Err(SourceError::PathSeparator {
            field: field.to_string(),
            value: value.to_string(),
        });
    }
    if value == ".." || value == "." {
        return Err(SourceError::DotSegment {
            field: field.to_string(),
            value: value.to_string(),
        });
    }
    if value.contains('\0') || value.chars().any(|c| c.is_control()) {
        return Err(SourceError::ControlChar {
            field: field.to_string(),
        });
    }
    Ok(())
}

/// Collision-resistant, traversal-safe artifact key for one source.
///
/// Format: `<label>--<32-hex name digest>.<ext>`. Labels are derived from
/// the closed resource kind and display number; the digest is never shortened.
pub fn artifact_key(
    source: &SourceRef,
    kind: ArtifactKind,
    extension: &str,
) -> Result<String, SourceError> {
    source.validate()?;
    validate_extension(extension)?;
    let expected_extension = match kind {
        ArtifactKind::Record => "json",
        ArtifactKind::Diff => "patch",
        ArtifactKind::Summary => "md",
    };
    if extension != expected_extension {
        return Err(SourceError::BadExtension {
            extension: extension.to_string(),
        });
    }
    if kind == ArtifactKind::Diff && source.resource_kind != "diff" {
        return Err(SourceError::BadArtifactKind);
    }
    let base_label = match (kind, source.resource_kind.as_str()) {
        (ArtifactKind::Summary, "pull_request") => format!("timeline-pr-{}", source.display_number),
        (ArtifactKind::Summary, "issue") => format!("timeline-issue-{}", source.display_number),
        (_, "repository") => "repo".to_string(),
        (_, "issue") => format!("issue-{}", source.display_number),
        (_, "pull_request") => format!("pr-{}", source.display_number),
        (_, "issue_comment") => "comment".to_string(),
        (_, "review") => "review".to_string(),
        (_, "review_comment") => "review-comment".to_string(),
        (_, "check_run") => "check-run".to_string(),
        (_, "commit") => "commit".to_string(),
        (_, "diff") => format!("diff-pr-{}", source.display_number),
        (_, "timeline") => format!("timeline-{}", source.display_number),
        _ => return Err(SourceError::UnknownKind(source.resource_kind.clone())),
    };
    let label = truncate_label(&base_label, 40);
    let full_digest = source.key_digest();
    let digest = &full_digest["sha256:".len()..][..32];
    Ok(format!("{}--{}.{}", label, digest, extension))
}

fn truncate_label(label: &str, max_bytes: usize) -> String {
    label
        .bytes()
        .take(max_bytes)
        .map(|b| (b as char).to_ascii_lowercase())
        .collect()
}

/// Kind of artifact emitted for one source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtifactKind {
    /// Full source record (JSON).
    Record,
    /// Raw diff/patch bytes.
    Diff,
    /// Concise navigation summary (never evidence of completeness).
    Summary,
}

/// Validate an artifact extension: no path separators, no `..`, no control.
fn validate_extension(extension: &str) -> Result<(), SourceError> {
    if extension.is_empty() {
        return Err(SourceError::EmptyExtension);
    }
    if extension.starts_with('.') {
        return Err(SourceError::DotExtension);
    }
    if extension.contains('/')
        || extension.contains('\\')
        || extension.contains('\0')
        || extension.chars().any(|c| c.is_control())
    {
        return Err(SourceError::BadExtension {
            extension: extension.to_string(),
        });
    }
    Ok(())
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(CHARS[(b >> 4) as usize] as char);
        out.push(CHARS[(b & 0x0f) as usize] as char);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    EmptySegment { field: String },
    PathSeparator { field: String, value: String },
    DotSegment { field: String, value: String },
    ControlChar { field: String },
    EmptyExtension,
    BadExtension { extension: String },
    DotExtension,
    BadHost(String),
    BadStableId { field: String },
    BadSha { field: String },
    UnknownKind(String),
    UnexpectedQualifier,
    BadDisplayNumber,
    UnknownProvider(String),
    BadArtifactKind,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::EmptySegment { field } => {
                write!(f, "empty source segment: {field}")
            }
            SourceError::PathSeparator { field, value } => {
                write!(f, "path separator in source segment {field}: {value:?}")
            }
            SourceError::DotSegment { field, value } => {
                write!(f, "dot segment in source segment {field}: {value:?}")
            }
            SourceError::ControlChar { field } => {
                write!(f, "control character in source segment {field}")
            }
            SourceError::EmptyExtension => write!(f, "empty artifact extension"),
            SourceError::BadExtension { extension } => {
                write!(f, "bad artifact extension: {extension:?}")
            }
            SourceError::DotExtension => write!(f, "dot artifact extension"),
            SourceError::BadHost(host) => write!(f, "bad source host: {host:?}"),
            SourceError::BadStableId { field } => write!(f, "bad stable source id: {field}"),
            SourceError::BadSha { field } => write!(f, "bad source SHA: {field}"),
            SourceError::UnknownKind(kind) => write!(f, "unknown source kind: {kind}"),
            SourceError::UnexpectedQualifier => write!(f, "unexpected source qualifier"),
            SourceError::BadDisplayNumber => write!(f, "bad display number"),
            SourceError::UnknownProvider(provider) => {
                write!(f, "unknown source provider: {provider}")
            }
            SourceError::BadArtifactKind => write!(f, "artifact kind does not match source kind"),
        }
    }
}

impl std::error::Error for SourceError {}

impl From<SourceError> for ContractError {
    fn from(err: SourceError) -> Self {
        ContractError::InvalidSchema {
            detail: err.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn repo_a() -> SourceRef {
        SourceRef::new(
            "github",
            "github.com",
            "123",
            "pull_request",
            "987654",
            None,
            "Alpha",
            "Repo",
            "231",
        )
        .unwrap()
    }
    fn repo_b() -> SourceRef {
        SourceRef::new(
            "github",
            "github.com",
            "456",
            "pull_request",
            "987654",
            None,
            "Beta",
            "Repo",
            "231",
        )
        .unwrap()
    }

    fn issue(repository_id: &str, owner: &str, repository: &str, number: &str) -> SourceRef {
        SourceRef::new(
            "github",
            "github.com",
            repository_id,
            "issue",
            "987654",
            None,
            owner,
            repository,
            number,
        )
        .unwrap()
    }

    proptest! {
        /// Oracle: changing locator owner/name/number preserves the approved
        /// source tuple digest, and every generated filename keeps its full
        /// digest within the lowercase ASCII bound.
        #[test]
        fn pmo_hyd_source_identity_ignores_display_locators(
            owner in any::<String>(),
            repository in any::<String>(),
            number in "[0-9]{1,64}",
        ) {
            let original = issue("123", "original", "repo", "1");
            let relabeled = issue("123", &owner, &repository, &number);
            prop_assert_eq!(original.source_key(), relabeled.source_key());
            prop_assert_eq!(original.key_digest(), relabeled.key_digest());

            let name = artifact_key(&relabeled, ArtifactKind::Record, "json").unwrap();
            prop_assert!(name.len() <= 96);
            prop_assert!(name.is_ascii() && name.bytes().all(|b| !b.is_ascii_uppercase()));
            let digest = relabeled.key_digest();
            let expected_suffix = format!("--{}.json", &digest["sha256:".len()..][..32]);
            prop_assert!(name.ends_with(&expected_suffix));
        }

        /// Oracle: distinct stable repository IDs remain distinct even when
        /// all display and remote fields match.
        #[test]
        fn pmo_hyd_repository_ids_are_identity_bearing(
            left in "[1-9][0-9]{0,20}",
            right in "[1-9][0-9]{0,20}",
        ) {
            prop_assume!(left != right);
            let a = issue(&left, "owner", "repo", "10");
            let b = issue(&right, "owner", "repo", "10");
            prop_assert_ne!(a.key_digest(), b.key_digest());
        }
    }

    /// Existing safety oracle plus the HYD-02 stable repository tuple.
    #[test]
    fn pmo_hyd_artifact_keys_are_repo_scoped_and_traversal_safe() {
        // Same PR number in two repositories -> distinct keys.
        let a = artifact_key(&repo_a(), ArtifactKind::Record, "json").unwrap();
        let b = artifact_key(&repo_b(), ArtifactKind::Record, "json").unwrap();
        assert_ne!(a, b, "same PR number in two repos must not collide");
        assert!(a.starts_with("pr-231--"));
        assert!(a.ends_with(".json"));
        assert_eq!(a.len(), "pr-231--".len() + 32 + ".json".len());
        // Digest suffix present and deterministic.
        let a2 = artifact_key(&repo_a(), ArtifactKind::Record, "json").unwrap();
        assert_eq!(a, a2, "same source yields deterministic key");

        // `..` / traversal input is rejected.
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "issue",
                "5/..",
                None,
                "..",
                "repo",
                "5"
            )
            .is_err()
        );
        assert!(
            SourceRef::new(
                "github", "../host", "123", "issue", "5", None, "owner", "repo", "5"
            )
            .is_err()
        );

        // Control characters rejected.
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "issue",
                "5\0x",
                None,
                "owner",
                "repo",
                "5"
            )
            .is_err()
        );
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "issue",
                "5\x1b",
                None,
                "owner",
                "repo",
                "5"
            )
            .is_err()
        );

        // Invalid stable repository IDs rejected before they can alias.
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "0",
                "issue",
                "5",
                None,
                "",
                "repo",
                "5"
            )
            .is_err()
        );
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "001",
                "issue",
                "5",
                None,
                "owner",
                "repo",
                "5"
            )
            .is_err()
        );

        // Repository locator renames are display-only; the stable ID wins.
        let long_a = SourceRef::new(
            "github",
            "github.com",
            "789",
            "issue",
            "42",
            None,
            "owner",
            "a-long-ünïcode-repo-name-🚀",
            "42",
        )
        .unwrap();
        let long_b = SourceRef::new(
            "github",
            "github.com",
            "789",
            "issue",
            "42",
            None,
            "owner",
            "a-long-unicode-repo-name-🚀",
            "42",
        )
        .unwrap();
        assert_eq!(
            long_a.key_digest(),
            long_b.key_digest(),
            "locator rename does not change identity"
        );

        // Different resource kind / remote id -> distinct keys.
        assert_ne!(
            artifact_key(&repo_a(), ArtifactKind::Record, "json").unwrap(),
            artifact_key(
                &SourceRef::new(
                    "github",
                    "github.com",
                    "123",
                    "issue",
                    "987654",
                    None,
                    "alpha",
                    "repo",
                    "231"
                )
                .unwrap(),
                ArtifactKind::Record,
                "json"
            )
            .unwrap(),
            "different resource kind is distinct"
        );

        // Bad extensions rejected.
        assert!(artifact_key(&repo_a(), ArtifactKind::Record, "../evil").is_err());
        assert!(artifact_key(&repo_a(), ArtifactKind::Record, ".json").is_err());
        assert!(artifact_key(&repo_a(), ArtifactKind::Record, "js\non").is_err());
        assert!(artifact_key(&repo_a(), ArtifactKind::Record, "patch").is_err());

        let renamed = SourceRef::new(
            "github",
            "github.com",
            "123",
            "pull_request",
            "987654",
            None,
            "ALPHA",
            "renamed",
            "231",
        )
        .unwrap();
        assert_eq!(repo_a().source_key(), renamed.source_key());
        assert_eq!(
            artifact_key(&repo_a(), ArtifactKind::Record, "json").unwrap(),
            artifact_key(&renamed, ArtifactKind::Record, "json").unwrap()
        );
        assert_ne!(
            repo_a().key_digest(),
            repo_b().key_digest(),
            "stable repository IDs distinguish equal display numbers"
        );

        let diff_a = SourceRef::new(
            "github",
            "github.com",
            "123",
            "diff",
            "987654",
            Some("a".repeat(40)),
            "alpha",
            "repo",
            "231",
        )
        .unwrap();
        let diff_b = SourceRef::new(
            "github",
            "github.com",
            "123",
            "diff",
            "987654",
            Some("b".repeat(40)),
            "alpha",
            "repo",
            "231",
        )
        .unwrap();
        assert_ne!(
            diff_a.key_digest(),
            diff_b.key_digest(),
            "diff head is part of identity"
        );
        assert!(
            artifact_key(&diff_a, ArtifactKind::Diff, "patch")
                .unwrap()
                .starts_with("diff-pr-231--")
        );
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "diff",
                "987654",
                None,
                "alpha",
                "repo",
                "231"
            )
            .is_err()
        );

        let long_label = SourceRef::new(
            "github",
            "github.com",
            "123",
            "issue",
            "987654",
            None,
            "owner",
            "repo",
            "9".repeat(80),
        )
        .unwrap();
        let long_name = artifact_key(&long_label, ArtifactKind::Record, "json").unwrap();
        assert!(long_name.len() <= 96);
        assert!(long_name.is_ascii() && long_name.bytes().all(|b| !b.is_ascii_uppercase()));
        assert!(long_name.ends_with(&format!(
            "--{}.json",
            &long_label.key_digest()["sha256:".len()..][..32]
        )));

        let golden = SourceRef::new(
            "github",
            "github.com",
            "123",
            "issue",
            "42",
            None,
            "owner",
            "repo",
            "42",
        )
        .unwrap();
        assert_eq!(golden.source_key(), "github:github.com:r123:issue:42");
        assert_eq!(
            golden.key_digest(),
            "sha256:605a537adb0b425affa9c2225619c18b28df547d1c980fa1ce711e64c1a3c1de"
        );

        // WorkRef pair identity still validates (digest domain framing not
        // affected by source keys).
        let work = WorkRef::new("local", "842").unwrap();
        assert_eq!(work.qualified_uri(), "fleet://local/work/842");
    }

    #[test]
    fn deserialized_source_ref_traversal_and_null_sha_are_rejected() {
        // All-zero null Git OIDs are rejected for both commit remote_id and diff qualifier.
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "commit",
                "0".repeat(40),
                None,
                "owner",
                "repo",
                ""
            )
            .is_err()
        );
        assert!(
            SourceRef::new(
                "github",
                "github.com",
                "123",
                "diff",
                "99",
                Some("0".repeat(64)),
                "owner",
                "repo",
                "99"
            )
            .is_err()
        );

        // Oversized DNS host (> 253 bytes) and label (> 63 bytes) are rejected.
        let long_label_host = format!("{}.com", "a".repeat(64));
        assert!(
            SourceRef::new(
                "github",
                long_label_host,
                "123",
                "issue",
                "42",
                None,
                "owner",
                "repo",
                "42"
            )
            .is_err()
        );

        // A SourceRef deserialized directly from JSON with a traversal display_number
        // must fail closed in artifact_key rather than emitting a path-escaping key.
        let tampered: SourceRef = serde_json::from_str(
            r#"{
                "provider": "github",
                "host": "github.com",
                "repository_id": "123",
                "resource_kind": "issue",
                "remote_id": "42",
                "qualifier": null,
                "display_owner": "owner",
                "display_repository": "repo",
                "display_number": "../../escape"
            }"#,
        )
        .unwrap();
        assert_eq!(
            artifact_key(&tampered, ArtifactKind::Record, "json"),
            Err(SourceError::BadDisplayNumber)
        );
    }
}

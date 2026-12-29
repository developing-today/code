//! The gemini-viewer curator: filing fetched pages as citable objects.
//!
//! This is #18845 slice 2 (IDEA-0487 and IDEA-0489; source chapter
//! `pkgs/id/book/research/research-apps.md`, "Object- and link-creating
//! apps (curators)").
//!
//! The viewer reads Gemini capsules. As a curator it also files what it
//! read, for others to cite: each fetched page becomes one object of
//! kind [`PAGE_KIND`], and each `=>` link line on it becomes one link of
//! kind [`LINK_KIND`] from that page to the link's target. Every creation
//! goes through an [`id_caps::creation_cap`] grant:
//!
//! - **Declared scope.** The app states the grant it needs in its
//!   `app.toml` under `[curator]` ([`CuratorDeclaration`]): one namespace,
//!   the two kinds, and a quota. A host issues the grant from that
//!   declaration ([`CuratorDeclaration::grant`]) and refuses a cap that
//!   is wider than it ([`CuratorDeclaration::admits`]).
//! - **Travelling provenance.** Every filed object and link carries the
//!   [`Provenance`] the ledger returned, whose source is a
//!   [`SourceEvent::Fetch`] naming the fetched URL and the SHA-256 of the
//!   captured bytes. Its [`Provenance::digest`] is the citation others
//!   cite the object by.
//! - **Visible quota.** Filing stops at the first refused creation. When
//!   the quota is spent, the [`Filing`] carries the [`QuotaExhausted`]
//!   event and the number of links left unfiled, and the ledger keeps the
//!   event for the host to journal. Nothing is dropped silently.
//!
//! This module decides and records; it performs no fetch and writes no
//! store. The host fetches (under its declared source set), calls
//! [`file_capture`], and persists what comes back.

use std::collections::BTreeSet;
use std::fmt;

use id_caps::creation_cap::{
    CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger, CreationRequest,
    CreationRights, NameError, Namespace, ObjectKind, Provenance, QuotaExhausted, SourceEvent,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The holder a curator grant is issued to: the app's id.
pub const CURATOR_HOLDER: &str = "gemini-viewer";

/// The object kind of a filed page.
pub const PAGE_KIND: &str = "gemini-page";

/// The link kind of a filed `=>` link.
pub const LINK_KIND: &str = "gemini-link";

/// Largest capture the curator files, in bytes. A larger body is refused
/// before any creation is asked for.
pub const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

/// Most links filed from one page; later link lines are counted as
/// unfiled.
pub const MAX_LINKS_PER_PAGE: usize = 256;

/// Longest page title kept, in characters.
pub const MAX_TITLE_CHARS: usize = 256;

/// The `[curator]` table of an app's `app.toml`: the creation grant the
/// app declares it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuratorDeclaration {
    /// The one namespace filed objects land in.
    pub namespace: Namespace,
    /// The kinds the app files.
    pub kinds: BTreeSet<ObjectKind>,
    /// Whether the app creates objects, links, or both.
    pub rights: CreationRights,
    /// Most creations the app asks for under one grant.
    pub quota: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeclaration {
    namespace: String,
    kinds: Vec<String>,
    quota: u64,
}

#[derive(Deserialize)]
struct RawAppToml {
    curator: Option<RawDeclaration>,
}

/// Why a `[curator]` declaration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclarationError {
    /// The `app.toml` did not parse, or its `[curator]` table has an
    /// unknown or mistyped field.
    Toml(String),
    /// The namespace or a kind is not a valid name.
    Name(NameError),
    /// The table names no kind.
    NoKinds,
    /// The table names a kind the curator does not file.
    UnknownKind(String),
    /// The quota is zero, so the app could file nothing.
    ZeroQuota,
}

impl fmt::Display for DeclarationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toml(err) => write!(f, "app.toml [curator] did not parse: {err}"),
            Self::Name(err) => write!(f, "app.toml [curator] names an invalid name: {err}"),
            Self::NoKinds => f.write_str("app.toml [curator] names no kind"),
            Self::UnknownKind(kind) => write!(
                f,
                "app.toml [curator] names kind {kind}, which the curator does not file"
            ),
            Self::ZeroQuota => f.write_str("app.toml [curator] declares a zero quota"),
        }
    }
}

impl std::error::Error for DeclarationError {}

impl CuratorDeclaration {
    /// The `[curator]` declaration of an `app.toml`, or `None` when the
    /// app declares none (it is then a plain viewer and files nothing).
    ///
    /// # Errors
    ///
    /// [`DeclarationError`] when the file does not parse, or the table
    /// names an invalid or unknown kind, no kind, or a zero quota.
    pub fn from_app_toml(source: &str) -> Result<Option<Self>, DeclarationError> {
        let raw: RawAppToml =
            toml::from_str(source).map_err(|err| DeclarationError::Toml(err.to_string()))?;
        let Some(raw) = raw.curator else {
            return Ok(None);
        };
        let namespace = Namespace::new(&raw.namespace).map_err(DeclarationError::Name)?;
        if raw.kinds.is_empty() {
            return Err(DeclarationError::NoKinds);
        }
        let mut kinds = BTreeSet::new();
        let mut rights = CreationRights::NONE;
        for name in &raw.kinds {
            let right = match name.as_str() {
                PAGE_KIND => CreationRights::OBJECTS,
                LINK_KIND => CreationRights::LINKS,
                other => return Err(DeclarationError::UnknownKind(other.to_owned())),
            };
            rights = rights.union(right);
            kinds.insert(ObjectKind::new(name).map_err(DeclarationError::Name)?);
        }
        if raw.quota == 0 {
            return Err(DeclarationError::ZeroQuota);
        }
        Ok(Some(Self {
            namespace,
            kinds,
            rights,
            quota: raw.quota,
        }))
    }

    /// The grant a host issues from this declaration, held by
    /// [`CURATOR_HOLDER`].
    #[must_use]
    pub fn grant(&self, expires_at: u64, nonce: u64) -> CreationGrant {
        CreationGrant {
            holder: CURATOR_HOLDER.to_owned(),
            namespace: self.namespace.clone(),
            kinds: self.kinds.clone(),
            rights: self.rights,
            quota: self.quota,
            expires_at,
            nonce,
        }
    }

    /// Whether `cap` stays inside this declaration: the curator's holder,
    /// the declared namespace, no undeclared kind or right, and no larger
    /// quota. A host presents only such a cap to [`file_capture`].
    #[must_use]
    pub fn admits(&self, cap: &CreationCap) -> bool {
        cap.holder == CURATOR_HOLDER
            && cap.namespace == self.namespace
            && cap.kinds.is_subset(&self.kinds)
            && self.rights.contains(cap.rights)
            && cap.quota <= self.quota
    }
}

/// One `=>` link line of a Gemtext page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GemLink {
    /// The link target exactly as written on the page.
    pub target: String,
    /// The link's label, when the line has one.
    pub label: Option<String>,
}

/// What the curator reads from a Gemtext page: its title and its links.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GemtextOutline {
    /// The first level-one heading outside a preformatted block.
    pub title: Option<String>,
    /// Every `=>` link line outside a preformatted block, in page order.
    pub links: Vec<GemLink>,
}

impl GemtextOutline {
    /// Number of links extracted from the Gemtext page.
    #[must_use]
    pub const fn link_count(&self) -> usize {
        self.links.len()
    }

    /// Whether neither a title nor any links were found on the page.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.title.is_none() && self.links.is_empty()
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// Read a Gemtext page's title and links.
///
/// Lines inside a preformatted
/// block (between ```` ``` ```` toggle lines) are content, not structure,
/// so a `=>` or `#` there is neither a link nor a heading. Control
/// characters are dropped from what is kept.
#[must_use]
pub fn outline(gemtext: &str) -> GemtextOutline {
    let mut out = GemtextOutline::default();
    let mut preformatted = false;
    for line in gemtext.lines() {
        if line.starts_with("```") {
            preformatted = !preformatted;
            continue;
        }
        if preformatted {
            continue;
        }
        if let Some(rest) = line.strip_prefix("=>") {
            let rest = rest.trim_start();
            let (target, label) = match rest.split_once(char::is_whitespace) {
                Some((target, label)) => (target, label.trim()),
                None => (rest, ""),
            };
            let target = clean(target);
            if target.is_empty() {
                continue;
            }
            let label = clean(label);
            out.links.push(GemLink {
                target,
                label: (!label.is_empty()).then_some(label),
            });
        } else if out.title.is_none()
            && let Some(heading) = line.strip_prefix('#')
            && !heading.starts_with('#')
        {
            let heading: String = clean(heading.trim())
                .chars()
                .take(MAX_TITLE_CHARS)
                .collect();
            if !heading.is_empty() {
                out.title = Some(heading);
            }
        }
    }
    out
}

/// A filed page: the object other apps cite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledPage {
    /// The URL the page was fetched from.
    pub url: String,
    /// The page's title, when it has one.
    pub title: Option<String>,
    /// The SHA-256 of the captured bytes.
    pub capture: [u8; 32],
    /// The record that travels with the object.
    pub provenance: Provenance,
    /// The object's citation: its provenance digest.
    pub citation: [u8; 32],
}

/// A filed link from a filed page to a link target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledLink {
    /// The citation of the page the link was read from.
    pub from: [u8; 32],
    /// The link target exactly as written on the page.
    pub target: String,
    /// The link's label, when it has one.
    pub label: Option<String>,
    /// The record that travels with the link.
    pub provenance: Provenance,
    /// The link's citation: its provenance digest.
    pub citation: [u8; 32],
}

/// What one capture filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filing {
    /// The filed page.
    pub page: FiledPage,
    /// The filed links, in page order.
    pub links: Vec<FiledLink>,
    /// Link lines read but not filed: refused, or past
    /// [`MAX_LINKS_PER_PAGE`].
    pub unfiled_links: usize,
    /// The refusal that stopped link filing, if one did. A spent quota
    /// shows here as [`CreationDenial::QuotaExhausted`] with its event.
    pub stopped: Option<CreationDenial>,
}

impl Filing {
    /// The quota-exhaustion event that stopped filing, if the quota is
    /// what stopped it.
    #[must_use]
    pub const fn quota_exhausted(&self) -> Option<&QuotaExhausted> {
        match &self.stopped {
            Some(CreationDenial::QuotaExhausted(event)) => Some(event),
            _ => None,
        }
    }

    /// Whether every link seen on the page was filed without stopping early.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.unfiled_links == 0 && self.stopped.is_none()
    }

    /// Number of links successfully filed from the page.
    #[must_use]
    pub const fn filed_link_count(&self) -> usize {
        self.links.len()
    }

    /// Total number of links discovered on the page (filed plus unfiled).
    #[must_use]
    pub const fn total_links_seen(&self) -> usize {
        self.links.len().saturating_add(self.unfiled_links)
    }
}

/// Why a capture filed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurationError {
    /// The URL is not a `gemini://` URL.
    NotGemini(String),
    /// The capture is larger than [`MAX_CAPTURE_BYTES`].
    TooLarge {
        /// The capture's size in bytes.
        bytes: usize,
    },
    /// The capture is not UTF-8, so it is not Gemtext.
    NotUtf8,
    /// A curator kind is not a valid name. The two kinds are constants,
    /// so this marks a programming error, reported instead of panicking.
    InvalidKind(NameError),
    /// The page itself was refused, so nothing was filed. A spent quota
    /// shows here as [`CreationDenial::QuotaExhausted`] with its event.
    Denied(CreationDenial),
}

impl fmt::Display for CurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotGemini(url) => write!(f, "not a gemini:// url: {url}"),
            Self::TooLarge { bytes } => write!(
                f,
                "capture of {bytes} bytes is larger than {MAX_CAPTURE_BYTES}"
            ),
            Self::NotUtf8 => f.write_str("capture is not UTF-8 Gemtext"),
            Self::InvalidKind(err) => write!(f, "curator kind is not a valid name: {err}"),
            Self::Denied(denial) => write!(f, "filing the page was refused: {denial}"),
        }
    }
}

impl std::error::Error for CurationError {}

fn is_gemini_url(url: &str) -> bool {
    let Some(rest) = url
        .get(..9)
        .filter(|scheme| scheme.eq_ignore_ascii_case("gemini://"))
        .and_then(|_| url.get(9..))
    else {
        return false;
    };
    if rest.is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty()
}

fn kind(name: &str) -> Result<ObjectKind, CurationError> {
    ObjectKind::new(name).map_err(CurationError::InvalidKind)
}

/// File one fetched Gemini capture under `cap` at `now` (unix seconds):
/// the page as one object, then each of its links, in page order, until
/// the first refusal or [`MAX_LINKS_PER_PAGE`].
///
/// # Errors
///
/// [`CurationError`] when the URL is not `gemini://`, the capture is too
/// large or not UTF-8, or the page itself is refused. Then nothing is
/// filed and no quota is drawn.
pub fn file_capture(
    ledger: &mut CreationLedger,
    cap: &CreationCap,
    url: &str,
    body: &[u8],
    now: u64,
) -> Result<Filing, CurationError> {
    if !is_gemini_url(url) {
        return Err(CurationError::NotGemini(clean(url)));
    }
    if body.len() > MAX_CAPTURE_BYTES {
        return Err(CurationError::TooLarge { bytes: body.len() });
    }
    let text = std::str::from_utf8(body).map_err(|_| CurationError::NotUtf8)?;
    let capture: [u8; 32] = Sha256::digest(body).into();
    let source = SourceEvent::Fetch {
        url: url.to_owned(),
        capture,
    };
    let outline = outline(text);

    let page_request = CreationRequest {
        namespace: cap.namespace.clone(),
        kind: kind(PAGE_KIND)?,
        act: CreationAct::Object,
        source: source.clone(),
    };
    let provenance = ledger
        .authorize(cap, &page_request, now)
        .map_err(CurationError::Denied)?;
    let page = FiledPage {
        url: url.to_owned(),
        title: outline.title,
        capture,
        citation: provenance.digest(),
        provenance,
    };

    let link_kind = kind(LINK_KIND)?;
    let mut links = Vec::new();
    let mut stopped = None;
    let total = outline.links.len();
    for link in outline.links.into_iter().take(MAX_LINKS_PER_PAGE) {
        let request = CreationRequest {
            namespace: cap.namespace.clone(),
            kind: link_kind.clone(),
            act: CreationAct::Link,
            source: source.clone(),
        };
        match ledger.authorize(cap, &request, now) {
            Ok(provenance) => links.push(FiledLink {
                from: page.citation,
                target: link.target,
                label: link.label,
                citation: provenance.digest(),
                provenance,
            }),
            Err(denial) => {
                stopped = Some(denial);
                break;
            }
        }
    }
    Ok(Filing {
        unfiled_links: total - links.len(),
        page,
        links,
        stopped,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn gemtext_outline_helpers_reflect_extracted_structure() {
        let empty = outline("plain body text without headings or links\n");
        assert!(empty.is_empty());
        assert_eq!(empty.link_count(), 0);

        let populated = outline("# Capsule Home\n=> /log.gmi Log\n=> /about.gmi\n");
        assert!(!populated.is_empty());
        assert_eq!(populated.title.as_deref(), Some("Capsule Home"));
        assert_eq!(populated.link_count(), 2);

        let title_only = outline("# Only Title\n```\n=> /ignored.gmi\n```\n");
        assert!(!title_only.is_empty());
        assert_eq!(title_only.link_count(), 0);
    }
}

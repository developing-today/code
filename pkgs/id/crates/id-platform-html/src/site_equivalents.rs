//! Website-equivalents serving leg (#21555, IDEA-0605): declarative
//! site metadata and the explicit public-anonymous mode.
//!
//! Serving a semantic app as a normal website needs two things the
//! renderer did not have:
//!
//! - **Declarative metadata**: the SEO / OpenGraph / Atom values a
//!   site declares for itself, emitted into the page `<head>`. The
//!   values are data an app author controls, so they are *always*
//!   escaped on emission — a title containing markup renders as
//!   text, never as injected HTML — and URLs are refused unless they
//!   are `http(s)` or root-relative, so a declared value can never
//!   smuggle a `javascript:` href into a served page.
//! - **An explicit public-anonymous mode**: unauthenticated access is
//!   off by default and exists only where a site opts in. The opt-in
//!   carries a spectator ceiling — a declared set of read routes —
//!   and [`AnonymousAccess::authorize`] enforces it server-side:
//!   writes are never inside the ceiling, and a read of an
//!   undeclared route is refused, not defaulted open. Fail-closed in
//!   every direction: no policy, no access.
//!
//! Wiring this into the router's handlers and the 3-tier site
//! ingestion are later slices on #21555; this module is the policy
//! and emission core they call.

use std::collections::BTreeSet;
use std::fmt;

/// Escape a value for HTML text and attribute contexts. Applied to
/// every metadata value on emission, unconditionally.
fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Whether `url` may be emitted: an `http://` or `https://` absolute
/// URL, or a root-relative path. Anything else (another scheme, a
/// scheme-relative `//host` URL, a bare relative path) is refused.
fn url_allowed(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://")
        || (url.starts_with('/') && !url.starts_with("//"))
}

/// Why declared metadata could not be emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataError {
    /// The site title is empty.
    EmptyTitle,
    /// A URL field names a URL that may not be emitted.
    BadUrl,
}

impl MetadataError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::EmptyTitle => "empty_title",
            Self::BadUrl => "bad_url",
        }
    }
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyTitle => "a site must declare a non-empty title",
            Self::BadUrl => "a metadata URL must be http(s) or root-relative",
        })
    }
}

impl std::error::Error for MetadataError {}

/// The metadata a site declares for its served pages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteMetadata {
    /// Page and site title.
    pub title: String,
    /// Short description, for search results and `og:description`.
    pub description: Option<String>,
    /// Canonical URL of the page.
    pub canonical_url: Option<String>,
    /// OpenGraph object type (default `website` when unset).
    pub og_type: Option<String>,
    /// OpenGraph image URL.
    pub og_image_url: Option<String>,
    /// Atom feed URL for the site, when it publishes one.
    pub atom_feed_url: Option<String>,
}

impl SiteMetadata {
    /// Whether this metadata declares an Atom feed URL.
    #[must_use]
    pub const fn has_atom_feed(&self) -> bool {
        self.atom_feed_url.is_some()
    }

    /// Effective OpenGraph object type, defaulting to `"website"` when unset.
    #[must_use]
    pub fn effective_og_type(&self) -> &str {
        self.og_type.as_deref().unwrap_or("website")
    }

    /// Render the `<head>` lines for this metadata: `<title>`, the
    /// description and canonical link, the OpenGraph properties, and
    /// the Atom alternate link. Every value is escaped; URLs are
    /// validated before they are emitted.
    ///
    /// # Errors
    ///
    /// [`MetadataError::EmptyTitle`] for an empty title, or
    /// [`MetadataError::BadUrl`] when any URL field is not an
    /// emittable URL.
    pub fn render_head(&self) -> Result<String, MetadataError> {
        if self.title.trim().is_empty() {
            return Err(MetadataError::EmptyTitle);
        }
        for url in [
            self.canonical_url.as_deref(),
            self.og_image_url.as_deref(),
            self.atom_feed_url.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !url_allowed(url) {
                return Err(MetadataError::BadUrl);
            }
        }
        let title = escape_html(&self.title);
        let mut out = format!("<title>{title}</title>");
        if let Some(description) = &self.description {
            let description = escape_html(description);
            out.push_str(&format!(
                "\n<meta name=\"description\" content=\"{description}\">"
            ));
            out.push_str(&format!(
                "\n<meta property=\"og:description\" content=\"{description}\">"
            ));
        }
        if let Some(canonical) = &self.canonical_url {
            out.push_str(&format!(
                "\n<link rel=\"canonical\" href=\"{}\">",
                escape_html(canonical)
            ));
        }
        let og_type = escape_html(self.effective_og_type());
        out.push_str(&format!(
            "\n<meta property=\"og:title\" content=\"{title}\">"
        ));
        out.push_str(&format!(
            "\n<meta property=\"og:type\" content=\"{og_type}\">"
        ));
        if let Some(image) = &self.og_image_url {
            out.push_str(&format!(
                "\n<meta property=\"og:image\" content=\"{}\">",
                escape_html(image)
            ));
        }
        if let Some(atom) = &self.atom_feed_url {
            out.push_str(&format!(
                "\n<link rel=\"alternate\" type=\"application/atom+xml\" title=\"{title}\" href=\"{}\">",
                escape_html(atom)
            ));
        }
        Ok(out)
    }
}

/// What an unauthenticated caller is attempting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestAction {
    /// Read a served page or resource.
    Read,
    /// Any state-changing request.
    Write,
}

/// Why an unauthenticated request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnonymousError {
    /// The site has not opted into public-anonymous access.
    NotEnabled,
    /// The request is a write; the spectator ceiling is read-only.
    ExceedsCeiling,
    /// The route is not in the declared spectator read set.
    RouteNotDeclared,
}

impl AnonymousError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::NotEnabled => "not_enabled",
            Self::ExceedsCeiling => "exceeds_ceiling",
            Self::RouteNotDeclared => "route_not_declared",
        }
    }
}

impl fmt::Display for AnonymousError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotEnabled => "this site does not allow public-anonymous access",
            Self::ExceedsCeiling => "anonymous access is read-only",
            Self::RouteNotDeclared => "this route is not open to anonymous readers",
        })
    }
}

impl std::error::Error for AnonymousError {}

/// A site's public-anonymous policy. The default is off: a site
/// that declares nothing serves nothing to unauthenticated callers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnonymousAccess {
    spectator: bool,
    read_routes: BTreeSet<String>,
}

impl Default for AnonymousAccess {
    fn default() -> Self {
        Self {
            spectator: false,
            read_routes: BTreeSet::new(),
        }
    }
}

impl AnonymousAccess {
    /// An explicitly opted-in spectator policy over `read_routes`
    /// (route paths, e.g. `/native/weather`). Only reads of these
    /// routes are ever admitted anonymously.
    #[must_use]
    pub fn spectator(read_routes: impl IntoIterator<Item = String>) -> Self {
        Self {
            spectator: true,
            read_routes: read_routes.into_iter().collect(),
        }
    }

    /// Whether the site opted into public-anonymous access at all.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.spectator
    }

    /// Number of declared spectator read routes.
    #[must_use]
    pub fn route_count(&self) -> usize {
        self.read_routes.len()
    }

    /// Whether anonymous reads are permitted for `route`.
    #[must_use]
    pub fn allows_read_route(&self, route: &str) -> bool {
        self.spectator && self.read_routes.contains(route)
    }

    /// Decide one unauthenticated request, server-side. Admitted
    /// only when the site opted in, the action is a read, and the
    /// route is in the declared read set.
    ///
    /// # Errors
    ///
    /// The refusal, as an [`AnonymousError`].
    pub fn authorize(&self, route: &str, action: GuestAction) -> Result<(), AnonymousError> {
        if !self.spectator {
            return Err(AnonymousError::NotEnabled);
        }
        if action == GuestAction::Write {
            return Err(AnonymousError::ExceedsCeiling);
        }
        if !self.read_routes.contains(route) {
            return Err(AnonymousError::RouteNotDeclared);
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn metadata() -> SiteMetadata {
        SiteMetadata {
            title: "Weather Station".to_owned(),
            description: Some("Live readings from the roof".to_owned()),
            canonical_url: Some("https://example.org/weather".to_owned()),
            og_type: None,
            og_image_url: Some("https://example.org/og.png".to_owned()),
            atom_feed_url: Some("/weather/feed.atom".to_owned()),
        }
    }

    #[test]
    fn head_emits_title_description_canonical_og_and_atom() {
        let head = metadata().render_head().unwrap();
        assert!(head.contains("<title>Weather Station</title>"));
        assert!(head.contains("name=\"description\" content=\"Live readings from the roof\""));
        assert!(head.contains("rel=\"canonical\" href=\"https://example.org/weather\""));
        assert!(head.contains("property=\"og:type\" content=\"website\""));
        assert!(head.contains("property=\"og:image\" content=\"https://example.org/og.png\""));
        assert!(head.contains("type=\"application/atom+xml\""));
        assert!(head.contains("href=\"/weather/feed.atom\""));
    }

    #[test]
    fn metadata_values_are_escaped_never_injected() {
        let mut meta = metadata();
        meta.title = "\"><script>alert(1)</script>".to_owned();
        meta.description = Some("a & b < c".to_owned());
        let head = meta.render_head().unwrap();
        assert!(!head.contains("<script>"));
        assert!(head.contains("&lt;script&gt;"));
        assert!(head.contains("&quot;&gt;"));
        assert!(head.contains("a &amp; b &lt; c"));
    }

    #[test]
    fn dangerous_or_relative_urls_are_refused() {
        for bad in [
            "javascript:alert(1)",
            "data:text/html;base64,PHNjcmlwdD4=",
            "//evil.example/x",
            "weather/feed.atom",
            "ftp://example.org/f",
        ] {
            let mut meta = metadata();
            meta.canonical_url = Some(bad.to_owned());
            assert_eq!(meta.render_head().unwrap_err().class(), "bad_url", "{bad}");
        }
        let mut meta = metadata();
        meta.title = "  ".to_owned();
        assert_eq!(meta.render_head().unwrap_err().class(), "empty_title");
    }

    #[test]
    fn anonymous_access_is_off_by_default() {
        let policy = AnonymousAccess::default();
        assert!(!policy.is_enabled());
        assert_eq!(
            policy
                .authorize("/native/weather", GuestAction::Read)
                .unwrap_err()
                .class(),
            "not_enabled"
        );
    }

    #[test]
    fn spectator_ceiling_admits_only_declared_reads() {
        let policy = AnonymousAccess::spectator(["/native/weather".to_owned()]);
        assert!(policy.is_enabled());
        assert!(
            policy
                .authorize("/native/weather", GuestAction::Read)
                .is_ok()
        );
        // A write is never inside the ceiling, even on a read route.
        assert_eq!(
            policy
                .authorize("/native/weather", GuestAction::Write)
                .unwrap_err()
                .class(),
            "exceeds_ceiling"
        );
        // An undeclared route is refused, not defaulted open.
        assert_eq!(
            policy
                .authorize("/native/admin", GuestAction::Read)
                .unwrap_err()
                .class(),
            "route_not_declared"
        );
    }

    #[test]
    fn site_metadata_and_anonymous_access_query_helpers() {
        let mut meta = metadata();
        // The shared fixture carries an atom feed (head_emits test); this
        // helper test starts from the no-feed state.
        meta.atom_feed_url = None;
        assert!(!meta.has_atom_feed());
        assert_eq!(meta.effective_og_type(), "website");

        meta.og_type = Some("article".to_owned());
        meta.atom_feed_url = Some("/feed.xml".to_owned());
        assert!(meta.has_atom_feed());
        assert_eq!(meta.effective_og_type(), "article");

        let closed = AnonymousAccess::default();
        assert_eq!(closed.route_count(), 0);
        assert!(!closed.allows_read_route("/native/weather"));

        let open = AnonymousAccess::spectator([
            "/native/weather".to_owned(),
            "/native/status".to_owned(),
        ]);
        assert_eq!(open.route_count(), 2);
        assert!(open.allows_read_route("/native/weather"));
        assert!(open.allows_read_route("/native/status"));
        assert!(!open.allows_read_route("/native/admin"));
    }
}

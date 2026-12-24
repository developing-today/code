//! RFC 9110 §13 conditional-request evaluation (code#24864).
//!
//! Implements the §13.2.2 evaluation order a recipient MUST follow
//! when more than one precondition header field is present:
//!
//! 1. `If-Match` — strong comparison; failure is 412. When it
//!    passes, `If-Unmodified-Since` is ignored.
//! 2. `If-Unmodified-Since` — only when `If-Match` is absent; a
//!    resource modified after the date fails with 412.
//! 3. `If-None-Match` — weak comparison; a match selects 304 for
//!    GET/HEAD and 412 for every other method. When it is present
//!    but does not match, `If-Modified-Since` is ignored.
//! 4. `If-Modified-Since` — only when `If-None-Match` is absent and
//!    the method is GET or HEAD; an unmodified resource selects 304.
//! 5. `If-Range` — evaluated last, and only beside `Range`: a strong
//!    entity-tag match or an exact last-modified date match keeps
//!    the range; anything else (including a weak entity-tag) makes
//!    the recipient ignore `Range` and serve the full representation.
//!
//! Dates are carried as Unix seconds: HTTP-date parsing lives with
//! the header layer, and an unparseable date header field is ignored
//! exactly as §13.1.3 / §13.1.4 require (modelled here by `None`).

/// An HTTP entity-tag (§8.8.3): an opaque tag, optionally weak.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityTag {
    pub weak: bool,
    pub opaque: String,
}

impl EntityTag {
    /// Parse one entity-tag: `W/"opaque"` or `"opaque"`. Returns
    /// `None` for anything that is not a well-formed entity-tag.
    pub fn parse(s: &str) -> Option<EntityTag> {
        let s = s.trim();
        let (weak, rest) = match s.strip_prefix("W/") {
            Some(r) => (true, r),
            None => (false, s),
        };
        let inner = rest.strip_prefix('"')?.strip_suffix('"')?;
        // opaque-tag = *( %x21 / %x23-7E / obs-text ): no DQUOTE inside.
        if inner.contains('"') {
            return None;
        }
        Some(EntityTag {
            weak,
            opaque: inner.to_string(),
        })
    }

    /// Strong comparison (§8.8.3.2): both tags non-weak and their
    /// opaque tags byte-identical.
    pub fn strong_eq(&self, other: &EntityTag) -> bool {
        !self.weak && !other.weak && self.opaque == other.opaque
    }

    /// Weak comparison (§8.8.3.2): opaque tags identical, weakness
    /// ignored on both sides.
    pub fn weak_eq(&self, other: &EntityTag) -> bool {
        self.opaque == other.opaque
    }
}

/// A parsed precondition list header (`If-Match` / `If-None-Match`):
/// either the `*` form or a list of entity-tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ETagList {
    Any,
    Tags(Vec<EntityTag>),
}

impl ETagList {
    /// Parse a list header value. Unparseable entries are dropped;
    /// a header whose entries all fail to parse yields an empty list
    /// (which can never match).
    pub fn parse(s: &str) -> ETagList {
        let s = s.trim();
        if s == "*" {
            return ETagList::Any;
        }
        ETagList::Tags(s.split(',').filter_map(EntityTag::parse).collect())
    }
}

/// The outcome of precondition evaluation (§13.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreconditionOutcome {
    /// All preconditions pass: serve the request normally.
    Proceed,
    /// 304 Not Modified (GET/HEAD only).
    NotModified,
    /// 412 Precondition Failed.
    PreconditionFailed,
}

/// The precondition header fields of one request, already parsed.
/// A date field that failed to parse is `None` (header ignored).
#[derive(Clone, Debug, Default)]
pub struct Preconditions {
    pub if_match: Option<ETagList>,
    pub if_unmodified_since: Option<i64>,
    pub if_none_match: Option<ETagList>,
    pub if_modified_since: Option<i64>,
}

/// Evaluate the preconditions of a request against the current
/// state of the selected representation, in the §13.2.2 order.
///
/// * `method` — the request method (compared case-sensitively, as
///   HTTP methods are); only GET and HEAD can yield 304.
/// * `current` — the current entity-tag of the representation, or
///   `None` when the resource does not currently exist.
/// * `last_modified` — its last-modified time in Unix seconds, when
///   known.
pub fn evaluate(
    method: &str,
    pre: &Preconditions,
    current: Option<&EntityTag>,
    last_modified: Option<i64>,
) -> PreconditionOutcome {
    let get_or_head = method == "GET" || method == "HEAD";

    // Step 1: If-Match (§13.1.1). On success, If-Unmodified-Since
    // is ignored entirely.
    if let Some(if_match) = &pre.if_match {
        let ok = match if_match {
            ETagList::Any => current.is_some(),
            ETagList::Tags(tags) => match current {
                Some(cur) => tags.iter().any(|t| t.strong_eq(cur)),
                None => false,
            },
        };
        if !ok {
            return PreconditionOutcome::PreconditionFailed;
        }
    } else if let Some(ius) = pre.if_unmodified_since {
        // Step 2: If-Unmodified-Since (§13.1.3), only evaluated
        // when If-Match is absent.
        if let Some(lm) = last_modified {
            if lm > ius {
                return PreconditionOutcome::PreconditionFailed;
            }
        }
    }

    // Step 3: If-None-Match (§13.1.2), weak comparison. On a
    // non-match, If-Modified-Since is ignored entirely.
    if let Some(if_none_match) = &pre.if_none_match {
        let matched = match if_none_match {
            ETagList::Any => current.is_some(),
            ETagList::Tags(tags) => match current {
                Some(cur) => tags.iter().any(|t| t.weak_eq(cur)),
                None => false,
            },
        };
        if matched {
            return if get_or_head {
                PreconditionOutcome::NotModified
            } else {
                PreconditionOutcome::PreconditionFailed
            };
        }
    } else if get_or_head {
        // Step 4: If-Modified-Since (§13.1.3), only evaluated when
        // If-None-Match is absent, and only for GET/HEAD.
        if let Some(ims) = pre.if_modified_since {
            if let Some(lm) = last_modified {
                if lm <= ims {
                    return PreconditionOutcome::NotModified;
                }
            }
        }
    }

    PreconditionOutcome::Proceed
}

/// Whether an `If-Range` value (§13.1.5) matches the current state
/// strongly enough for the accompanying `Range` to be honoured:
/// an entity-tag value must match with the STRONG comparison
/// function (a weak tag never matches), and a date value must be
/// exactly equal to the representation's last-modified time.
/// A `None` value means the header was absent or unparseable, in
/// which case `Range` is processed normally.
pub fn if_range_matches(
    if_range_etag: Option<&EntityTag>,
    if_range_date: Option<i64>,
    current: Option<&EntityTag>,
    last_modified: Option<i64>,
) -> bool {
    if let Some(tag) = if_range_etag {
        return match current {
            Some(cur) => tag.strong_eq(cur),
            None => false,
        };
    }
    if let Some(date) = if_range_date {
        return last_modified == Some(date);
    }
    true
}

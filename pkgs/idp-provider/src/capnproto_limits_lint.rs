//! Cap'n Proto reader traversal / nesting limit lint
//! (#25571).
//!
//! Oracle: the issue's acceptance criteria — Cap'n Proto
//! message readers must explicitly configure a
//! non-default `traversal_limit_in_words` and a nesting
//! limit: the defaults (8,388,608 words of traversal,
//! 64 levels of nesting) are sized for trusted peers,
//! and a hostile message can amplify a small input into
//! huge traversal work through overlapping struct/list
//! pointers and deep pointer chains. Framing must also
//! respect Cap'n Proto's 64-bit word alignment: segments
//! are word-denominated, so a framing boundary that is
//! not word-aligned is a format error.
//!
//! The lint is pure: it consumes snapshots of reader
//! configurations and emits findings. It performs no
//! I/O.

/// Cap'n Proto's default traversal limit, in words.
pub const DEFAULT_TRAVERSAL_LIMIT_WORDS: u64 = 8_388_608;

/// Cap'n Proto's default nesting limit.
pub const DEFAULT_NESTING_LIMIT: u32 = 64;

/// One reader-configuration snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderSnapshot {
    pub path: String,
    /// Configured traversal limit in words, or `None`
    /// when the reader relies on the default.
    pub traversal_limit_words: Option<u64>,
    /// Configured nesting limit, or `None` when the
    /// reader relies on the default.
    pub nesting_limit: Option<u32>,
    /// True when framing boundaries are 64-bit word
    /// aligned.
    pub framing_word_aligned: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapnProtoRule {
    /// The reader relies on the default traversal
    /// limit instead of an explicit, smaller one.
    DefaultTraversalLimit,
    /// The configured traversal limit exceeds even
    /// the library default.
    ExcessiveTraversalLimit,
    /// The reader relies on the default nesting
    /// limit.
    DefaultNestingLimit,
    /// Framing boundaries are not 64-bit word
    /// aligned.
    UnalignedFraming,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapnProtoFinding {
    pub rule: CapnProtoRule,
    pub subject: String,
    pub detail: String,
}

/// Run the lint over reader snapshots. Findings
/// follow input order (traversal, nesting, framing
/// within one reader), so output is stable for
/// scheduled diffs.
pub fn lint(readers: &[ReaderSnapshot]) -> Vec<CapnProtoFinding> {
    let mut findings = Vec::new();
    for r in readers {
        match r.traversal_limit_words {
            None => findings.push(CapnProtoFinding {
                rule: CapnProtoRule::DefaultTraversalLimit,
                subject: r.path.clone(),
                detail: format!(
                    "{} relies on the default Cap'n Proto traversal limit \
                     ({} words): configure an explicit, smaller \
                     traversal_limit_in_words so overlapping pointers in a \
                     hostile message cannot amplify traversal work",
                    r.path, DEFAULT_TRAVERSAL_LIMIT_WORDS
                ),
            }),
            Some(v) if v > DEFAULT_TRAVERSAL_LIMIT_WORDS => {
                findings.push(CapnProtoFinding {
                    rule: CapnProtoRule::ExcessiveTraversalLimit,
                    subject: r.path.clone(),
                    detail: format!(
                        "{} sets traversal_limit_in_words to {}, above even \
                         the library default {}: the limit must bound, not \
                         widen, traversal of untrusted messages",
                        r.path, v, DEFAULT_TRAVERSAL_LIMIT_WORDS
                    ),
                })
            }
            _ => {}
        }
        if r.nesting_limit.is_none() {
            findings.push(CapnProtoFinding {
                rule: CapnProtoRule::DefaultNestingLimit,
                subject: r.path.clone(),
                detail: format!(
                    "{} relies on the default Cap'n Proto nesting limit \
                     ({}): configure an explicit nesting limit so deep \
                     pointer chains in a hostile message are rejected",
                    r.path, DEFAULT_NESTING_LIMIT
                ),
            });
        }
        if !r.framing_word_aligned {
            findings.push(CapnProtoFinding {
                rule: CapnProtoRule::UnalignedFraming,
                subject: r.path.clone(),
                detail: format!(
                    "{} frames Cap'n Proto messages on boundaries that are \
                     not 64-bit word aligned: segments are word-denominated \
                     and framing must preserve word alignment",
                    r.path
                ),
            });
        }
    }
    findings
}

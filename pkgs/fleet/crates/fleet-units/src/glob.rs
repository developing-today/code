//! Anchored, `/`-separated glob matcher matching GitHub Actions `paths:`
//! filter semantics without external glob crates.
//!
//! Grammar (validated at compile time):
//! - Repo-root-relative, `/`-separated, anchored, case-sensitive, byte-exact.
//! - Rejects empty patterns, leading `/`, trailing `/`, `./`, `..`, `//`,
//!   empty segments, NUL, backslash, `{`, `}`, and leading `!`.
//! - `*` matches zero or more bytes except `/` (including leading `.`).
//! - `?` matches exactly one byte except `/`.
//! - `[abc]`, `[a-z]`, `[!x]` match one ASCII byte within a single segment.
//! - `**` is allowed only as a whole segment:
//!   - trailing `dir/**` matches paths strictly beneath `dir/` (not `dir`);
//!   - `**/x` matches `x` at any depth including root;
//!   - bare `**` matches every valid path.
//!
//! Oracle: differential property tests in `tests/planner_properties.rs` compare
//! [`Glob::matches`] against an independent naive recursive segment matcher.

use std::fmt;

/// Error returned when a glob pattern violates the registry grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobError {
    pub pattern: String,
    pub reason: String,
}

impl fmt::Display for GlobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid-glob:{}:{}", self.pattern, self.reason)
    }
}

impl std::error::Error for GlobError {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Lit(u8),
    AnyChar,
    Star,
    Class { negated: bool, ranges: Vec<(u8, u8)> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    DoubleStar,
    Pattern(Vec<Token>),
    Literal(Vec<u8>),
}

/// A compiled anchored glob pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob {
    raw: String,
    segments: Vec<Segment>,
    /// Longest leading literal directory prefix without wildcards, used for
    /// sorted-path binary-search range narrowing. Empty if the first segment
    /// contains any wildcard.
    literal_dir_prefix: String,
}

impl Glob {
    /// Compile and validate a glob pattern.
    pub fn compile(pattern: &str) -> Result<Self, GlobError> {
        let err = |reason: &str| GlobError {
            pattern: pattern.to_string(),
            reason: reason.to_string(),
        };

        if pattern.is_empty() {
            return Err(err("empty pattern"));
        }
        if pattern.starts_with('/') {
            return Err(err("leading slash not allowed"));
        }
        if pattern.ends_with('/') {
            return Err(err("trailing slash not allowed"));
        }
        if pattern.starts_with('!') {
            return Err(err("negation belongs in excludes, not pattern"));
        }
        if pattern.bytes().any(|b| b == 0) {
            return Err(err("NUL byte not allowed"));
        }
        if pattern.contains('\\') {
            return Err(err("backslash not allowed"));
        }
        if pattern.contains('{') || pattern.contains('}') {
            return Err(err("brace expansion not supported"));
        }

        let mut segments = Vec::new();
        for seg in pattern.split('/') {
            if seg.is_empty() {
                return Err(err("empty segment or '//' not allowed"));
            }
            if seg == "." {
                return Err(err("'.' segment not allowed"));
            }
            if seg == ".." {
                return Err(err("'..' segment not allowed"));
            }
            if seg == "**" {
                // Collapse adjacent `**` segments so matching stays linear.
                if !matches!(segments.last(), Some(Segment::DoubleStar)) {
                    segments.push(Segment::DoubleStar);
                }
                continue;
            }
            if seg.contains("**") {
                return Err(err("'**' must be a whole path segment"));
            }
            let tokens = parse_segment(seg, pattern)?;
            if tokens.iter().all(|t| matches!(t, Token::Lit(_))) {
                let bytes = tokens
                    .into_iter()
                    .map(|t| match t {
                        Token::Lit(b) => b,
                        _ => unreachable!(),
                    })
                    .collect();
                segments.push(Segment::Literal(bytes));
            } else {
                segments.push(Segment::Pattern(tokens));
            }
        }

        // Compute leading literal directory prefix. Only segments strictly
        // before the end (or the whole pattern if literal) are directory
        // prefixes, ensuring `prefix + "/"` narrows accurately.
        let mut prefix_parts: Vec<&str> = Vec::new();
        let raw_parts: Vec<&str> = pattern.split('/').collect();
        for (idx, seg) in segments.iter().enumerate() {
            if matches!(seg, Segment::Literal(_)) && idx < raw_parts.len() {
                if idx + 1 < segments.len() {
                    prefix_parts.push(raw_parts[idx]);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        let literal_dir_prefix = if prefix_parts.is_empty() {
            String::new()
        } else {
            format!("{}/", prefix_parts.join("/"))
        };

        Ok(Self {
            raw: pattern.to_string(),
            segments,
            literal_dir_prefix,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Leading literal directory prefix ending with `/`, or empty string if
    /// the pattern starts with a wildcard or is a single root-level segment.
    pub fn literal_dir_prefix(&self) -> &str {
        &self.literal_dir_prefix
    }

    /// Match a repo-root-relative `/`-separated path against this pattern.
    pub fn matches(&self, path: &str) -> bool {
        if path.is_empty() || path.starts_with('/') {
            return false;
        }
        if !self.literal_dir_prefix.is_empty() && !path.starts_with(&self.literal_dir_prefix) {
            return false;
        }
        let path_segs: Vec<&[u8]> = path.split('/').map(str::as_bytes).collect();
        match_segments(&self.segments, &path_segs)
    }

    /// Return candidate index range `[start, end)` within a bytewise-sorted
    /// slice of paths that could possibly match this glob.
    pub fn candidate_range(&self, sorted_paths: &[&str]) -> (usize, usize) {
        if self.literal_dir_prefix.is_empty() {
            return (0, sorted_paths.len());
        }
        let prefix = self.literal_dir_prefix.as_bytes();
        let start = sorted_paths.partition_point(|p| p.as_bytes() < prefix);
        let mut end_bytes = prefix.to_vec();
        // Bump the final byte (`/` = 0x2f -> 0x30) to form an exclusive upper bound.
        if let Some(last) = end_bytes.last_mut() {
            *last = last.saturating_add(1);
        }
        let end = sorted_paths[start..].partition_point(|p| p.as_bytes() < end_bytes.as_slice());
        (start, start + end)
    }
}

fn parse_segment(seg: &str, full_pattern: &str) -> Result<Vec<Token>, GlobError> {
    let bytes = seg.as_bytes();
    let mut tokens = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'*' => {
                if !matches!(tokens.last(), Some(Token::Star)) {
                    tokens.push(Token::Star);
                }
                i += 1;
            }
            b'?' => {
                tokens.push(Token::AnyChar);
                i += 1;
            }
            b'[' => {
                let mut j = i + 1;
                if j >= bytes.len() {
                    return Err(GlobError {
                        pattern: full_pattern.to_string(),
                        reason: "unclosed character class '['".to_string(),
                    });
                }
                let negated = if bytes[j] == b'!' {
                    j += 1;
                    true
                } else {
                    false
                };
                let mut ranges = Vec::new();
                let mut closed = false;
                while j < bytes.len() {
                    let b = bytes[j];
                    if b == b']' && !ranges.is_empty() {
                        closed = true;
                        i = j + 1;
                        break;
                    }
                    if b == b'/' {
                        return Err(GlobError {
                            pattern: full_pattern.to_string(),
                            reason: "'/' not allowed inside character class".to_string(),
                        });
                    }
                    if j + 2 < bytes.len() && bytes[j + 1] == b'-' && bytes[j + 2] != b']' {
                        let end = bytes[j + 2];
                        if b > end {
                            return Err(GlobError {
                                pattern: full_pattern.to_string(),
                                reason: "reversed range in character class".to_string(),
                            });
                        }
                        ranges.push((b, end));
                        j += 3;
                    } else {
                        ranges.push((b, b));
                        j += 1;
                    }
                }
                if !closed {
                    return Err(GlobError {
                        pattern: full_pattern.to_string(),
                        reason: "unclosed or empty character class '['".to_string(),
                    });
                }
                tokens.push(Token::Class { negated, ranges });
            }
            b => {
                tokens.push(Token::Lit(b));
                i += 1;
            }
        }
    }
    Ok(tokens)
}

fn match_segments(pats: &[Segment], paths: &[&[u8]]) -> bool {
    let mut pi = 0;
    let mut si = 0;
    let mut star_pi: Option<usize> = None;
    let mut star_si = 0;

    while si < paths.len() {
        if pi < pats.len() {
            match &pats[pi] {
                Segment::DoubleStar => {
                    // Trailing `**` must match at least one segment (so `dir/**`
                    // matches files strictly under `dir/`, never `dir` itself),
                    // except bare `**` matches every non-empty path.
                    star_pi = Some(pi);
                    star_si = si;
                    pi += 1;
                    continue;
                }
                Segment::Literal(lit) => {
                    if lit.as_slice() == paths[si] {
                        pi += 1;
                        si += 1;
                        continue;
                    }
                }
                Segment::Pattern(tokens) => {
                    if match_tokens(tokens, paths[si]) {
                        pi += 1;
                        si += 1;
                        continue;
                    }
                }
            }
        }
        if let Some(sp) = star_pi {
            star_si += 1;
            si = star_si;
            pi = sp + 1;
        } else {
            return false;
        }
    }

    // Consume trailing `**` only if it actually matched >= 1 segment when preceded
    // by a literal/pattern segment (so `dir/**` rejects path `dir`).
    if pi < pats.len() && matches!(pats[pi], Segment::DoubleStar) {
        if pi == 0 {
            return true;
        }
        return false;
    }

    pi == pats.len()
}

fn match_tokens(tokens: &[Token], text: &[u8]) -> bool {
    let mut ti = 0;
    let mut xi = 0;
    let mut star_ti: Option<usize> = None;
    let mut star_xi = 0;

    while xi < text.len() {
        if ti < tokens.len() {
            match &tokens[ti] {
                Token::Star => {
                    star_ti = Some(ti);
                    star_xi = xi;
                    ti += 1;
                    continue;
                }
                Token::AnyChar => {
                    ti += 1;
                    xi += 1;
                    continue;
                }
                Token::Lit(b) if *b == text[xi] => {
                    ti += 1;
                    xi += 1;
                    continue;
                }
                Token::Class { negated, ranges } => {
                    let hit = ranges.iter().any(|(lo, hi)| text[xi] >= *lo && text[xi] <= *hi);
                    if hit != *negated {
                        ti += 1;
                        xi += 1;
                        continue;
                    }
                }
                _ => {}
            }
        }
        if let Some(st) = star_ti {
            star_xi += 1;
            xi = star_xi;
            ti = st + 1;
        } else {
            return false;
        }
    }

    while ti < tokens.len() && matches!(tokens[ti], Token::Star) {
        ti += 1;
    }
    ti == tokens.len()
}

/// Compile a slice of glob strings, returning the first grammar error if any.
pub fn compile_all(patterns: &[String]) -> Result<Vec<Glob>, GlobError> {
    patterns.iter().map(|p| Glob::compile(p)).collect()
}

/// True if any compiled glob matches `path`.
pub fn any_match(globs: &[Glob], path: &str) -> bool {
    globs.iter().any(|g| g.matches(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_matching() {
        let g = Glob::compile("pkgs/fleet/**").unwrap();
        assert!(g.matches("pkgs/fleet/Cargo.toml"));
        assert!(g.matches("pkgs/fleet/crates/a/src/lib.rs"));
        assert!(!g.matches("pkgs/fleet"));
        assert!(!g.matches("pkgs/fleet2/Cargo.toml"));

        let md = Glob::compile("**/*.md").unwrap();
        assert!(md.matches("README.md"));
        assert!(md.matches("doc/a/b.md"));
        assert!(!md.matches("doc/a/b.rs"));

        let dot = Glob::compile(".*").unwrap();
        assert!(dot.matches(".gitignore"));
        assert!(!dot.matches(".github/workflows/a.yml"));

        let cls = Glob::compile("a/[!0-9]?.txt").unwrap();
        assert!(cls.matches("a/bx.txt"));
        assert!(!cls.matches("a/1x.txt"));
        assert!(!cls.matches("a/b.txt"));
    }

    #[test]
    fn rejects_invalid_patterns() {
        for bad in [
            "",
            "/abs",
            "dir/",
            "!neg",
            "a//b",
            "./a",
            "a/../b",
            "a\\b",
            "a/{b,c}",
            "a/**b",
            "a/[abc",
            "a/[z-a]",
            "a/[]",
            "a/\0b",
        ] {
            assert!(Glob::compile(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn candidate_range_is_sound() {
        let paths = vec![
            "a/1", "b/1", "pkgs/a/1", "pkgs/fleet/1", "pkgs/fleet/x/2", "pkgs/fleet2/1", "z/1",
        ];
        let g = Glob::compile("pkgs/fleet/**").unwrap();
        let (s, e) = g.candidate_range(&paths);
        assert_eq!(&paths[s..e], &["pkgs/fleet/1", "pkgs/fleet/x/2"]);
    }
}

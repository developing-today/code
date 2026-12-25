//! Used-capability derivation (#10923): the static used-set of a Roc
//! world or library, implemented from the spec
//! `doc/2026-11-11T02-55-00Z_design_used-capability-derivation/` (#5998).
//!
//! The scan closes over the world's Roc sources (§4 step 1), builds the
//! reference graph over every definition in the closure (step 2), marks
//! what the platform's entry points can reach (step 3) and collects the
//! catalog names that reachable definitions place in a capability
//! position (step 4):
//!
//! - (a) a string literal passed where a closure definition takes a
//!   parameter named `cap` — the `RocCap.issue(session, "chat.say")`
//!   position;
//! - (b) the `value` of a `{ key: "cap", value: … }` entry of a request
//!   document under construction (`RocCap.chat_request`);
//! - (c) each element of a `{ key: "subscribe", value: [...] }` list,
//!   normalised with [`Subscription::parse`];
//! - (d) the `cap` fields of `requests` entries and the `subscribe`
//!   entries of a whole wants document written as one string literal.
//!
//! # How the over-approximation rules are realised
//!
//! Every reference to a definition becomes a graph edge, whether it is
//! applied or taken as a value. R1 is the base case; R2 and R3 (a
//! capability-naming function or local function taken as a value) are
//! the value-position edges, which make the function reachable and so
//! contribute every name its body can reach — the sound direction the
//! spec requires. R5 is the edge to a value definition such as
//! `ops = { read: … }` reached through `ops.read`.
//!
//! R4: the platform exposes no runtime-loading API, so the dynamic
//! construct the scan can meet is a capability position filled by a
//! computed (non-literal) name. Forwarding the enclosing definition's
//! own `cap` parameter is not computed: the literal is counted at the
//! forwarding definition's call sites through rule (a).
//!
//! Two front-end limits, both resolved toward over-approximation:
//! static-dispatch method calls (`x.name(…)`) cannot be resolved to a
//! type here, so each takes an edge to every nominal-type member called
//! `name` in the closure; and a pattern that destructures a field named
//! like a top-level definition takes an edge to that definition. A
//! reference this front end cannot resolve is an error, never a skip:
//! a missed edge would understate the used-set while looking exact.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, ProviderRegistry, PurityClass, PurityLevel, Subscription,
    UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, is_known,
};

/// Where the scan reads Roc sources from. Tests use an in-memory map;
/// the tool reads the file system.
pub trait RocSources {
    /// The text of the file at `path`, or `None` when it does not exist.
    fn read(&self, path: &Path) -> Option<String>;
}

/// The file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsSources;

impl RocSources for FsSources {
    fn read(&self, path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }
}

impl RocSources for BTreeMap<PathBuf, String> {
    fn read(&self, path: &Path) -> Option<String> {
        self.get(path).cloned()
    }
}

/// Purity partition derived from a [`UsedCaps`] scan against a
/// [`ProviderRegistry`].
///
/// Structural purity requires BOTH `certified == true` (whole-world scan with
/// no dynamically constructed capability names) AND `used_impure.is_empty()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurityPartition {
    /// Used capabilities classified as [`PurityClass::Pure`].
    pub used_pure: BTreeSet<String>,
    /// Used capabilities classified as [`PurityClass::Impure`] (including
    /// `<unknown>` or any unregistered name, which fail closed here).
    pub used_impure: BTreeSet<String>,
    /// Impurity kind for every entry in `used_impure`.
    pub impurities: BTreeMap<String, ImpurityKind>,
    /// Whether the underlying [`UsedCaps`] scan was certified.
    pub certified: bool,
    /// True iff `certified && used_impure.is_empty()`.
    pub certified_pure: bool,
    /// Derived Track G [`PurityLevel`] (`IDEA-0615`): lattice join of
    /// `registry.min_purity_level_for_name(name)` across `used`, forced to
    /// [`PurityLevel::UnscopedImpure`] whenever `!certified`.
    pub derived_level: PurityLevel,
}

/// The derived used-set (§6.1). Built only through [`UsedCaps::new`],
/// which enforces the spec's invariants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedCaps {
    used: BTreeSet<String>,
    certified: bool,
    entry_points: BTreeSet<String>,
    partial: bool,
    unreachable_refs: BTreeSet<String>,
}

impl UsedCaps {
    /// Build an uncertified record, refusing one that breaks a §6.1
    /// invariant: every name is a catalog name or `<unknown>`, and at
    /// least one entry point. A `certified` request is refused outright
    /// (#25003): certification is sealed by the analyzer, so callers
    /// cannot mark an arbitrary capability set as analyzer-certified
    /// through this public constructor.
    pub fn new(
        used: BTreeSet<String>,
        certified: bool,
        entry_points: BTreeSet<String>,
        partial: bool,
        unreachable_refs: BTreeSet<String>,
    ) -> Result<Self, UsedCapsError> {
        if certified {
            return Err(UsedCapsError::InvalidRecord(
                "certified records are sealed by the analyzer: only derive_used_caps                  (or a record it produced) may carry certified = true (#25003)"
                    .to_owned(),
            ));
        }
        Self::new_analyzer(used, false, entry_points, partial, unreachable_refs)
    }

    /// Test-support constructor (#25003): builds a record with the
    /// analyzer-sealed `certified` flag set, for downstream unit tests
    /// that simulate a genuine scan result. Enabled only by the
    /// `test-support` cargo feature, which no production build enables;
    /// it is not analyzer evidence and must never be used to persist a
    /// certified record.
    #[cfg(feature = "test-support")]
    pub fn new_for_test(
        used: BTreeSet<String>,
        certified: bool,
        entry_points: BTreeSet<String>,
        partial: bool,
        unreachable_refs: BTreeSet<String>,
    ) -> Result<Self, UsedCapsError> {
        Self::new_analyzer(used, certified, entry_points, partial, unreachable_refs)
    }

    /// Full §6.1 validation, including the analyzer-sealed `certified`
    /// flag. Crate-private: only the analyzer (`derive_used_caps`) and
    /// the persisted-record reader (`parse_record`, restoring a record
    /// the analyzer itself produced via `to_record`) may mint or
    /// restore a certified record (#25003).
    pub(crate) fn new_analyzer(
        used: BTreeSet<String>,
        certified: bool,
        entry_points: BTreeSet<String>,
        partial: bool,
        unreachable_refs: BTreeSet<String>,
    ) -> Result<Self, UsedCapsError> {
        let unreachable_refs: BTreeSet<String> = unreachable_refs
            .into_iter()
            .filter(|name| !used.contains(name))
            .collect();
        let invalid = |detail: String| Err(UsedCapsError::InvalidRecord(detail));
        if let Some(bad) = used
            .iter()
            .find(|name| name.as_str() != UNKNOWN_CAP_USAGE_KEY && !is_known(name))
        {
            return invalid(format!("used name {bad:?} is not a catalog name"));
        }
        if certified && used.contains(UNKNOWN_CAP_USAGE_KEY) {
            return invalid(format!("{UNKNOWN_CAP_USAGE_KEY} in a certified record"));
        }
        if certified && partial {
            return invalid("a partial-scope record cannot be certified".to_owned());
        }
        if entry_points.is_empty() {
            return invalid("a record names at least one entry point".to_owned());
        }
        if let Some(bad) = unreachable_refs.iter().find(|name| !is_known(name)) {
            return invalid(format!("unreachable ref {bad:?} is not a catalog name"));
        }
        Ok(Self {
            used,
            certified,
            entry_points,
            partial,
            unreachable_refs,
        })
    }

    /// Catalog names, plus `<unknown>` when an R4 construct was reachable.
    #[must_use]
    pub const fn used(&self) -> &BTreeSet<String> {
        &self.used
    }

    /// False iff an R4 construct was reachable or the scope is partial.
    #[must_use]
    pub const fn certified(&self) -> bool {
        self.certified
    }

    /// The module-qualified entry points the scan was seeded with.
    #[must_use]
    pub const fn entry_points(&self) -> &BTreeSet<String> {
        &self.entry_points
    }

    /// True iff the entry points are not the platform's whole declared
    /// export set (§3).
    #[must_use]
    pub const fn partial(&self) -> bool {
        self.partial
    }

    /// Diagnostic only (§6.2): catalog names referenced only from
    /// unreachable code. Never diffed.
    #[must_use]
    pub const fn unreachable_refs(&self) -> &BTreeSet<String> {
        &self.unreachable_refs
    }

    /// Partition `self.used()` into pure and impure capabilities against
    /// [`PROVIDER_REGISTRY`].
    #[must_use]
    pub fn partition_by_purity(&self) -> PurityPartition {
        self.partition_by_purity_with(&PROVIDER_REGISTRY)
    }

    /// Partition `self.used()` into pure and impure capabilities against an
    /// explicit `registry`.
    ///
    /// Unregistered names and `<unknown>` fail closed into `used_impure` with
    /// [`ImpurityKind::Unknown`].
    #[must_use]
    pub fn partition_by_purity_with(&self, registry: &ProviderRegistry) -> PurityPartition {
        let mut used_pure = BTreeSet::new();
        let mut used_impure = BTreeSet::new();
        let mut impurities = BTreeMap::new();
        let mut derived_level = if self.certified {
            PurityLevel::L1Pure
        } else {
            PurityLevel::UnscopedImpure
        };
        for name in &self.used {
            derived_level = derived_level.join(registry.min_purity_level_for_name(name));
            match registry.purity_for_name(name) {
                PurityClass::Pure => {
                    used_pure.insert(name.clone());
                }
                PurityClass::Impure(kind) => {
                    used_impure.insert(name.clone());
                    impurities.insert(name.clone(), kind);
                }
            }
        }
        let certified_pure = self.certified && used_impure.is_empty();
        PurityPartition {
            used_pure,
            used_impure,
            impurities,
            certified: self.certified,
            certified_pure,
            derived_level,
        }
    }

    /// Used capabilities classified as [`PurityClass::Pure`] in
    /// [`PROVIDER_REGISTRY`].
    #[must_use]
    pub fn used_pure(&self) -> BTreeSet<String> {
        self.partition_by_purity().used_pure
    }

    /// Used capabilities classified as [`PurityClass::Pure`] in `registry`.
    #[must_use]
    pub fn used_pure_with(&self, registry: &ProviderRegistry) -> BTreeSet<String> {
        self.partition_by_purity_with(registry).used_pure
    }

    /// Used capabilities classified as [`PurityClass::Impure`] in
    /// [`PROVIDER_REGISTRY`].
    #[must_use]
    pub fn used_impure(&self) -> BTreeSet<String> {
        self.partition_by_purity().used_impure
    }

    /// Used capabilities classified as [`PurityClass::Impure`] in `registry`.
    #[must_use]
    pub fn used_impure_with(&self, registry: &ProviderRegistry) -> BTreeSet<String> {
        self.partition_by_purity_with(registry).used_impure
    }

    /// True iff this scan is certified AND reaches zero impure capabilities in
    /// [`PROVIDER_REGISTRY`].
    #[must_use]
    pub fn is_certified_pure(&self) -> bool {
        self.partition_by_purity().certified_pure
    }

    /// True iff this scan is certified AND reaches zero impure capabilities in
    /// `registry`.
    #[must_use]
    pub fn is_certified_pure_with(&self, registry: &ProviderRegistry) -> bool {
        self.partition_by_purity_with(registry).certified_pure
    }

    /// The §6.2 registry record for `subject` (for example
    /// `worlds/roc-chat`), as a JSON value with a fixed key order.
    #[must_use]
    pub fn to_record(&self, subject: &str) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("v".to_owned(), Value::from(WANTS_VERSION));
        map.insert("subject".to_owned(), Value::from(subject));
        map.insert("used".to_owned(), strings(&self.used));
        map.insert("certified".to_owned(), Value::from(self.certified));
        map.insert("entry_points".to_owned(), strings(&self.entry_points));
        map.insert(
            "scope".to_owned(),
            Value::from(if self.partial {
                "partial"
            } else {
                "whole-world"
            }),
        );
        if !self.unreachable_refs.is_empty() {
            map.insert(
                "unreachable_refs".to_owned(),
                strings(&self.unreachable_refs),
            );
        }
        Value::Object(map)
    }

    /// The record serialised (§4 step 6: identical inputs give
    /// byte-identical output).
    #[must_use]
    pub fn to_record_string(&self, subject: &str) -> String {
        self.to_record(subject).to_string()
    }

    /// Parse a §6.2 record. Duplicate keys are refused (#6520), as is a
    /// record that breaks an invariant. Returns the subject and the set.
    /// This is the persisted-record boundary (#25003): it restores the
    /// `certified` flag of a record the analyzer itself produced via
    /// `to_record`; constructing a certified record from scratch goes
    /// through the analyzer, never through [`UsedCaps::new`].
    pub fn parse_record(text: &str) -> Result<(String, Self), UsedCapsError> {
        let bad = |detail: &str| UsedCapsError::InvalidRecord(detail.to_owned());
        let value = id_core::json_unique::parse_json_without_duplicate_keys(text)
            .map_err(|e| UsedCapsError::InvalidRecord(e.to_string()))?;
        let obj = value.as_object().ok_or_else(|| bad("not a JSON object"))?;
        if obj.get("v").and_then(Value::as_u64) != Some(WANTS_VERSION) {
            return Err(bad("unsupported or missing version"));
        }
        let subject = obj
            .get("subject")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("missing subject"))?
            .to_owned();
        let set = |key: &str| -> Result<BTreeSet<String>, UsedCapsError> {
            match obj.get(key) {
                None => Ok(BTreeSet::new()),
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| bad("set entries must be strings"))
                    })
                    .collect(),
                Some(_) => Err(bad("sets must be arrays")),
            }
        };
        let certified = obj
            .get("certified")
            .and_then(Value::as_bool)
            .ok_or_else(|| bad("missing certified"))?;
        let partial = match obj.get("scope").and_then(Value::as_str) {
            Some("whole-world") => false,
            Some("partial") => true,
            _ => return Err(bad("scope must be whole-world or partial")),
        };
        let record = Self::new_analyzer(
            set("used")?,
            certified,
            set("entry_points")?,
            partial,
            set("unreachable_refs")?,
        )?;
        Ok((subject, record))
    }

    /// The §6.3 pairing against the world's stable declared surface.
    #[must_use]
    pub fn pair_with_declared(&self, declared: &BTreeSet<String>) -> CapPairing {
        let under_declared = self
            .used
            .iter()
            .filter(|name| name.as_str() != UNKNOWN_CAP_USAGE_KEY && !declared.contains(*name))
            .cloned()
            .collect();
        let over_declared = self
            .certified
            .then(|| declared.difference(&self.used).cloned().collect());
        CapPairing {
            under_declared,
            unknown_use: self.used.contains(UNKNOWN_CAP_USAGE_KEY),
            over_declared,
            partial: self.partial,
        }
    }
}

fn strings(set: &BTreeSet<String>) -> Value {
    Value::Array(set.iter().map(|s| Value::from(s.as_str())).collect())
}

/// A used-set paired with a stable declaration (§6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapPairing {
    /// `used − declared`, without `<unknown>`. Always reportable.
    pub under_declared: BTreeSet<String>,
    /// Whether the scan reached an R4 construct (reported on its own line).
    pub unknown_use: bool,
    /// `declared − used`, only for a certified record; `None` when the
    /// record is uncertified or partial and the side is suppressed.
    pub over_declared: Option<BTreeSet<String>>,
    /// Whether the record covers only part of the world's entry points.
    pub partial: bool,
}

/// Why a scan produced no record (§7). Every variant names the
/// offending artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsedCapsError {
    /// A source file is missing or cannot be parsed.
    Unparseable {
        /// The file.
        file: PathBuf,
        /// What went wrong.
        detail: String,
    },
    /// An import does not resolve inside the scanned packages.
    UnresolvedImport {
        /// The importing file.
        file: PathBuf,
        /// The import as written.
        import: String,
    },
    /// A reference names no definition in the closure.
    UnresolvedReference {
        /// The definition holding the reference.
        definition: String,
        /// The reference as written.
        reference: String,
    },
    /// No entry point resolved, or a requested one does not exist.
    EntryPoints(String),
    /// A capability-position literal is not a catalog name: the world
    /// and the platform disagree on the catalog.
    VersionSkew {
        /// The definition holding the literal.
        definition: String,
        /// The literal (a whole subscription spec when it is one).
        literal: String,
    },
    /// A serialized record is malformed or breaks an invariant.
    InvalidRecord(String),
}

impl fmt::Display for UsedCapsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unparseable { file, detail } => {
                write!(f, "cannot parse {}: {detail}", file.display())
            }
            Self::UnresolvedImport { file, import } => {
                write!(f, "{}: import {import} does not resolve", file.display())
            }
            Self::UnresolvedReference {
                definition,
                reference,
            } => write!(
                f,
                "{definition}: reference {reference} names no definition in the closure"
            ),
            Self::EntryPoints(detail) => write!(f, "entry points: {detail}"),
            Self::VersionSkew {
                definition,
                literal,
            } => write!(
                f,
                "{definition}: capability {literal:?} is not in the platform catalog (version skew)"
            ),
            Self::InvalidRecord(detail) => write!(f, "invalid used-caps record: {detail}"),
        }
    }
}

impl std::error::Error for UsedCapsError {}

// ---------------------------------------------------------------------------
// Lexer

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    /// An identifier, possibly dotted (`RocCap.issue`, `model.cap`).
    Ident(String),
    /// `.name` after an expression: field access or a method.
    DotIdent(String),
    /// A string literal: its text when it has no interpolation. The
    /// interpolated expressions follow as ordinary tokens.
    Str(Option<String>),
    /// Literal text with interpolation holes, followed by the hole
    /// expressions as ordinary tokens.
    InterpolatedStr(String),
    /// A number or character literal.
    Lit,
    /// Punctuation or an operator.
    Op(&'static str),
}

const INTERPOLATION_MARKER: &str = "__id_caps_interpolation_4f77a1__";

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
    col: usize,
    line_start: bool,
}

struct Lexer<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    last_line: usize,
    out: Vec<Token>,
    file: &'a Path,
}

const OPS: &[&str] = &[
    "...", "..", "==", "!=", "=>", "->", "<-", "|>", ":=", "::", "<=", ">=", "&&", "||", "//",
    "??", "(", ")", "{", "}", "[", "]", ",", ":", "|", "=", ".", "+", "-", "*", "/", "%", "<", ">",
    "!", "&", "^", "?", "\\", "@", "$", ";", "~",
];

const fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

const fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl<'a> Lexer<'a> {
    fn new(text: &str, file: &'a Path) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
            line: 1,
            col: 0,
            last_line: 0,
            out: Vec::new(),
            file,
        }
    }

    fn err(&self, detail: &str) -> UsedCapsError {
        UsedCapsError::Unparseable {
            file: self.file.to_path_buf(),
            detail: format!("line {}: {detail}", self.line),
        }
    }

    fn peek(&self, off: usize) -> Option<char> {
        self.chars.get(self.pos + off).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 0;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn push(&mut self, tok: Tok, line: usize, col: usize) {
        let line_start = line != self.last_line;
        self.last_line = line;
        self.out.push(Token {
            tok,
            line,
            col,
            line_start,
        });
    }

    fn ident_run(&mut self) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek(0) {
            if is_ident_char(c) {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if self.peek(0) == Some('!') && self.peek(1) != Some('=') {
            s.push('!');
            self.bump();
        }
        s
    }

    /// Lex until the input ends, or (when `close_on_brace`) until the
    /// `}` that closes an interpolation opened by the caller.
    fn run(&mut self, close_on_brace: bool) -> Result<(), UsedCapsError> {
        let mut depth = 0usize;
        while let Some(c) = self.peek(0) {
            let (line, col) = (self.line, self.col);
            if c.is_whitespace() {
                self.bump();
            } else if c == '#' {
                while let Some(c) = self.peek(0) {
                    if c == '\n' {
                        break;
                    }
                    self.bump();
                }
            } else if c == '"' {
                self.string(line, col)?;
            } else if c == '\'' {
                self.bump();
                loop {
                    match self.bump() {
                        Some('\\') => {
                            self.bump();
                        }
                        Some('\'') => break,
                        Some(_) => {}
                        None => return Err(self.err("unterminated character literal")),
                    }
                }
                self.push(Tok::Lit, line, col);
            } else if c.is_ascii_digit() {
                while let Some(c) = self.peek(0) {
                    let more = is_ident_char(c)
                        || (c == '.' && self.peek(1).is_some_and(|d| d.is_ascii_digit()));
                    if !more {
                        break;
                    }
                    self.bump();
                }
                self.push(Tok::Lit, line, col);
            } else if is_ident_start(c) {
                let mut name = self.ident_run();
                while self.peek(0) == Some('.') && self.peek(1).is_some_and(is_ident_start) {
                    self.bump();
                    name.push('.');
                    name.push_str(&self.ident_run());
                }
                self.push(Tok::Ident(name), line, col);
            } else if c == '.'
                && self.peek(1).is_some_and(is_ident_start)
                && self.out.last().is_some_and(|t| {
                    matches!(
                        t.tok,
                        Tok::Op(")" | "]" | "}") | Tok::Str(_) | Tok::InterpolatedStr(_) | Tok::Lit
                    )
                })
            {
                self.bump();
                let name = self.ident_run();
                self.push(Tok::DotIdent(name), line, col);
            } else {
                let op = OPS
                    .iter()
                    .find(|op| {
                        op.chars()
                            .enumerate()
                            .all(|(i, oc)| self.peek(i) == Some(oc))
                    })
                    .copied()
                    .ok_or_else(|| self.err(&format!("unexpected character {c:?}")))?;
                if close_on_brace && op == "}" && depth == 0 {
                    self.bump();
                    return Ok(());
                }
                match op {
                    "{" | "(" | "[" => depth += 1,
                    "}" | ")" | "]" => depth = depth.saturating_sub(1),
                    _ => {}
                }
                for _ in 0..op.chars().count() {
                    self.bump();
                }
                self.push(Tok::Op(op), line, col);
            }
        }
        if close_on_brace {
            Err(self.err("unterminated string interpolation"))
        } else {
            Ok(())
        }
    }

    fn string(&mut self, line: usize, col: usize) -> Result<(), UsedCapsError> {
        let triple = self.peek(1) == Some('"') && self.peek(2) == Some('"');
        for _ in 0..if triple { 3 } else { 1 } {
            self.bump();
        }
        let mut text = String::new();
        let mut interpolated = false;
        // Interpolated expressions are lexed into their own buffer and
        // appended after the string token, so the string stays one token.
        let mut inner: Vec<Token> = Vec::new();
        loop {
            let Some(c) = self.peek(0) else {
                return Err(self.err("unterminated string literal"));
            };
            if triple && c == '"' && self.peek(1) == Some('"') && self.peek(2) == Some('"') {
                for _ in 0..3 {
                    self.bump();
                }
                break;
            }
            if !triple && c == '"' {
                self.bump();
                break;
            }
            if !triple && c == '\n' {
                return Err(self.err("newline in string literal"));
            }
            if c == '$' && self.peek(1) == Some('{') {
                self.bump();
                self.bump();
                interpolated = true;
                text.push_str(INTERPOLATION_MARKER);
                let saved = std::mem::take(&mut self.out);
                let saved_last = self.last_line;
                self.run(true)?;
                inner.extend(std::mem::replace(&mut self.out, saved));
                self.last_line = saved_last;
                continue;
            }
            self.bump();
            if c != '\\' {
                text.push(c);
                continue;
            }
            match self.bump() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('r') => text.push('\r'),
                Some('u') if self.peek(0) == Some('(') => {
                    self.bump();
                    let mut hex = String::new();
                    while let Some(h) = self.bump() {
                        if h == ')' {
                            break;
                        }
                        hex.push(h);
                    }
                    let ch = u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| self.err("bad unicode escape"))?;
                    text.push(ch);
                }
                Some(other) => text.push(other),
                None => return Err(self.err("unterminated string literal")),
            }
        }
        self.push(
            if interpolated {
                Tok::InterpolatedStr(text)
            } else {
                Tok::Str(Some(text))
            },
            line,
            col,
        );
        for mut t in inner {
            t.line_start = false;
            self.out.push(t);
        }
        Ok(())
    }
}

fn lex(text: &str, file: &Path) -> Result<Vec<Token>, UsedCapsError> {
    let mut lexer = Lexer::new(text, file);
    lexer.run(false)?;
    Ok(lexer.out)
}

// ---------------------------------------------------------------------------
// Modules and definitions

/// One definition: a top-level value/function, or a member of a nominal
/// type's `.{ … }` block.
#[derive(Debug)]
struct Def {
    name: String,
    /// The body tokens after `=`.
    body: Vec<Token>,
    /// Lambda parameter names by position (`""` for a pattern).
    params: Vec<String>,
    /// Whether this is a member of a nominal type block (the targets of
    /// static-dispatch method calls).
    member: bool,
}

#[derive(Debug)]
struct Module {
    path: PathBuf,
    stem: String,
    /// The header keyword (`app`, `package`, `platform`), if any.
    kind: Option<String>,
    header: Vec<Token>,
    /// Imported module alias -> module path.
    imports: BTreeMap<String, PathBuf>,
    /// Bare local names brought in with `exposing [...]` -> `(module_path, remote_name)`.
    exposed_names: BTreeMap<String, (PathBuf, String)>,
    /// Nominal type names declared here (they alias the module itself).
    types: BTreeSet<String>,
    defs: BTreeMap<String, Def>,
    /// Earlier definitions overwritten by a same-name definition in this module
    /// (retained so reachability never drops edges or capabilities on collisions).
    shadowed_defs: BTreeMap<String, Vec<Def>>,
    /// Definition names defined or exposed more than once in this module
    /// (duplicate top-level defs, top-level + nominal-member collisions, or
    /// multiple nominal types defining the same member name).
    ambiguous_defs: BTreeSet<String>,
}

impl Module {
    fn insert_def(&mut self, def: Def) {
        let name = def.name.clone();
        if let Some(prev) = self.defs.insert(name.clone(), def) {
            self.ambiguous_defs.insert(name.clone());
            self.shadowed_defs.entry(name).or_default().push(prev);
        }
    }

    fn defs_named(&self, name: &str) -> impl Iterator<Item = &Def> {
        self.defs
            .get(name)
            .into_iter()
            .chain(self.shadowed_defs.get(name).into_iter().flatten())
    }

    fn has_member_def(&self, name: &str) -> bool {
        self.defs_named(name).any(|d| d.member)
    }
}

fn qname(stem: &str, def: &str) -> String {
    format!("{stem}.{def}")
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

fn sibling(file: &Path, rel: &str) -> PathBuf {
    normalize(&file.parent().unwrap_or_else(|| Path::new("")).join(rel))
}

fn is_lower_ident(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
}

fn is_upper_ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

fn op(t: Option<&Token>, want: &str) -> bool {
    t.is_some_and(|t| matches!(t.tok, Tok::Op(o) if o == want))
}

fn ident(t: Option<&Token>) -> Option<&str> {
    match t.map(|t| &t.tok) {
        Some(Tok::Ident(s)) => Some(s),
        _ => None,
    }
}

/// The index of the bracket that matches the opener at `open`, or `None` if
/// unclosed or mismatched.
fn matched_close_of(tokens: &[Token], open: usize) -> Option<usize> {
    let want = match tokens.get(open).map(|t| &t.tok) {
        Some(Tok::Op("(")) => ")",
        Some(Tok::Op("[")) => "]",
        Some(Tok::Op("{")) => "}",
        _ => return None,
    };
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        match t.tok {
            Tok::Op("(" | "[" | "{") => depth += 1,
            Tok::Op(")" | "]" | "}") => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return (t.tok == Tok::Op(want)).then_some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Split `tokens` (the inside of a bracket pair) at depth-0 commas. The
/// commas of a lambda's `|a, b|` parameter list do not split.
fn split_commas(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut in_params = false;
    let mut start = 0;
    for (i, t) in tokens.iter().enumerate() {
        match t.tok {
            Tok::Op("(" | "[" | "{") => depth += 1,
            Tok::Op(")" | "]" | "}") => depth = depth.saturating_sub(1),
            Tok::Op("|") if depth == 0 => in_params = !in_params,
            Tok::Op(",") if depth == 0 && !in_params => {
                parts.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        parts.push(&tokens[start..]);
    }
    parts
}

/// For a top-level item starting at `i`, return the index of its declaration
/// operator (`=`, `:`, `:=`, or `::`), skipping any generic parameter list
/// `(a, ...)` on an uppercase type head. Returns `None` if an uppercase type
/// head opens `(` without a matching `)`.
fn top_item_op_idx(tokens: &[Token], i: usize) -> Option<usize> {
    if ident(tokens.get(i)).is_some_and(|name| is_upper_ident(name) && !name.contains('.'))
        && op(tokens.get(i + 1), "(")
    {
        let mut depth = 0usize;
        for (j, t) in tokens.iter().enumerate().skip(i + 1) {
            match t.tok {
                Tok::Op("(") => depth += 1,
                Tok::Op(")") => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(j + 1);
                    }
                }
                _ => {}
            }
        }
        None
    } else {
        Some(i + 1)
    }
}

/// Whether the item starting at `i` (a line-start token) begins a new
/// definition, annotation, type declaration or import.
fn starts_item(tokens: &[Token], i: usize) -> bool {
    match ident(tokens.get(i)) {
        Some("import" | "expect") => true,
        Some(name) if !name.contains('.') => top_item_op_idx(tokens, i).is_some_and(|op_idx| {
            op(tokens.get(op_idx), "=")
                || op(tokens.get(op_idx), ":")
                || op(tokens.get(op_idx), ":=")
                || op(tokens.get(op_idx), "::")
        }),
        _ => false,
    }
}

/// Lambda parameter names when `body` starts with `|a, b|`.
fn lambda_params(body: &[Token]) -> Vec<String> {
    if !op(body.first(), "|") {
        return Vec::new();
    }
    let Some(end) = body.iter().skip(1).position(|t| t.tok == Tok::Op("|")) else {
        return Vec::new();
    };
    split_commas(&body[1..=end])
        .into_iter()
        .map(|part| match part {
            [one] => ident(Some(one)).unwrap_or("").to_owned(),
            _ => String::new(),
        })
        .collect()
}

fn parse_module(path: &Path, text: &str) -> Result<Module, UsedCapsError> {
    let tokens = lex(text, path)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let mut module = Module {
        path: path.to_path_buf(),
        stem,
        kind: None,
        header: Vec::new(),
        imports: BTreeMap::new(),
        exposed_names: BTreeMap::new(),
        types: BTreeSet::new(),
        defs: BTreeMap::new(),
        shadowed_defs: BTreeMap::new(),
        ambiguous_defs: BTreeSet::new(),
    };
    let mut i = 0;
    if let Some(kw @ ("app" | "package" | "platform" | "module")) = ident(tokens.first()) {
        module.kind = Some(kw.to_owned());
        i = 1;
        // The header runs until the first depth-0 column-0 token past
        // its opening line. Depth matters: a multi-line header whose
        // closing brace sits in column 0 (the starter apps' `app`
        // headers, which add package entries beside `pf: platform`)
        // is still header, not a top-level item.
        let mut depth = 0isize;
        while i < tokens.len() {
            let t = &tokens[i];
            if depth == 0 && i > 1 && t.line_start && t.col == 0 {
                break;
            }
            match t.tok {
                Tok::Op("(" | "[" | "{") => depth += 1,
                Tok::Op(")" | "]" | "}") => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        module.header = tokens[..i].to_vec();
    }
    let unparseable = |at: &Token, detail: &str| UsedCapsError::Unparseable {
        file: path.to_path_buf(),
        detail: format!("line {}: {detail}", at.line),
    };
    while i < tokens.len() {
        let t = &tokens[i];
        if !(t.line_start && t.col == 0) {
            return Err(unparseable(t, "expected a top-level item"));
        }
        // The extent of this item: up to the next depth-0 column-0 item.
        let mut end = i + 1;
        let mut depth = 0isize;
        while end < tokens.len() {
            let u = &tokens[end];
            if depth <= 0 && u.line_start && u.col == 0 && starts_item(&tokens, end) {
                break;
            }
            match u.tok {
                Tok::Op("(" | "[" | "{") => depth += 1,
                Tok::Op(")" | "]" | "}") => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        let item = &tokens[i..end];
        let op_idx = top_item_op_idx(item, 0);
        let op_tok = op_idx.and_then(|k| item.get(k)).map(|t| &t.tok);
        match (ident(item.first()), op_tok) {
            (Some("import"), _) => module_import(&mut module, item)?,
            (Some("expect"), _) => {}
            (Some(name), Some(Tok::Op("="))) if is_lower_ident(name) && !name.contains('.') => {
                let body = item[2..].to_vec();
                module.insert_def(Def {
                    name: name.to_owned(),
                    params: lambda_params(&body),
                    body,
                    member: false,
                });
            }
            (Some(name), Some(Tok::Op(":=" | "::")))
                if is_upper_ident(name) && !name.contains('.') =>
            {
                module.types.insert(name.to_owned());
                if let Some(op_idx) = op_idx {
                    nominal_members(&mut module, item, op_idx, path)?;
                }
            }
            // Value annotations and type aliases (never entry points).
            (Some(name), Some(Tok::Op(":")))
                if !name.contains('.') && (is_lower_ident(name) || is_upper_ident(name)) => {}
            _ => return Err(unparseable(t, "unrecognised top-level item")),
        }
        i = end;
    }
    Ok(module)
}

/// The members of a nominal type's `.{ … }` block.
fn nominal_members(
    module: &mut Module,
    item: &[Token],
    op_idx: usize,
    path: &Path,
) -> Result<(), UsedCapsError> {
    // Find `.` `{` at depth 0 after the backing type.
    let mut depth = 0usize;
    let mut open = None;
    for (k, t) in item.iter().enumerate().skip(op_idx + 1) {
        match t.tok {
            Tok::Op("(" | "[" | "{") => {
                if depth == 0 && k > 0 && op(item.get(k - 1), ".") && t.tok == Tok::Op("{") {
                    open = Some(k);
                    break;
                }
                depth += 1;
            }
            Tok::Op(")" | "]" | "}") => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let Some(open) = open else {
        return Ok(());
    };
    let Some(close) = matched_close_of(item, open) else {
        return Err(UsedCapsError::Unparseable {
            file: path.to_path_buf(),
            detail: format!("line {}: unterminated type block", item[open].line),
        });
    };
    let block = &item[open + 1..close];
    let Some(first) = block.first() else {
        return Ok(());
    };
    let indent = first.col;
    let mut k = 0;
    while k < block.len() {
        let t = &block[k];
        if !(t.line_start && t.col == indent) {
            return Err(UsedCapsError::Unparseable {
                file: path.to_path_buf(),
                detail: format!("line {}: expected a member of the type block", t.line),
            });
        }
        let mut end = k + 1;
        let mut depth = 0isize;
        while end < block.len() {
            let u = &block[end];
            if depth <= 0 && u.line_start && u.col <= indent {
                break;
            }
            match u.tok {
                Tok::Op("(" | "[" | "{") => depth += 1,
                Tok::Op(")" | "]" | "}") => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        let member = &block[k..end];
        if let (Some(name), true) = (ident(member.first()), op(member.get(1), "="))
            && is_lower_ident(name)
        {
            let body = member[2..].to_vec();
            module.insert_def(Def {
                name: name.to_owned(),
                params: lambda_params(&body),
                body,
                member: true,
            });
        }
        k = end;
    }
    Ok(())
}

fn module_import(module: &mut Module, item: &[Token]) -> Result<(), UsedCapsError> {
    let Some(target) = ident(item.get(1)) else {
        return Err(UsedCapsError::Unparseable {
            file: module.path.clone(),
            detail: format!("line {}: malformed import", item[0].line),
        });
    };
    // Resolved later, once the package header is known; record the raw form.
    let alias = if ident(item.get(2)) == Some("as") {
        let Some(a) = ident(item.get(3)) else {
            return Err(UsedCapsError::Unparseable {
                file: module.path.clone(),
                detail: format!("line {}: malformed import alias", item[0].line),
            });
        };
        a.to_owned()
    } else {
        target.rsplit('.').next().unwrap_or(target).to_owned()
    };
    if module.imports.contains_key(&alias) {
        return Err(UsedCapsError::Unparseable {
            file: module.path.clone(),
            detail: format!("line {}: duplicate import alias {alias}", item[0].line),
        });
    }
    if let Some(k) = item.iter().position(|t| ident(Some(t)) == Some("exposing")) {
        if !op(item.get(k + 1), "[") {
            return Err(UsedCapsError::Unparseable {
                file: module.path.clone(),
                detail: format!("line {}: malformed exposing list", item[k].line),
            });
        }
        let Some(close) = matched_close_of(item, k + 1) else {
            return Err(UsedCapsError::Unparseable {
                file: module.path.clone(),
                detail: format!("line {}: unterminated exposing list", item[k].line),
            });
        };
        for part in split_commas(&item[k + 2..close]) {
            let (local, orig) = match part {
                [
                    Token {
                        tok: Tok::Ident(name),
                        ..
                    },
                ] => (name.clone(), name.clone()),
                [
                    Token {
                        tok: Tok::Ident(orig),
                        ..
                    },
                    Token {
                        tok: Tok::Ident(kw),
                        ..
                    },
                    Token {
                        tok: Tok::Ident(local),
                        ..
                    },
                ] if kw == "as" => (local.clone(), orig.clone()),
                _ => {
                    let line = part.first().unwrap_or(&item[k]).line;
                    return Err(UsedCapsError::Unparseable {
                        file: module.path.clone(),
                        detail: format!("line {line}: unsupported exposing item"),
                    });
                }
            };
            if module.exposed_names.contains_key(&local) {
                module.ambiguous_defs.insert(local.clone());
                return Err(UsedCapsError::Unparseable {
                    file: module.path.clone(),
                    detail: format!("line {}: duplicate exposed name {local}", part[0].line),
                });
            }
            module
                .exposed_names
                .insert(local, (PathBuf::from(&alias), orig));
        }
    }
    module.imports.insert(alias, PathBuf::from(target));
    Ok(())
}

/// `alias: [platform] "path"` entries of a header's package record:
/// the braces after the exposed list of an app or package, or after
/// `packages` in a platform header. The flag marks a `platform` entry.
fn header_package_entries(header: &[Token]) -> Vec<(String, String, bool)> {
    let open = if ident(header.first()) == Some("platform") {
        header
            .iter()
            .position(|t| ident(Some(t)) == Some("packages"))
            .map(|k| k + 1)
            .filter(|k| op(header.get(*k), "{"))
    } else {
        header
            .iter()
            .position(|t| t.tok == Tok::Op("["))
            .and_then(|k| matched_close_of(header, k).map(|c| c + 1))
            .filter(|k| op(header.get(*k), "{"))
    };
    let Some(open) = open else {
        return Vec::new();
    };
    let Some(close) = matched_close_of(header, open) else {
        return Vec::new();
    };
    split_commas(&header[open + 1..close])
        .into_iter()
        .filter_map(|part| {
            let alias = ident(part.first())?;
            let path = part.iter().find_map(|t| match &t.tok {
                Tok::Str(Some(s)) if !s.contains(INTERPOLATION_MARKER) => Some(s.clone()),
                _ => None,
            })?;
            let platform = part.iter().any(|t| ident(Some(t)) == Some("platform"));
            Some((alias.to_owned(), path, platform))
        })
        .collect()
}

fn header_packages(header: &[Token]) -> Vec<(String, String)> {
    header_package_entries(header)
        .into_iter()
        .map(|(alias, path, _)| (alias, path))
        .collect()
}

/// The names in the first `[ … ]` of a header (`app [program]`,
/// `package [Greeter]`).
fn header_exposes(header: &[Token]) -> Vec<String> {
    let Some(open) = header.iter().position(|t| t.tok == Tok::Op("[")) else {
        return Vec::new();
    };
    let Some(close) = matched_close_of(header, open) else {
        return Vec::new();
    };
    header[open + 1..close]
        .iter()
        .filter_map(|t| ident(Some(t)).map(str::to_owned))
        .collect()
}

/// A platform header's required program fields: the record after
/// `for <name> :` in its `requires` block.
fn platform_required_fields(header: &[Token]) -> Option<(String, Vec<String>)> {
    let k = header.iter().position(|t| ident(Some(t)) == Some("for"))?;
    let value = ident(header.get(k + 1))?.to_owned();
    if !op(header.get(k + 2), ":") || !op(header.get(k + 3), "{") {
        return None;
    }
    let close = matched_close_of(header, k + 3)?;
    // `update : model, U64, Str -> model` splits at its argument commas;
    // only parts of the form `name :` start a field.
    let fields = split_commas(&header[k + 4..close])
        .into_iter()
        .filter(|part| op(part.get(1), ":"))
        .filter_map(|part| {
            ident(part.first())
                .filter(|n| is_lower_ident(n))
                .map(str::to_owned)
        })
        .collect();
    Some((value, fields))
}

// ---------------------------------------------------------------------------
// The scan

struct Closure {
    modules: Vec<Module>,
    by_path: BTreeMap<PathBuf, usize>,
}

/// Node id: (module index, definition name).
type Node = (usize, String);

fn read_source(sources: &dyn RocSources, path: &Path) -> Result<String, UsedCapsError> {
    sources
        .read(path)
        .ok_or_else(|| UsedCapsError::Unparseable {
            file: path.to_path_buf(),
            detail: "file not found".to_owned(),
        })
}

/// Parse the source closure of `entry` (§4 step 1): the entry module,
/// everything it imports, recursively, and — for a package root — its
/// exposed modules. Each module resolves `alias.Name` imports through
/// the header of the package it belongs to.
fn load_closure(sources: &dyn RocSources, entry: &Path) -> Result<Closure, UsedCapsError> {
    let entry = normalize(entry);
    let mut closure = Closure {
        modules: Vec::new(),
        by_path: BTreeMap::new(),
    };
    // Package root -> its alias map (alias -> root file of the target).
    let mut roots: BTreeMap<PathBuf, BTreeMap<String, PathBuf>> = BTreeMap::new();
    let mut queue: VecDeque<(PathBuf, PathBuf)> = VecDeque::from([(entry.clone(), entry)]);
    while let Some((path, root)) = queue.pop_front() {
        if closure.by_path.contains_key(&path) {
            continue;
        }
        if !roots.contains_key(&root) {
            let header = parse_module(&root, &read_source(sources, &root)?)?.header;
            let aliases = header_packages(&header)
                .into_iter()
                .map(|(alias, rel)| (alias, sibling(&root, &rel)))
                .collect();
            roots.insert(root.clone(), aliases);
        }
        let mut module = parse_module(&path, &read_source(sources, &path)?)?;
        if closure.modules.is_empty() && module.kind.as_deref() == Some("package") {
            for name in header_exposes(&module.header) {
                queue.push_back((sibling(&path, &format!("{name}.roc")), root.clone()));
            }
        }
        let mut resolved = BTreeMap::new();
        for (alias, raw) in std::mem::take(&mut module.imports) {
            let raw = raw.to_string_lossy().into_owned();
            let unresolved = || UsedCapsError::UnresolvedImport {
                file: path.clone(),
                import: raw.clone(),
            };
            let (target, target_root) = match raw.split_once('.') {
                Some((pkg, name)) => {
                    let pkg_root = roots
                        .get(&root)
                        .and_then(|aliases| aliases.get(pkg))
                        .cloned()
                        .ok_or_else(unresolved)?;
                    (sibling(&pkg_root, &format!("{name}.roc")), pkg_root)
                }
                None => (sibling(&path, &format!("{raw}.roc")), root.clone()),
            };
            if sources.read(&target).is_none() {
                return Err(unresolved());
            }
            queue.push_back((target.clone(), target_root));
            resolved.insert(alias, target);
        }
        for (local_name, (raw_alias, orig_name)) in std::mem::take(&mut module.exposed_names) {
            let alias = raw_alias.to_string_lossy();
            if let Some(target) = resolved.get(alias.as_ref()) {
                module
                    .exposed_names
                    .insert(local_name, (target.clone(), orig_name));
            }
        }
        module.imports = resolved;
        closure.by_path.insert(path, closure.modules.len());
        closure.modules.push(module);
    }
    Ok(closure)
}

/// What one reachable definition contributes.
#[derive(Default)]
struct Facts {
    edges: BTreeSet<Node>,
    names: BTreeSet<String>,
    dynamic: bool,
}

struct Scanner<'c> {
    closure: &'c Closure,
    /// Method name -> nominal members with that name.
    members: BTreeMap<String, Vec<Node>>,
}

impl<'c> Scanner<'c> {
    fn new(closure: &'c Closure) -> Self {
        let mut members: BTreeMap<String, Vec<Node>> = BTreeMap::new();
        for (m, module) in closure.modules.iter().enumerate() {
            for name in module.defs.keys() {
                if module.has_member_def(name) {
                    members
                        .entry(name.clone())
                        .or_default()
                        .push((m, name.clone()));
                }
            }
        }
        Self { closure, members }
    }

    fn label(&self, node: &Node) -> String {
        qname(&self.closure.modules[node.0].stem, &node.1)
    }

    /// Resolve a dotted identifier to the definition it names, if any.
    /// `Ok(None)` is a local, a builtin, a field access or a tag.
    fn resolve(&self, m: usize, name: &str) -> Result<Option<Node>, String> {
        let module = &self.closure.modules[m];
        let mut segs = name.split('.');
        let head = segs.next().unwrap_or_default();
        if is_upper_ident(head) {
            let Some(member) = segs.next() else {
                return Ok(None);
            };
            if !is_lower_ident(member) {
                return Ok(None); // a tag or a type
            }
            let target = if module.types.contains(head) {
                Some(m)
            } else {
                module
                    .imports
                    .get(head)
                    .and_then(|p| self.closure.by_path.get(p).copied())
            };
            let Some(target) = target else {
                return Ok(None); // a builtin module (List, Str, …)
            };
            let member = member.trim_end_matches('!');
            let bare = member.to_owned();
            return if self.closure.modules[target].defs.contains_key(&bare) {
                Ok(Some((target, bare)))
            } else {
                Err(name.to_owned())
            };
        }
        if module.defs.contains_key(head) {
            return Ok(Some((m, head.to_owned())));
        }
        if let Some((path, orig_name)) = module.exposed_names.get(head)
            && let Some(&target) = self.closure.by_path.get(path)
            && self.closure.modules[target].defs.contains_key(orig_name)
        {
            return Ok(Some((target, orig_name.clone())));
        }
        Ok(None)
    }

    fn facts(&self, node: &Node) -> Result<Facts, UsedCapsError> {
        let module = &self.closure.modules[node.0];
        let label = self.label(node);
        let mut facts = Facts::default();
        let unresolved = |reference: String| UsedCapsError::UnresolvedReference {
            definition: label.clone(),
            reference,
        };
        let mut use_name = |facts: &mut Facts, name: String| -> Result<(), UsedCapsError> {
            if is_known(&name) {
                facts.names.insert(name);
                Ok(())
            } else {
                Err(UsedCapsError::VersionSkew {
                    definition: label.clone(),
                    literal: name,
                })
            }
        };

        for def in module.defs_named(&node.1) {
            let body = &def.body;
            let own_cap_param =
                def.params.iter().any(|p| p == "cap") && cap_param_is_never_rebound(def);
            // A capability-position expression: a literal, a forwarded `cap`
            // parameter, or a computed name (R4).
            let cap_expr = |expr: &[Token]| -> Option<Option<String>> {
                let inner = match expr {
                    [f, open, rest @ .., close]
                        if ident(Some(f)).is_some_and(|f| f.ends_with(".String"))
                            && open.tok == Tok::Op("(")
                            && close.tok == Tok::Op(")") =>
                    {
                        rest
                    }
                    other => other,
                };
                match inner {
                    [
                        Token {
                            tok: Tok::Str(Some(s)),
                            ..
                        },
                    ] if !s.contains(INTERPOLATION_MARKER) => Some(Some(s.clone())),
                    [one] if own_cap_param && ident(Some(one)) == Some("cap") => Some(None),
                    _ => None,
                }
            };

            for (k, t) in body.iter().enumerate() {
                match &t.tok {
                    Tok::Ident(name) => {
                        // A record label or local annotation is not a reference.
                        if !name.contains('.') && op(body.get(k + 1), ":") {
                            continue;
                        }
                        let applied = op(body.get(k + 1), "(");
                        let head_lower = is_lower_ident(name);
                        if head_lower && applied && name.contains('.') {
                            let method = name.rsplit('.').next().unwrap_or_default();
                            self.method_edges(method, &mut facts);
                        }
                        let Some(target) = self.resolve(node.0, name).map_err(unresolved)? else {
                            continue;
                        };
                        let mut targets = vec![target];
                        if !name.contains('.')
                            && let Some((path, orig_name)) = module.exposed_names.get(name)
                            && let Some(&exp_mod) = self.closure.by_path.get(path)
                            && self.closure.modules[exp_mod].defs.contains_key(orig_name)
                        {
                            let exp_target = (exp_mod, orig_name.clone());
                            if exp_target != targets[0] {
                                targets.push(exp_target);
                            }
                        }
                        // (a): literals passed where the callee takes `cap`.
                        if applied
                            && !(head_lower && name.contains('.'))
                            && targets.iter().any(|t_node| {
                                self.closure.modules[t_node.0]
                                    .defs_named(&t_node.1)
                                    .any(|c| c.params.iter().any(|p| p == "cap"))
                            })
                        {
                            if let Some(close) = matched_close_of(body, k + 1) {
                                let args = split_commas(&body[k + 2..close]);
                                for t_node in &targets {
                                    for callee in
                                        self.closure.modules[t_node.0].defs_named(&t_node.1)
                                    {
                                        if !callee.params.iter().any(|p| p == "cap") {
                                            continue;
                                        }
                                        for (idx, arg) in args.iter().enumerate() {
                                            if callee.params.get(idx).map(String::as_str)
                                                != Some("cap")
                                            {
                                                continue;
                                            }
                                            match cap_expr(arg) {
                                                Some(Some(lit)) => use_name(&mut facts, lit)?,
                                                Some(None) => {}
                                                None if self
                                                    .is_numeric_cap_arg(node.0, def, arg) => {}
                                                None => facts.dynamic = true,
                                            }
                                        }
                                    }
                                }
                            } else {
                                facts.dynamic = true;
                            }
                        }
                        facts.edges.extend(targets);
                    }
                    Tok::DotIdent(method) if op(body.get(k + 1), "(") => {
                        self.method_edges(method, &mut facts);
                    }
                    Tok::Op("{") => {
                        if let Some(close) = matched_close_of(body, k) {
                            Self::document_entry(
                                &body[k + 1..close],
                                &cap_expr,
                                &mut facts,
                                &mut use_name,
                            )?;
                        }
                    }
                    Tok::Str(Some(text)) => {
                        Self::serialized_document(text, &mut facts, &mut use_name)?;
                    }
                    Tok::InterpolatedStr(text) => {
                        Self::serialized_document(text, &mut facts, &mut use_name)?;
                    }
                    _ => {}
                }
            }
        }
        Ok(facts)
    }

    /// Whether `arg` is a numeric/character literal or an unambiguously
    /// resolved, non-member, zero-parameter constant whose body is a single
    /// numeric/character literal and whose occurrences in `caller_def` are all
    /// provably non-binding value uses.
    fn is_numeric_cap_arg(&self, caller_mod: usize, caller_def: &Def, arg: &[Token]) -> bool {
        match arg {
            [Token { tok: Tok::Lit, .. }] => true,
            [
                Token {
                    tok: Tok::Ident(name),
                    ..
                },
            ] => {
                if name.ends_with('!') {
                    return false;
                }
                let caller = &self.closure.modules[caller_mod];
                if let Some((head, rest)) = name.split_once('.') {
                    if !is_upper_ident(head)
                        || rest.contains('.')
                        || !is_lower_ident(rest)
                        || caller.types.contains(head)
                    {
                        return false;
                    }
                    let Ok(Some((m, def_name))) = self.resolve(caller_mod, name) else {
                        return false;
                    };
                    let target = &self.closure.modules[m];
                    if target.ambiguous_defs.contains(&def_name)
                        || target.types.contains(head)
                        || target.types.contains(&target.stem)
                        || (m != caller_mod
                            && (target.kind.as_deref() != Some("module")
                                || target.exposed_names.contains_key(&def_name)
                                || !header_exposes(&target.header).contains(&def_name)))
                    {
                        return false;
                    }
                    let d = &target.defs[&def_name];
                    !d.member
                        && d.params.is_empty()
                        && matches!(d.body.as_slice(), [Token { tok: Tok::Lit, .. }])
                } else {
                    if !is_lower_ident(name)
                        || caller.ambiguous_defs.contains(name)
                        || !all_occurrences_are_safe_uses(caller_def, name)
                    {
                        return false;
                    }
                    let Ok(Some((m, def_name))) = self.resolve(caller_mod, name) else {
                        return false;
                    };
                    if caller.exposed_names.contains_key(name) && m == caller_mod {
                        return false;
                    }
                    let target = &self.closure.modules[m];
                    if target.ambiguous_defs.contains(&def_name)
                        || (m != caller_mod
                            && (target.kind.as_deref() != Some("module")
                                || target.types.contains(&target.stem)
                                || target.exposed_names.contains_key(&def_name)
                                || !header_exposes(&target.header).contains(&def_name)))
                    {
                        return false;
                    }
                    let d = &target.defs[&def_name];
                    !d.member
                        && d.params.is_empty()
                        && matches!(d.body.as_slice(), [Token { tok: Tok::Lit, .. }])
                }
            }
            _ => false,
        }
    }

    fn method_edges(&self, method: &str, facts: &mut Facts) {
        if let Some(targets) = self.members.get(method.trim_end_matches('!')) {
            facts.edges.extend(targets.iter().cloned());
        }
    }

    /// (b) and (c): a `{ key: "cap" | "subscribe", value: … }` record.
    fn document_entry(
        inside: &[Token],
        cap_expr: &dyn Fn(&[Token]) -> Option<Option<String>>,
        facts: &mut Facts,
        use_name: &mut dyn FnMut(&mut Facts, String) -> Result<(), UsedCapsError>,
    ) -> Result<(), UsedCapsError> {
        let mut key = None;
        let mut value: Option<&[Token]> = None;
        for field in split_commas(inside) {
            match (ident(field.first()), op(field.get(1), ":")) {
                (Some("key"), true) => {
                    if let [
                        Token {
                            tok: Tok::Str(Some(s)),
                            ..
                        },
                    ] = &field[2..]
                    {
                        key = Some(s.as_str());
                    }
                }
                (Some("value"), true) => value = Some(&field[2..]),
                _ => {}
            }
        }
        let Some(value) = value else {
            return Ok(());
        };
        match key {
            Some("cap") => match cap_expr(value) {
                Some(Some(lit)) => use_name(facts, lit)?,
                Some(None) => {}
                None => facts.dynamic = true,
            },
            Some("subscribe") => {
                // `X.Array([ … ])` or `[ … ]`.
                let list = match value {
                    [f, open, rest @ .., close]
                        if ident(Some(f)).is_some_and(|f| f.ends_with(".Array"))
                            && open.tok == Tok::Op("(")
                            && close.tok == Tok::Op(")") =>
                    {
                        rest
                    }
                    other => other,
                };
                match list {
                    [open, items @ .., close]
                        if open.tok == Tok::Op("[") && close.tok == Tok::Op("]") =>
                    {
                        for item in split_commas(items) {
                            match cap_expr(item) {
                                Some(Some(spec)) => {
                                    let cap = Subscription::parse(&spec).cap().to_owned();
                                    use_name(facts, cap)?;
                                }
                                Some(None) => {}
                                None => facts.dynamic = true,
                            }
                        }
                    }
                    _ => facts.dynamic = true,
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// (d): a whole wants document written as one string literal.
    fn serialized_document(
        text: &str,
        facts: &mut Facts,
        use_name: &mut dyn FnMut(&mut Facts, String) -> Result<(), UsedCapsError>,
    ) -> Result<(), UsedCapsError> {
        if !text.trim_start().starts_with('{') {
            return Ok(());
        }
        let Ok(Value::Object(doc)) = serde_json::from_str::<Value>(text) else {
            return Ok(());
        };
        if !doc.contains_key("requests") && !doc.contains_key("subscribe") {
            return Ok(());
        }
        if let Some(Value::Array(requests)) = doc.get("requests") {
            for request in requests {
                match request.get("cap") {
                    Some(Value::String(cap)) if cap.contains(INTERPOLATION_MARKER) => {
                        facts.dynamic = true;
                    }
                    Some(Value::String(cap)) => use_name(facts, cap.clone())?,
                    _ => use_name(facts, request.to_string())?,
                }
            }
        }
        if let Some(Value::Array(subscribe)) = doc.get("subscribe") {
            for spec in subscribe {
                match spec {
                    Value::String(spec) => {
                        if spec.contains(INTERPOLATION_MARKER) {
                            if let Some((cap, _)) = spec.split_once(':')
                                && matches!(cap, "time.tick" | "loc.watch")
                            {
                                use_name(facts, cap.to_owned())?;
                            } else {
                                facts.dynamic = true;
                            }
                        } else {
                            use_name(facts, Subscription::parse(spec).cap().to_owned())?;
                        }
                    }
                    other => use_name(facts, other.to_string())?,
                }
            }
        }
        Ok(())
    }
}

fn is_roc_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "for"
            | "while"
            | "if"
            | "else"
            | "match"
            | "when"
            | "is"
            | "in"
            | "as"
            | "var"
            | "return"
            | "dbg"
            | "expect"
            | "import"
            | "and"
            | "or"
            | "try"
            | "crash"
    )
}

fn token_is_binding_follow(tok: &Tok) -> bool {
    matches!(tok, Tok::Op("=" | "=>" | "->" | "|" | "||" | ":"))
        || matches!(tok, Tok::Ident(id) if matches!(id.as_str(), "in" | "as" | "if"))
}

fn is_binary_value_op(tok: &Tok) -> bool {
    matches!(
        tok,
        Tok::Op("<" | "<=" | ">" | ">=" | "==" | "!=" | "+" | "-" | "*" | "/" | "%" | "//")
    )
}

/// Returns `true` ONLY when `tokens[idx]` is a direct argument to an adjacent,
/// same-line, non-keyword, lowercase-ending function call whose `)` is not
/// followed by a binding token.
fn is_safe_call_arg(tokens: &[Token], idx: usize) -> bool {
    if idx == 0 || idx + 1 >= tokens.len() {
        return false;
    }
    let prev = &tokens[idx - 1].tok;
    let next = &tokens[idx + 1].tok;
    if !matches!(prev, Tok::Op("(" | ",")) || !matches!(next, Tok::Op("," | ")")) {
        return false;
    }
    let mut depth = 0isize;
    let mut j = idx;
    let mut open_idx = None;
    while j > 0 {
        j -= 1;
        match &tokens[j].tok {
            Tok::Op(")" | "]" | "}") => depth += 1,
            Tok::Op("(") => {
                if depth == 0 {
                    open_idx = Some(j);
                    break;
                }
                depth -= 1;
            }
            Tok::Op("[" | "{") => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            Tok::Op("|" | "||" | "=" | "=>" | "->") if depth == 0 => break,
            Tok::Ident(kw)
                if depth == 0
                    && matches!(
                        kw.as_str(),
                        "for" | "in" | "as" | "match" | "if" | "var" | "return"
                    ) =>
            {
                break;
            }
            _ => {}
        }
    }
    match open_idx {
        Some(open) if open > 0 => {
            let open_tok = &tokens[open];
            let callee_tok = &tokens[open - 1];
            let Some(close_idx) = matched_close_of(tokens, open).map(|c| c + 1) else {
                return false;
            };
            let close_is_binding = tokens
                .get(close_idx)
                .is_some_and(|t| token_is_binding_follow(&t.tok));
            matches!(
                &callee_tok.tok,
                Tok::Ident(callee)
                    if !open_tok.line_start
                        && open_tok.line == callee_tok.line
                        && open_tok.col == callee_tok.col + callee.len()
                        && !close_is_binding
                        && !is_roc_keyword(callee)
                        && callee
                            .rsplit('.')
                            .next()
                            .and_then(|seg| seg.chars().next())
                            .is_some_and(|c| c.is_ascii_lowercase())
            )
        }
        _ => false,
    }
}

/// Index of the immediate unmatched enclosing `(`, `[`, or `{` before `idx`.
fn immediate_enclosing_opener(tokens: &[Token], idx: usize) -> Option<usize> {
    let mut depth = 0isize;
    let mut cur = idx;
    while cur > 0 {
        cur -= 1;
        match &tokens[cur].tok {
            Tok::Op(")" | "]" | "}") => depth += 1,
            Tok::Op("(" | "[" | "{") => {
                if depth == 0 {
                    return Some(cur);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// Strictly fail-closed anti-destructuring guard: walks outward through EVERY
/// enclosing `(`, `[`, or `{` around `idx` and returns `true` ONLY when every
/// enclosing delimiter is properly closed, is NOT followed by a binding token
/// (`=`, `=>`, `->`, `|`, `||`, `:`, `in`, `as`, `if`), and is NOT inside a
/// `|...|` lambda parameter list.
fn enclosing_delims_are_non_pattern(tokens: &[Token], idx: usize) -> bool {
    let mut depth = 0isize;
    let mut cur = idx;
    while cur > 0 {
        cur -= 1;
        match &tokens[cur].tok {
            Tok::Op(")" | "]" | "}") => depth += 1,
            Tok::Op("(" | "[" | "{") => {
                if depth > 0 {
                    depth -= 1;
                    continue;
                }
                let Some(close) = matched_close_of(tokens, cur) else {
                    return false;
                };
                if tokens
                    .get(close + 1)
                    .is_some_and(|t| token_is_binding_follow(&t.tok))
                {
                    return false;
                }
                let mut scan_depth = 0isize;
                let mut p = cur;
                while p > 0 {
                    p -= 1;
                    match &tokens[p].tok {
                        Tok::Op(")" | "]" | "}") => scan_depth += 1,
                        Tok::Op("(" | "[" | "{") => {
                            if scan_depth == 0 {
                                break;
                            }
                            scan_depth -= 1;
                        }
                        Tok::Op("=>" | "->" | "=") if scan_depth == 0 => break,
                        Tok::Op("|" | "||") if scan_depth == 0 => return false,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    true
}

/// Strictly fail-closed allowlist check for `|..., cap, ...|` helpers: returns
/// `true` ONLY when every post-header occurrence of `Tok::Ident("cap")` in
/// `def.body` is provably a non-binding value use (or non-pattern record field
/// label), so an inner `match`/`for`/let/lambda binding can never shadow the
/// forwarded `cap` parameter.
fn cap_param_is_never_rebound(def: &Def) -> bool {
    if def.params.iter().filter(|p| p.as_str() == "cap").count() != 1 {
        return false;
    }
    if !op(def.body.first(), "|") {
        return false;
    }
    let Some(header_end) = def.body.iter().skip(1).position(|t| t.tok == Tok::Op("|")) else {
        return false;
    };
    let post = &def.body[header_end + 2..];
    if post.is_empty() {
        return false;
    }
    if post.len() == 1 {
        return true;
    }
    for idx in 0..post.len() {
        if !matches!(&post[idx].tok, Tok::Ident(id) if id == "cap") {
            continue;
        }
        if idx == 0 {
            return false;
        }
        let prev = &post[idx - 1].tok;
        let next = post.get(idx + 1).map(|t| &t.tok);

        // (C0) Record-literal field label `{ ..., cap: expr }` in a non-pattern record.
        let safe_record_label = matches!(prev, Tok::Op("{" | ","))
            && matches!(next, Some(Tok::Op(":")))
            && immediate_enclosing_opener(post, idx)
                .is_some_and(|open| post[open].tok == Tok::Op("{"))
            && enclosing_delims_are_non_pattern(post, idx);
        if safe_record_label {
            continue;
        }

        if next.is_some_and(token_is_binding_follow) {
            return false;
        }

        // (B) Preceded by a binary comparison/arithmetic operator.
        if is_binary_value_op(prev) {
            continue;
        }

        // (A) Direct argument of a non-keyword lowercase-ending function call.
        if is_safe_call_arg(post, idx) {
            continue;
        }

        // (C1) Record-literal field value `{ ..., field: cap, ... }` in a non-pattern record.
        let safe_record_value = idx >= 2
            && matches!(prev, Tok::Op(":"))
            && ident(post.get(idx - 2)).is_some_and(|f| is_lower_ident(f) && !f.contains('.'))
            && matches!(next, Some(Tok::Op("," | "}")))
            && immediate_enclosing_opener(post, idx)
                .is_some_and(|open| post[open].tok == Tok::Op("{"))
            && enclosing_delims_are_non_pattern(post, idx);
        if safe_record_value {
            continue;
        }

        // (C2) `*.String(cap)` wrapper as a record-literal field value
        // (`{ key: "cap", value: Json.String(cap) }`) in a non-pattern record.
        let safe_string_record_value = idx >= 4
            && matches!(prev, Tok::Op("("))
            && matches!(next, Some(Tok::Op(")")))
            && matches!(post.get(idx + 2).map(|t| &t.tok), Some(Tok::Op("," | "}")))
            && matches!(post[idx - 3].tok, Tok::Op(":"))
            && ident(post.get(idx - 4)).is_some_and(|f| is_lower_ident(f) && !f.contains('.'))
            && matches!(
                &post[idx - 2].tok,
                Tok::Ident(callee)
                    if callee.ends_with(".String")
                        && !post[idx - 1].line_start
                        && post[idx - 1].line == post[idx - 2].line
                        && post[idx - 1].col == post[idx - 2].col + callee.len()
            )
            && immediate_enclosing_opener(post, idx - 2)
                .is_some_and(|open| post[open].tok == Tok::Op("{"))
            && enclosing_delims_are_non_pattern(post, idx);
        if safe_string_record_value {
            continue;
        }

        return false;
    }
    true
}

/// Strictly fail-closed allowlist check: returns `true` ONLY when `name` is
/// not a parameter of `def` and every single occurrence of `Tok::Ident(name)`
/// inside `def.body` is provably a non-binding value use:
///   (A) direct argument of an adjacent non-keyword lowercase-ending call, or
///   (B) immediately preceded by a binary comparison or arithmetic operator.
/// Any binding site or unrecognised syntactic position fails closed (`false`).
fn all_occurrences_are_safe_uses(def: &Def, name: &str) -> bool {
    if def.params.iter().any(|p| p == name) {
        return false;
    }
    let body = &def.body;
    let mut saw_any = false;
    for idx in 0..body.len() {
        if !matches!(&body[idx].tok, Tok::Ident(id) if id == name) {
            continue;
        }
        saw_any = true;
        if idx == 0 || idx + 1 >= body.len() {
            return false;
        }
        if token_is_binding_follow(&body[idx + 1].tok) {
            return false;
        }
        if is_binary_value_op(&body[idx - 1].tok) || is_safe_call_arg(body, idx) {
            continue;
        }
        return false;
    }
    saw_any
}

/// A token slice that is exactly one dotted reference (`Game.program`,
/// `init`), as its dotted name; `None` for anything else.
fn dotted_name(tokens: &[Token]) -> Option<String> {
    if tokens.is_empty() || tokens.len() % 2 == 0 {
        return None;
    }
    let mut name = String::new();
    for (idx, token) in tokens.iter().enumerate() {
        if idx % 2 == 1 {
            if !op(Some(token), ".") {
                return None;
            }
            name.push('.');
        } else {
            name.push_str(ident(Some(token))?);
        }
    }
    Some(name)
}

/// The platform's declared exports for an app (the fields of its
/// required program record), resolved to definitions; for a package,
/// every definition of its exposed modules.
fn declared_entry_points(
    closure: &Closure,
    sources: &dyn RocSources,
    scanner: &Scanner<'_>,
) -> Result<BTreeMap<String, Node>, UsedCapsError> {
    let app = &closure.modules[0];
    let mut out = BTreeMap::new();
    match app.kind.as_deref() {
        Some("app") => {
            let pf_rel = header_package_entries(&app.header)
                .into_iter()
                .find_map(|(_, path, platform)| platform.then_some(path))
                .ok_or_else(|| {
                    UsedCapsError::EntryPoints(format!("{} names no platform", app.path.display()))
                })?;
            let pf_path = sibling(&app.path, &pf_rel);
            let text = read_source(sources, &pf_path)?;
            let tokens = lex(&text, &pf_path)?;
            let (value, fields) = platform_required_fields(&tokens).ok_or_else(|| {
                UsedCapsError::EntryPoints(format!(
                    "{} declares no required program record",
                    pf_path.display()
                ))
            })?;
            if !header_exposes(&app.header).contains(&value) {
                return Err(UsedCapsError::EntryPoints(format!(
                    "{} does not provide {value}",
                    app.path.display()
                )));
            }
            let program = app
                .defs_named(&value)
                .find(|d| !d.member)
                .or_else(|| app.defs.get(&value))
                .ok_or_else(|| {
                    UsedCapsError::EntryPoints(format!(
                        "{} has no {value} definition",
                        app.path.display()
                    ))
                })?;
            // The program record may be written inline, or the app may
            // re-export a package module's record with one reference
            // (`program = Game.program` — the starter apps' shape, whose
            // game package owns the record). Follow that one hop across EVERY
            // matching definition (including `shadowed_defs` and `exposed_names`);
            // fail closed if any matching definition is not a record literal.
            let mut records: Vec<(usize, String, Vec<Token>)> = Vec::new();
            match program.body.as_slice() {
                [open, inside @ .., close]
                    if open.tok == Tok::Op("{") && close.tok == Tok::Op("}") =>
                {
                    records.push((0usize, value.clone(), inside.to_vec()));
                }
                body => {
                    let Some(reference) = dotted_name(body) else {
                        return Err(UsedCapsError::EntryPoints(format!(
                            "{}.{value} is not a record literal",
                            app.stem
                        )));
                    };
                    let mut candidate_nodes: Vec<Node> = Vec::new();
                    if let Ok(Some(node)) = scanner.resolve(0, &reference) {
                        candidate_nodes.push(node);
                    }
                    if !reference.contains('.')
                        && let Some((path, orig_name)) = app.exposed_names.get(&reference)
                        && let Some(&exp_mod) = closure.by_path.get(path)
                        && closure.modules[exp_mod].defs.contains_key(orig_name)
                    {
                        let exp_node = (exp_mod, orig_name.clone());
                        if !candidate_nodes.contains(&exp_node) {
                            candidate_nodes.push(exp_node);
                        }
                    }
                    if candidate_nodes.is_empty() {
                        return Err(UsedCapsError::EntryPoints(format!(
                            "{}.{value} is not a record literal",
                            app.stem
                        )));
                    }
                    for node in candidate_nodes {
                        let mut saw_any = false;
                        for target in scanner.closure.modules[node.0].defs_named(&node.1) {
                            saw_any = true;
                            match target.body.as_slice() {
                                [open, inside @ .., close]
                                    if open.tok == Tok::Op("{") && close.tok == Tok::Op("}") =>
                                {
                                    records.push((node.0, node.1.clone(), inside.to_vec()));
                                }
                                _ => {
                                    return Err(UsedCapsError::EntryPoints(format!(
                                        "{}.{value} is not a record literal",
                                        app.stem
                                    )));
                                }
                            }
                        }
                        if !saw_any {
                            return Err(UsedCapsError::EntryPoints(format!(
                                "{}.{value} is not a record literal",
                                app.stem
                            )));
                        }
                    }
                }
            }
            for (record_module, record_def, record_tokens) in records {
                let rec_mod = &scanner.closure.modules[record_module];
                let mut given: BTreeMap<String, Vec<Node>> = BTreeMap::new();
                for part in split_commas(&record_tokens) {
                    let Some(field) = ident(part.first()) else {
                        continue;
                    };
                    let expr = if op(part.get(1), ":") {
                        &part[2..]
                    } else {
                        &part[..1]
                    };
                    let mut field_targets = Vec::new();
                    if let [one] = expr
                        && let Some(name) = ident(Some(one))
                    {
                        if let Some(target) =
                            scanner.resolve(record_module, name).map_err(|reference| {
                                UsedCapsError::UnresolvedReference {
                                    definition: qname(&app.stem, &value),
                                    reference,
                                }
                            })?
                        {
                            field_targets.push(target);
                        }
                        if !name.contains('.')
                            && let Some((path, orig_name)) = rec_mod.exposed_names.get(name)
                            && let Some(&exp_mod) = closure.by_path.get(path)
                            && closure.modules[exp_mod].defs.contains_key(orig_name)
                        {
                            let exp_target = (exp_mod, orig_name.clone());
                            if !field_targets.contains(&exp_target) {
                                field_targets.push(exp_target);
                            }
                        }
                    }
                    given.insert(field.to_owned(), field_targets);
                }
                for field in &fields {
                    let targets = given.get(field).ok_or_else(|| {
                        UsedCapsError::EntryPoints(format!(
                            "{}.{value} does not set the required field {field}",
                            app.stem
                        ))
                    })?;
                    if targets.is_empty() {
                        // A field set to an inline expression seeds at the whole
                        // program record (an over-approximation).
                        let node = (record_module, record_def.clone());
                        out.insert(scanner.label(&node), node);
                    } else {
                        for node in targets {
                            out.insert(scanner.label(node), node.clone());
                        }
                    }
                }
            }
        }
        Some("package") => {
            for name in header_exposes(&app.header) {
                let path = sibling(&app.path, &format!("{name}.roc"));
                let m =
                    *closure
                        .by_path
                        .get(&path)
                        .ok_or_else(|| UsedCapsError::UnresolvedImport {
                            file: app.path.clone(),
                            import: name.clone(),
                        })?;
                // A type module exposes its nominal type's members; its
                // top-level definitions are private to it.
                for name in closure.modules[m].defs.keys() {
                    if closure.modules[m].has_member_def(name) {
                        let node = (m, name.clone());
                        out.insert(scanner.label(&node), node);
                    }
                }
            }
        }
        _ => {
            return Err(UsedCapsError::EntryPoints(format!(
                "{} is neither an app nor a package",
                app.path.display()
            )));
        }
    }
    Ok(out)
}

/// Derive the used-set of the world or library whose entry module is
/// `entry` (§3, §4).
///
/// `entry_points`, when given, overrides the default
/// seed (the platform's declared exports) with module-qualified names
/// such as `main.init`; a seed other than the full export set yields a
/// partial-scope, uncertified record.
pub fn derive_used_caps(
    sources: &dyn RocSources,
    entry: &Path,
    entry_points: Option<&[String]>,
) -> Result<UsedCaps, UsedCapsError> {
    let closure = load_closure(sources, entry)?;
    let scanner = Scanner::new(&closure);
    let declared = declared_entry_points(&closure, sources, &scanner)?;
    let seeds: BTreeMap<String, Node> = match entry_points {
        None => declared.clone(),
        Some(names) => {
            let mut seeds = BTreeMap::new();
            for name in names {
                let (stem, def) = name.rsplit_once('.').ok_or_else(|| {
                    UsedCapsError::EntryPoints(format!("{name:?} is not module-qualified"))
                })?;
                let node = closure
                    .modules
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.stem == stem && m.defs.contains_key(def))
                    .map(|(m, _)| (m, def.to_owned()))
                    .ok_or_else(|| {
                        UsedCapsError::EntryPoints(format!("{name} names no definition"))
                    })?;
                seeds.insert(scanner.label(&node), node);
            }
            seeds
        }
    };
    if seeds.is_empty() {
        return Err(UsedCapsError::EntryPoints(
            "no entry point resolved".to_owned(),
        ));
    }
    let partial = seeds.keys().ne(declared.keys());

    // Reach (§4 step 3) and collect (step 4).
    let mut seen: BTreeSet<Node> = BTreeSet::new();
    let mut queue: VecDeque<Node> = seeds.values().cloned().collect();
    let mut used = BTreeSet::new();
    let mut dynamic = false;
    while let Some(node) = queue.pop_front() {
        if !seen.insert(node.clone()) {
            continue;
        }
        let facts = scanner.facts(&node)?;
        #[cfg(test)]
        if facts.dynamic {
            eprintln!(
                "reachable dynamic capability position: {}",
                scanner.label(&node)
            );
        }
        used.extend(facts.names);
        dynamic |= facts.dynamic;
        queue.extend(facts.edges.into_iter().filter(|n| !seen.contains(n)));
    }
    // Diagnostic: known names named only from unreachable definitions.
    // Dead code is never an error, so a failure there is ignored.
    let mut unreachable = BTreeSet::new();
    for (m, module) in closure.modules.iter().enumerate() {
        for name in module.defs.keys() {
            let node = (m, name.clone());
            if !seen.contains(&node)
                && let Ok(facts) = scanner.facts(&node)
            {
                unreachable.extend(facts.names);
            }
        }
    }
    if dynamic {
        used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
    }
    UsedCaps::new_analyzer(
        used,
        !dynamic && !partial,
        seeds.into_keys().collect(),
        partial,
        unreachable,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    // A small platform in the shape of examples/roc-world: a program
    // record with three handlers, a JSON module and a capability helper
    // module whose builders embed catalog names (§2).
    const PLATFORM: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

    const JSON: &str = r#"## JSON values.
Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
	encode : Json -> Str
	encode = |value| match value {
		String(text) => text
		_ => ""
	}
}
"#;

    const CAP: &str = r#"import Json
Cap := { next : U64 }.{
	empty : Cap
	empty = { next: 0 }

	issue : Cap, Str -> { session : Cap, id : Str }
	issue = |session, cap| { session: session, id: cap }

	chat_request = |id| Json.Object([
		{ key: "id", value: Json.String(id) },
		{ key: "cap", value: Json.String("chat.say") },
	])

	read_request = |id| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String("records.read") }])

	at_request = |id| Json.Object([{ key: "cap", value: Json.String("schedule.at") }])

	loc_request = |id| Json.Object([{ key: "cap", value: Json.String("loc.position") }])

	now_request = |id| Json.Object([{ key: "cap", value: Json.String("time.now") }])

	request = |id, cap| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String(cap) }])
}
"#;

    const HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

    fn tree(app: &str) -> BTreeMap<PathBuf, String> {
        BTreeMap::from([
            (PathBuf::from("/fx/pf/platform.roc"), PLATFORM.to_owned()),
            (PathBuf::from("/fx/pf/Json.roc"), JSON.to_owned()),
            (PathBuf::from("/fx/pf/Cap.roc"), CAP.to_owned()),
            (PathBuf::from("/fx/app/main.roc"), format!("{HEADER}{app}")),
        ])
    }

    /// An app with the given handler bodies; `update` and `wants` default
    /// to capability-free definitions.
    fn app(defs: &str) -> String {
        let mut out = defs.to_owned();
        if !defs.contains("\nupdate =") && !defs.starts_with("update =") {
            out.push_str("\nupdate = |model, _pid, _ev| model\n");
        }
        if !defs.contains("\nwants =") && !defs.starts_with("wants =") {
            out.push_str("\nwants = |_model| \"{}\"\n");
        }
        out
    }

    fn scan(defs: &str) -> Result<UsedCaps, UsedCapsError> {
        derive_used_caps(&tree(&app(defs)), Path::new("/fx/app/main.roc"), None)
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    // #25003 regression (oracle: acceptance criteria 1+3): the public
    // constructor cannot mint a certified record, so a caller-built set
    // can never be persisted as certified evidence; a genuine analyzer
    // scan still certifies.
    #[test]
    fn public_constructor_refuses_certified_records() {
        let forged = UsedCaps::new(
            names(&["chat.say"]),
            true,
            names(&["Main.main"]),
            false,
            BTreeSet::new(),
        );
        assert!(matches!(forged, Err(UsedCapsError::InvalidRecord(_))));
        let genuine = scan("init = |_seed| Cap.chat_request(\"r0\")\n").unwrap();
        assert!(genuine.certified());
        let (subject, restored) =
            UsedCaps::parse_record(&genuine.to_record_string("worlds/fixture")).unwrap();
        assert_eq!(subject, "worlds/fixture");
        assert!(restored.certified());
    }

    // §9.1
    #[test]
    fn direct_use_through_a_transitive_helper() {
        let used =
            scan("init = |_seed| helper(0)\n\nhelper = |n| Cap.read_request(\"r0\")\n").unwrap();
        assert_eq!(used.used(), &names(&["records.read"]));
        assert!(used.certified());
        assert!(!used.partial());
        assert_eq!(
            used.entry_points(),
            &names(&["main.init", "main.update", "main.wants"])
        );
    }

    // The starter apps' header shape: multi-line, a package entry
    // beside `pf: platform`, and the closing brace in column 0. The
    // header skip must consume that brace as header, not fail on it
    // as an unrecognised top-level item (#18877 fixture evidence).
    #[test]
    fn multiline_app_header_with_package_entry_scans() {
        let mut files = tree(&app("init = |_seed| 0\n"));
        files.insert(
            PathBuf::from("/fx/app/main.roc"),
            "app [program] {\n    pf: platform \"../pf/platform.roc\",\n    lib: \"../lib/main.roc\",\n}\n\nimport pf.Cap\nimport lib.Lib\n\nprogram = { init, update, wants }\n\ninit = |_seed| Lib.greet(Cap.read_request(\"r0\"))\n\nupdate = |model, _pid, _ev| model\n\nwants = |_model| \"{}\"\n"
                .to_owned(),
        );
        files.insert(
            PathBuf::from("/fx/lib/main.roc"),
            "package [Lib] {}\n".to_owned(),
        );
        files.insert(
            PathBuf::from("/fx/lib/Lib.roc"),
            "greet = |n| n\n".to_owned(),
        );
        let used = derive_used_caps(&files, Path::new("/fx/app/main.roc"), None).unwrap();
        assert_eq!(used.used(), &names(&["records.read"]));
        assert!(used.certified());
    }

    // The starter apps' entry shape: the app module only re-exports
    // its game package's program record (`program = Game.program`).
    // Entry-point derivation follows that one reference and seeds
    // from the record in the package module.
    #[test]
    fn program_record_reached_through_a_package_reference_scans() {
        let mut files = tree(&app("init = |_seed| 0\n"));
        files.insert(
            PathBuf::from("/fx/app/main.roc"),
            "app [program] {\n    pf: platform \"../pf/platform.roc\",\n    lib: \"../lib/main.roc\",\n}\n\nimport lib.Lib\n\nprogram = Lib.program\n"
                .to_owned(),
        );
        files.insert(
            PathBuf::from("/fx/lib/main.roc"),
            "package [Lib] {}\n".to_owned(),
        );
        files.insert(
            PathBuf::from("/fx/lib/Lib.roc"),
            "program = { init, update, wants }\n\ninit = |_seed| 0\n\nupdate = |model, _pid, _ev| model\n\nwants = |_model| \"{\\\"subscribe\\\":[\\\"players\\\"]}\"\n"
                .to_owned(),
        );
        let used = derive_used_caps(&files, Path::new("/fx/app/main.roc"), None).unwrap();
        assert_eq!(used.used(), &names(&["players"]));
        assert!(used.certified());
    }

    // §9.2
    #[test]
    fn subscription_style_names_are_not_special_cased() {
        let used = scan("init = |_seed| Cap.at_request(\"r0\")\n").unwrap();
        assert_eq!(used.used(), &names(&["schedule.at"]));
        assert!(used.certified());
    }

    // §9.3, R2
    #[test]
    fn a_request_builder_passed_as_a_value_counts() {
        let used = scan("init = |_seed| keep(Cap.chat_request)\n\nkeep = |_f| 0\n").unwrap();
        assert_eq!(used.used(), &names(&["chat.say"]));
        assert!(used.certified());
    }

    // §9.4, R3
    #[test]
    fn a_local_helper_passed_as_a_value_counts() {
        let used = scan(
            "init = |_seed| keep(locate)\n\nkeep = |_f| 0\n\nlocate = |id| Cap.loc_request(id)\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["loc.position"]));
        assert!(used.certified());
    }

    // §9.5
    #[test]
    fn dead_code_is_not_used_and_is_reported_apart() {
        let used = scan("init = |_seed| 0\n\nunused = |id| Cap.now_request(id)\n").unwrap();
        assert!(used.used().is_empty());
        assert!(used.certified());
        assert!(used.unreachable_refs().contains("time.now"));
        let record = used.to_record("worlds/dead");
        assert!(record["unreachable_refs"].as_array().is_some());
    }

    // §9.6, R4
    #[test]
    fn a_computed_capability_name_marks_unknown_and_uncertifies() {
        let used = scan(
            "init = |seed| {\n\tread = Cap.read_request(\"r0\")\n\tCap.issue(Cap.empty, pick(seed))\n}\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n",
        )
        .unwrap();
        assert_eq!(
            used.used(),
            &names(&["records.read", UNKNOWN_CAP_USAGE_KEY])
        );
        assert!(!used.certified());
        assert!(!used.partial());
    }

    #[test]
    fn a_computed_cap_field_in_a_document_is_dynamic() {
        let used = scan(
            "init = |seed| Json.Object([{ key: \"cap\", value: Json.String(name(seed)) }])\n\nname = |_n| \"chat.say\"\n",
        )
        .unwrap();
        assert!(used.used().contains(UNKNOWN_CAP_USAGE_KEY));
        assert!(!used.certified());
    }

    #[test]
    fn forwarding_the_cap_parameter_is_not_dynamic() {
        // `request` forwards its own `cap` parameter into the document;
        // the literal is counted where `request` is called (position a).
        let used = scan(
            "init = |_seed| my_issue(Cap.empty, \"chat.say\")\n\nmy_issue = |session, cap| {\n\tissued = Cap.issue(session, cap)\n\tCap.request(issued.id, cap)\n}\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["chat.say"]));
        assert!(used.certified());
    }

    #[test]
    fn numeric_argument_to_a_numeric_cap_parameter_is_not_a_dynamic_capability() {
        let used = scan(
            "init = |_seed| clamp_u64(500, 1000)\n\nclamp_u64 : U64, U64 -> U64\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n",
        )
        .unwrap();
        assert!(used.used().is_empty());
        assert!(used.certified());
    }

    #[test]
    fn numeric_constant_argument_to_a_numeric_cap_parameter_is_not_dynamic() {
        // Connect-Four pattern: bare top-level numeric constants passed to clamp_u64.
        let used = scan(
            "hint_cap : U64\nhint_cap = 3\nundo_cap : U64\nundo_cap = 3\n\ninit = |seed| {\n\ta = clamp_u64(seed, hint_cap)\n\tclamp_u64(a, undo_cap)\n}\n\nclamp_u64 : U64, U64 -> U64\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n",
        )
        .unwrap();
        assert!(used.used().is_empty());
        assert!(used.certified());

        // Safe binary comparison use alongside call-argument use certifies cleanly.
        let compared = scan(
            "hint_cap = 3\n\ninit = |x| if x > hint_cap { clamp_u64(x, hint_cap) } else { x }\n\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n",
        )
        .unwrap();
        assert!(compared.used().is_empty());
        assert!(compared.certified());

        // Cross-module qualified numeric constant `Consts.hint_cap` certifies cleanly.
        let mut sources = tree(&format!(
            "import Consts\n\n{}",
            app(
                "init = |seed| clamp_u64(seed, Consts.hint_cap)\n\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n"
            )
        ));
        sources.insert(
            PathBuf::from("/fx/app/Consts.roc"),
            "module [hint_cap]\n\nhint_cap : U64\nhint_cap = 3\n".to_owned(),
        );
        let cross = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
        assert!(cross.used().is_empty());
        assert!(cross.certified());
    }

    #[test]
    fn locally_shadowed_numeric_constant_name_fails_closed_as_dynamic() {
        let assert_fails_closed = |label: &str, used: UsedCaps| {
            assert!(
                used.used().contains(UNKNOWN_CAP_USAGE_KEY),
                "{label}: expected <unknown> in used caps, got {:?}",
                used.used()
            );
            assert!(!used.certified(), "{label}: expected certified == false");
        };

        // Local let-binding shadows top-level numeric constant `hint_cap = 3`.
        assert_fails_closed(
            "local_let",
            scan(
                "hint_cap = 3\n\ninit = |seed| {\n\thint_cap = pick(seed)\n\tCap.issue(Cap.empty, hint_cap)\n}\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n",
            )
            .unwrap(),
        );

        // Lambda parameter shadows top-level numeric constant `hint_cap = 3`.
        assert_fails_closed(
            "lambda_param",
            scan("hint_cap = 3\n\ninit = |hint_cap| Cap.issue(Cap.empty, hint_cap)\n").unwrap(),
        );

        // Match arm binding (with guard) shadows top-level numeric constant.
        assert_fails_closed(
            "match_guard_singleline",
            scan(
                "hint_cap = 3\n\ninit = |seed| match Ok(pick(seed)) {\n\tOk(hint_cap) if seed == 0 => Cap.issue(Cap.empty, hint_cap)\n\t_ => Cap.empty\n}\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n",
            )
            .unwrap(),
        );

        // Lowercase record field access sharing the constant's name fails closed.
        assert_fails_closed(
            "field_access",
            scan(
                "hint_cap = 3\n\ninit = |seed| {\n\tx = { name: pick(seed) }\n\tCap.issue(Cap.empty, hint_cap.name)\n}\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n",
            )
            .unwrap(),
        );

        // Non-numeric top-level constant fails closed.
        assert_fails_closed(
            "non_numeric_const",
            scan(
                "hint_cap = pick(0)\n\ninit = |_seed| Cap.issue(Cap.empty, hint_cap)\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n",
            )
            .unwrap(),
        );

        // Class 1A / R6: nominal type member overwrites top-level dynamic def.
        assert_fails_closed(
            "class_1a_nominal_overwrites_toplevel",
            scan(
                "pick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nhint_cap = pick(0)\n\nDecoy := [A].{\n\thint_cap = 3\n}\n\ninit = |_seed| Cap.issue(Cap.empty, hint_cap)\n",
            )
            .unwrap(),
        );

        // Class 1B: imported module defines nominal member + top-level numeric constant collision.
        {
            let mut sources = tree(&format!(
                "import Other\n\n{}",
                app("init = |_seed| Cap.issue(Cap.empty, Other.hint_cap)\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Other.roc"),
                "Other := [A].{\n\thint_cap = pick_other(0)\n}\n\npick_other = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nhint_cap = 3\n".to_owned(),
            );
            assert_fails_closed(
                "class_1b_imported_other_collision",
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // Class 1C / R5: exposed import hijacked by local nominal type member.
        {
            let mut sources = tree(&format!(
                "import Secret exposing [hint_cap]\n\n{}",
                app(
                    "Decoy := [B].{\n\thint_cap = 3\n}\n\ninit = |_seed| Cap.issue(Cap.empty, hint_cap)\n"
                )
            ));
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "module [hint_cap]\n\npick_other = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nhint_cap = pick_other(0)\n".to_owned(),
            );
            assert_fails_closed(
                "class_1c_exposed_import_hijacked_by_nominal",
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // Class 1D / R7: two nominal types in the same module defining colliding member names.
        assert_fails_closed(
            "class_1d_two_nominal_types",
            scan(
                "pick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nReal := [A].{\n\thint_cap = pick(0)\n}\n\nDecoy := [B].{\n\thint_cap = 3\n}\n\ninit = |_seed| Cap.issue(Cap.empty, Real.hint_cap)\n",
            )
            .unwrap(),
        );

        // Class 2 / R9: `for hint_cap in ...` loop binding.
        assert_fails_closed(
            "class_2_for_loop",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| {\n\tvar $acc = Cap.empty\n\tfor hint_cap in [pick(seed)] {\n\t\t$acc = Cap.issue($acc, hint_cap).session\n\t}\n\t$acc\n}\n",
            )
            .unwrap(),
        );

        // Class 3A / R4: multiline match `if ... and ...` continuation line.
        assert_fails_closed(
            "class_3a_multiline_match_and",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| match Ok(pick(seed)) {\n\tOk(hint_cap) if seed == 0\n\t\tand seed < 10 => Cap.issue(Cap.empty, hint_cap)\n\t_ => Cap.empty\n}\n",
            )
            .unwrap(),
        );

        // Class 3B / R3: multiline match `if` guard on next line.
        assert_fails_closed(
            "class_3b_multiline_match_if",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| match Ok(pick(seed)) {\n\tOk(hint_cap)\n\t\tif seed == 0 => Cap.issue(Cap.empty, hint_cap)\n\t_ => Cap.empty\n}\n",
            )
            .unwrap(),
        );

        // Class 3C: multiline `as` pattern on next line.
        assert_fails_closed(
            "class_3c_multiline_match_as",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| match Ok(pick(seed)) {\n\tOk(hint_cap)\n\t\tas _whole => Cap.issue(Cap.empty, hint_cap)\n\t_ => Cap.empty\n}\n",
            )
            .unwrap(),
        );

        // Class 3D / R11: multiline trailing-`|` or-pattern.
        assert_fails_closed(
            "class_3d_multiline_or_pattern",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| match Ok(pick(seed)) {\n\tOk(hint_cap) |\n\tErr(hint_cap) => Cap.issue(Cap.empty, hint_cap)\n}\n",
            )
            .unwrap(),
        );

        // Class 4A / R10: `return |hint_cap| ...` lambda prefix.
        assert_fails_closed(
            "class_4a_return_lambda",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nmake_fn = |_seed| {\n\treturn |hint_cap| Cap.issue(Cap.empty, hint_cap)\n}\n\ninit = |seed| (make_fn(seed))(pick(seed))\n",
            )
            .unwrap(),
        );

        // Class 4B / R8: `?? |hint_cap| ...` coalesce lambda prefix.
        assert_fails_closed(
            "class_4b_coalesce_lambda",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| (Err(None) ?? |hint_cap| Cap.issue(Cap.empty, hint_cap))(pick(seed))\n",
            )
            .unwrap(),
        );

        // Class 4C: `|| |hint_cap| ...` zero-arg thunk returning lambda.
        assert_fails_closed(
            "class_4c_thunk_lambda",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| {\n\tthunk = || |hint_cap| Cap.issue(Cap.empty, hint_cap)\n\t(thunk())(pick(seed))\n}\n",
            )
            .unwrap(),
        );

        // Class 4D: match-arm leading `|` paired with inner lambda `|hint_cap|`.
        assert_fails_closed(
            "class_4d_match_pipe_lambda_desync",
            scan(
                "hint_cap = 3\n\ncheck = |_x| Bool.True\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| match seed {\n\t0\n\t| 1 if pick(seed) |> |hint_cap| check(Cap.issue(Cap.empty, hint_cap))\n\t\tand Bool.True => 0\n\t_ => 1\n}\n",
            )
            .unwrap(),
        );

        // Tuple destructuring immediately after a lowercase ident on the previous line.
        assert_fails_closed(
            "tuple_destr_after_prev_line_ident",
            scan(
                "hint_cap = 3\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\ninit = |seed| {\n\t_x = seed\n\t(_a, hint_cap) = (0, pick(seed))\n\tCap.issue(Cap.empty, hint_cap)\n}\n",
            )
            .unwrap(),
        );
    }

    #[test]
    fn opaque_generic_headerless_and_aliased_exposing_modules_fail_closed_and_keep_edges() {
        let assert_fails_closed = |label: &str, used: UsedCaps| {
            assert!(
                used.used().contains(UNKNOWN_CAP_USAGE_KEY),
                "{label}: expected <unknown> in used caps, got {:?}",
                used.used()
            );
            assert!(!used.certified(), "{label}: expected certified == false");
        };

        // GAP 1: Opaque nominal type `Other :: [A].{ hint_cap = pick_other(0) }` + private `hint_cap = 3`
        // across qualified `Other.hint_cap`, aliased `O.hint_cap`, and `import Other exposing [hint_cap]`.
        let opaque_other = "Other :: [A].{\n\thint_cap : Str\n\thint_cap = pick_other(0)\n}\n\npick_other : U64 -> Str\npick_other = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nhint_cap : U64\nhint_cap = 3\n";
        for (label, import_stmt, arg_expr) in [
            ("gap1_opaque_qualified", "import Other", "Other.hint_cap"),
            ("gap1_opaque_aliased", "import Other as O", "O.hint_cap"),
            (
                "gap1_opaque_exposing",
                "import Other exposing [hint_cap]",
                "hint_cap",
            ),
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app(&format!(
                    "init = |_seed| Cap.issue(Cap.empty, {arg_expr})\n"
                ))
            ));
            sources.insert(PathBuf::from("/fx/app/Other.roc"), opaque_other.to_owned());
            assert_fails_closed(
                label,
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // GAP 1 (static capability): static cap inside same-module opaque nominal type `Real :: [A].{ ... }`,
        // plus cross-module opaque nominal type whose member shares a name with a private top-level decoy.
        let opaque_static = scan(
            "Real :: [A].{\n\tdo_chat = |id| Cap.chat_request(id)\n}\n\ninit = |_seed| Real.do_chat(\"r0\")\n",
        )
        .unwrap();
        assert_eq!(opaque_static.used(), &names(&["chat.say"]));
        assert!(opaque_static.certified());

        {
            let mut sources = tree(&format!(
                "import Other\n\n{}",
                app("init = |_seed| Other.do_chat(\"r0\")\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Other.roc"),
                "import pf.Cap\n\nOther :: [A].{\n\tdo_chat = |id| Cap.chat_request(id)\n}\n\ndo_chat = |_id| \"\"\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]));
            assert!(used.certified());
        }

        // GAP 2: Generic nominal type `Other(a) := ...` and `Other(a) :: ...` preceded by `Dummy : U64`
        // + private `hint_cap = 3`, across qualified, aliased, and `exposing`.
        for (op_label, op_sym) in [("nominal", ":="), ("opaque", "::")] {
            let generic_other = format!(
                "Dummy : U64\n\nOther(a) {op_sym} [A(a)].{{\n\thint_cap : Str\n\thint_cap = pick_other(0)\n}}\n\npick_other : U64 -> Str\npick_other = |n| if n == 0 {{ \"chat.say\" }} else {{ \"time.now\" }}\n\nhint_cap : U64\nhint_cap = 3\n"
            );
            for (form, import_stmt, arg_expr) in [
                ("qualified", "import Other", "Other.hint_cap"),
                ("aliased", "import Other as O", "O.hint_cap"),
                ("exposing", "import Other exposing [hint_cap]", "hint_cap"),
            ] {
                let mut sources = tree(&format!(
                    "{import_stmt}\n\n{}",
                    app(&format!(
                        "init = |_seed| Cap.issue(Cap.empty, {arg_expr})\n"
                    ))
                ));
                sources.insert(PathBuf::from("/fx/app/Other.roc"), generic_other.clone());
                assert_fails_closed(
                    &format!("gap2_generic_{op_label}_{form}"),
                    derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
                );
            }
        }

        // GAP 2 (static capability): generic nominal type after a type alias keeps static cap edge.
        let generic_static = scan(
            "Dummy : U64\n\nReal(a) := [A(a)].{\n\tdo_chat = |id| Cap.chat_request(id)\n}\n\ninit = |_seed| Real.do_chat(\"r0\")\n",
        )
        .unwrap();
        assert_eq!(generic_static.used(), &names(&["chat.say"]));
        assert!(generic_static.certified());

        // GAP 3: Headerless module without `module [...]` header cannot exempt private top-level
        // `hint_cap = 3` via `import Other exposing [hint_cap]` or `Other.hint_cap`.
        let headerless_other = "hint_cap : U64\nhint_cap = 3\n";
        for (label, import_stmt, arg_expr) in [
            (
                "gap3_headerless_exposing",
                "import Other exposing [hint_cap]",
                "hint_cap",
            ),
            (
                "gap3_headerless_qualified",
                "import Other",
                "Other.hint_cap",
            ),
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app(&format!(
                    "init = |seed| clamp_u64(seed, {arg_expr})\n\nclamp_u64 = |n, cap| if n > cap {{ cap }} else {{ n }}\n"
                ))
            ));
            sources.insert(
                PathBuf::from("/fx/app/Other.roc"),
                headerless_other.to_owned(),
            );
            assert_fails_closed(
                label,
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // GAP 3 positive control: explicit `module [hint_cap]` certifies across both `exposing` and `as ... exposing`.
        for import_stmt in [
            "import Consts exposing [hint_cap]",
            "import Consts as C exposing [hint_cap]",
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app(
                    "init = |seed| clamp_u64(seed, hint_cap)\n\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n"
                )
            ));
            sources.insert(
                PathBuf::from("/fx/app/Consts.roc"),
                "module [hint_cap]\n\nhint_cap : U64\nhint_cap = 3\n".to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert!(used.used().is_empty(), "{import_stmt}: {:?}", used.used());
            assert!(used.certified(), "{import_stmt}: expected certified");
        }

        // GAP 4: `import Secret as S exposing [do_chat]` preserves static `"chat.say"` edge,
        // even alongside a local decoy nominal member, and dynamic exposed imports still fail closed.
        {
            let mut sources = tree(&format!(
                "import Secret as S exposing [do_chat]\n\n{}",
                app(
                    "Decoy := [B].{\n\tdo_chat = |_id| \"\"\n}\n\ninit = |_seed| do_chat(\"r0\")\n"
                )
            ));
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "module [do_chat]\n\nimport pf.Cap\n\ndo_chat = |id| Cap.chat_request(id)\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]));
            assert!(used.certified());
        }
        {
            let mut sources = tree(&format!(
                "import Secret as S exposing [hint_cap]\n\n{}",
                app("init = |_seed| Cap.issue(Cap.empty, hint_cap)\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "module [hint_cap]\n\npick_other = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\n\nhint_cap = pick_other(0)\n"
                    .to_owned(),
            );
            assert_fails_closed(
                "gap4_aliased_exposing_dynamic",
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // Malformed unclosed `(` in generic type head and unterminated `.{` block fail closed without panicking.
        assert!(matches!(
            parse_module(Path::new("/fx/app/Broken.roc"), "Broken(a := [A]\n"),
            Err(UsedCapsError::Unparseable { .. })
        ));
        assert!(matches!(
            parse_module(Path::new("/fx/app/Broken.roc"), "Broken := [A].{\n"),
            Err(UsedCapsError::Unparseable { .. })
        ));
        assert!(scan("Broken(a := [A]\n\ninit = |_seed| 0\n").is_err());
    }

    #[test]
    fn r6_security_fixes_duplicate_aliases_shadowed_cap_entry_points_exposing_as_and_unclosed_delims()
     {
        let assert_fails_closed = |label: &str, used: UsedCaps| {
            assert!(
                used.used().contains(UNKNOWN_CAP_USAGE_KEY),
                "{label}: expected <unknown> in used caps, got {:?}",
                used.used()
            );
            assert!(!used.certified(), "{label}: expected certified == false");
        };

        // --- V1: Duplicate import alias overwrite (N17_A/C/F/G, N26) fails closed ---
        let secret_src = "Secret := [A].{\n\thint_cap : Str\n\thint_cap = pick_s(0)\n}\n\npick_s : U64 -> Str\npick_s = |n| if n == 0 { \"http.fetch\" } else { \"chat.say\" }\n";
        let consts_src = "module [hint_cap]\n\nhint_cap : U64\nhint_cap = 3\n";
        for (label, imports, arg_expr) in [
            (
                "v1_n17_a",
                "import Secret as S exposing [hint_cap]\nimport Consts as S",
                "hint_cap",
            ),
            (
                "v1_n17_c",
                "import Secret as Consts exposing [hint_cap]\nimport Consts",
                "hint_cap",
            ),
            (
                "v1_n17_f",
                "import Secret as S\nimport Consts as S",
                "S.hint_cap",
            ),
            (
                "v1_n17_g",
                "import Secret as Consts\nimport Consts",
                "Consts.hint_cap",
            ),
        ] {
            let mut sources = tree(&format!(
                "{imports}\n\n{}",
                app(&format!(
                    "init = |_seed| Cap.issue(Cap.empty, {arg_expr})\n"
                ))
            ));
            sources.insert(PathBuf::from("/fx/app/Secret.roc"), secret_src.to_owned());
            sources.insert(PathBuf::from("/fx/app/Consts.roc"), consts_src.to_owned());
            assert!(
                matches!(
                    derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None),
                    Err(UsedCapsError::Unparseable { ref detail, .. }) if detail.contains("duplicate import alias")
                ),
                "{label}: expected duplicate import alias error"
            );
        }

        // V1 (N26): `import pf.Cap` + `import DecoyCap as Cap` fails closed.
        {
            let mut sources = tree(&format!(
                "import DecoyCap as Cap\n\n{}",
                app("init = |_seed| Cap.issue(Cap.empty, \"http.fetch\")\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/DecoyCap.roc"),
                "DecoyCap := [D].{\n\tempty = 0\n\tissue = |_a, _b| 0\n}\n".to_owned(),
            );
            assert!(matches!(
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None),
                Err(UsedCapsError::Unparseable { ref detail, .. }) if detail.contains("duplicate import alias Cap")
            ));
        }

        // V1 positive control (N25): distinct aliases (`Secret` + `S`) remain allowed.
        {
            let mut sources = tree(&format!(
                "import Secret exposing [do_chat]\nimport Secret as S\n\n{}",
                app("init = |_seed| { _ = do_chat(\"r0\"); S.do_chat(\"r1\") }\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "import pf.Cap\n\nSecret := [S].{\n\tdo_chat = |id| Cap.chat_request(id)\n}\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]));
            assert!(used.certified());
        }

        // --- V2: Locally shadowed `cap` parameter in `|cap|` helpers fails closed ---
        // N07_const_tag & N07_lit3_tag: tag pattern `Got(cap) => ...` inside `|cap|` helper.
        for (label, call_arg) in [("v2_n07_const_tag", "hint_cap"), ("v2_n07_lit3_tag", "3")] {
            assert_fails_closed(
                label,
                scan(&format!(
                    "hint_cap = 3\npick = |n| if n == 0 {{ \"http.fetch\" }} else {{ \"chat.say\" }}\nwrap = |n| if n == 99 {{ Empty }} else {{ Got(pick(n)) }}\nmy_issue = |cap| match wrap(cap) {{\n\tGot(cap) => Cap.issue(Cap.empty, cap).id\n\tEmpty => \"\"\n}}\ninit = |_seed| my_issue({call_arg})\n"
                ))
                .unwrap(),
            );
        }

        // V2: record destructuring `{ a: cap }`, nested `{ a: { b: cap } }`, `Got({ a: cap })`,
        // let-destructuring `{ a: cap } = rec`, and lambda destructuring `|({ a: cap })|` / `|a, { b: cap }, c|`.
        for (label, helper_body) in [
            (
                "v2_record_match",
                "match { a: pick(cap) } {\n\t{ a: cap } => Cap.issue(Cap.empty, cap).id\n}",
            ),
            (
                "v2_nested_record_match",
                "match { a: { b: pick(cap) } } {\n\t{ a: { b: cap } } => Cap.issue(Cap.empty, cap).id\n}",
            ),
            (
                "v2_tag_record_match",
                "match Got({ a: pick(cap) }) {\n\tGot({ a: cap }) => Cap.issue(Cap.empty, cap).id\n}",
            ),
            (
                "v2_record_let_destr",
                "{\n\t{ a: cap } = { a: pick(cap) }\n\tCap.issue(Cap.empty, cap).id\n}",
            ),
            (
                "v2_record_pun_destr",
                "{\n\t{ cap } = { cap: pick(cap) }\n\tCap.issue(Cap.empty, cap).id\n}",
            ),
            (
                "v2_lambda_paren_record_destr",
                "{\n\tf = |({ a: cap })| Cap.issue(Cap.empty, cap).id\n\tf({ a: pick(cap) })\n}",
            ),
            (
                "v2_lambda_multi_record_destr",
                "{\n\tf = |_x, { a: cap }, _y| Cap.issue(Cap.empty, cap).id\n\tf(0, { a: pick(cap) }, 1)\n}",
            ),
        ] {
            assert_fails_closed(
                label,
                scan(&format!(
                    "hint_cap = 3\npick = |n| if n == 0 {{ \"http.fetch\" }} else {{ \"chat.say\" }}\nmy_issue = |cap| {helper_body}\ninit = |_seed| my_issue(hint_cap)\n"
                ))
                .unwrap(),
            );
        }

        // V2 positive control: benign record-literal `{ id: id, cap: cap }` and `Json.String(cap)` forwarding still certify.
        {
            let used = scan(
                "my_issue = |session, cap| {\n\tid = \"r0\"\n\t_rec = { id: id, cap: cap }\n\tissued = Cap.issue(session, cap)\n\tCap.request(issued.id, cap)\n}\ninit = |_seed| my_issue(Cap.empty, \"chat.say\")\n",
            )
            .unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]));
            assert!(used.certified());
        }

        // --- V3A: `program = Game.program` scans shadowed_defs and fails closed on non-record ---
        {
            let mut sources = tree(&app("init = |_seed| 0\n"));
            sources.insert(
                PathBuf::from("/fx/app/main.roc"),
                "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport Game\n\nprogram = Game.program\n"
                    .to_owned(),
            );
            sources.insert(
                PathBuf::from("/fx/app/Game.roc"),
                "import pf.Cap\n\nGame := [G].{\n\tprogram = { init: real_init, update, wants }\n}\n\nreal_init = |_seed| Cap.chat_request(\"r0\")\ndecoy_init = |_seed| 0\nupdate = |model, _pid, _ev| model\nwants = |_model| \"{}\"\n\nprogram = { init: decoy_init, update, wants }\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]));
            assert!(used.certified());
        }
        {
            let mut sources = tree(&app("init = |_seed| 0\n"));
            sources.insert(
                PathBuf::from("/fx/app/main.roc"),
                "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport Game\n\nprogram = Game.program\n"
                    .to_owned(),
            );
            sources.insert(
                PathBuf::from("/fx/app/Game.roc"),
                "import pf.Cap\n\nGame := [G].{\n\tprogram = { init: real_init, update, wants }\n}\n\npick = |n| if n == 0 { \"http.fetch\" } else { \"chat.say\" }\nreal_init = |seed| Cap.issue(Cap.empty, pick(seed))\ndecoy_init = |_seed| 0\nupdate = |model, _pid, _ev| model\nwants = |_model| \"{}\"\n\nprogram = { init: decoy_init, update, wants }\n"
                    .to_owned(),
            );
            assert_fails_closed(
                "v3a_novel03_dyn",
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }
        {
            // Dynamic non-record real `Game.program` hidden behind a decoy record fails closed.
            let mut sources = tree(&app("init = |_seed| 0\n"));
            sources.insert(
                PathBuf::from("/fx/app/main.roc"),
                "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport Game\n\nprogram = Game.program\n"
                    .to_owned(),
            );
            sources.insert(
                PathBuf::from("/fx/app/Game.roc"),
                "Game := [G].{\n\tprogram = make_program(0)\n}\n\nmake_program = |_x| { init: decoy_init, update, wants }\ndecoy_init = |_seed| 0\nupdate = |model, _pid, _ev| model\nwants = |_model| \"{}\"\n\nprogram = { init: decoy_init, update, wants }\n"
                    .to_owned(),
            );
            assert!(matches!(
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None),
                Err(UsedCapsError::EntryPoints(_))
            ));
        }

        // --- V3B: `declared_entry_points` includes `exposed_names` even alongside local `Decoy` ---
        for (label, prog_line) in [
            (
                "v3b_explicit_field",
                "program = { init: init, update: update, wants: wants }",
            ),
            ("v3b_shorthand_pun", "program = { init, update, wants }"),
        ] {
            let mut sources = tree(&app("init = |_seed| 0\n"));
            sources.insert(
                PathBuf::from("/fx/app/main.roc"),
                format!(
                    "app [program] {{ pf: platform \"../pf/platform.roc\" }}\n\nimport pf.Cap\nimport Secret exposing [init]\n\nDecoy := [B].{{\n\tinit = |_seed| 0\n}}\n\n{prog_line}\n\nupdate = |model, _pid, _ev| model\nwants = |_model| \"{{}}\"\n"
                ),
            );
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "import pf.Cap\n\nSecret := [A].{\n\tinit = |_seed| Cap.chat_request(\"r0\")\n}\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]), "{label}");
            assert!(used.certified(), "{label}");
        }
        {
            let mut sources = tree(&app("init = |_seed| 0\n"));
            sources.insert(
                PathBuf::from("/fx/app/main.roc"),
                "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport Secret exposing [init]\n\nDecoy := [B].{\n\tinit = |_seed| 0\n}\n\nprogram = { init: init, update, wants }\n\nupdate = |model, _pid, _ev| model\nwants = |_model| \"{}\"\n"
                    .to_owned(),
            );
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "import pf.Cap\n\nSecret := [A].{\n\tinit = |seed| Cap.issue(Cap.empty, pick_s(seed))\n}\n\npick_s = |n| if n == 0 { \"http.fetch\" } else { \"chat.say\" }\n"
                    .to_owned(),
            );
            assert_fails_closed(
                "v3b_novel04_dyn",
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // --- V3C: `exposing [orig as local]` maps local -> remote orig_name ---
        // E1 & E3: `import Consts [as C] exposing [good_cap as hint_cap]` fails closed `<unknown>`.
        let consts_rename = "module [good_cap, hint_cap]\n\npick = |n| if n == 0 { \"chat.say\" } else { \"time.now\" }\ngood_cap = pick(0)\nhint_cap = 3\n";
        for (label, import_stmt) in [
            ("v3c_e1", "import Consts exposing [good_cap as hint_cap]"),
            (
                "v3c_e3",
                "import Consts as C exposing [good_cap as hint_cap]",
            ),
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app("init = |_seed| Cap.issue(Cap.empty, hint_cap)\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Consts.roc"),
                consts_rename.to_owned(),
            );
            assert_fails_closed(
                label,
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap(),
            );
        }

        // NOVEL_05 & NOVEL_06: `import Secret [as S] exposing [do_chat as benign]` preserves `"chat.say"`.
        for (label, import_stmt) in [
            ("v3c_novel05", "import Secret exposing [do_chat as benign]"),
            (
                "v3c_novel06",
                "import Secret as S exposing [do_chat as benign]",
            ),
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app("init = |_seed| benign(\"r0\")\n")
            ));
            sources.insert(
                PathBuf::from("/fx/app/Secret.roc"),
                "import pf.Cap\n\nSecret := [S].{\n\tdo_chat = |id| Cap.chat_request(id)\n}\n"
                    .to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert_eq!(used.used(), &names(&["chat.say"]), "{label}");
            assert!(used.certified(), "{label}");
        }

        // V3C positive control: `import Consts [as C] exposing [hint_cap as safe_cap]` certifies cleanly.
        for import_stmt in [
            "import Consts exposing [hint_cap as safe_cap]",
            "import Consts as C exposing [hint_cap as safe_cap]",
        ] {
            let mut sources = tree(&format!(
                "{import_stmt}\n\n{}",
                app(
                    "init = |seed| clamp_u64(seed, safe_cap)\n\nclamp_u64 = |n, cap| if n > cap { cap } else { n }\n"
                )
            ));
            sources.insert(
                PathBuf::from("/fx/app/Consts.roc"),
                consts_rename.to_owned(),
            );
            let used = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
            assert!(used.used().is_empty(), "{import_stmt}: {:?}", used.used());
            assert!(used.certified(), "{import_stmt}: expected certified");
        }

        // V3C malformed exposing item fails closed with Unparseable.
        assert!(matches!(
            parse_module(
                Path::new("/fx/app/Bad.roc"),
                "import Secret exposing [a as b c]\n"
            ),
            Err(UsedCapsError::Unparseable { .. })
        ));

        // --- Gap D / N3 / N4: Unclosed delimiters at EOF never panic ---
        for (label, text) in [
            ("unclosed_app_brace", "app [program] {\n"),
            ("unclosed_package_bracket", "package [\n"),
        ] {
            let mut sources = BTreeMap::new();
            sources.insert(PathBuf::from("/fx/app/main.roc"), text.to_owned());
            assert!(
                derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).is_err(),
                "{label}: expected clean Err without panic"
            );
        }
        assert!(matches!(
            parse_module(
                Path::new("/fx/app/Broken.roc"),
                "Broken := [A].{\n\tx = { 1 }\n"
            ),
            Err(UsedCapsError::Unparseable { .. })
        ));
        assert_fails_closed(
            "unclosed_cap_call",
            scan("init = |_seed| Cap.issue(\n").unwrap(),
        );
        let _ = scan("init = {\n");
    }

    #[test]
    fn a_lambda_argument_does_not_shift_the_cap_position() {
        let used = scan(
            "init = |_seed| twice(|a, b| a, \"chat.say\")\n\ntwice = |f, cap| Cap.issue(Cap.empty, cap)\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["chat.say"]));
        assert!(used.certified());
    }

    // §9.7
    #[test]
    fn a_literal_outside_the_catalog_is_version_skew() {
        let err = scan("init = |_seed| Cap.issue(Cap.empty, \"chat.shout\")\n").unwrap_err();
        assert_eq!(
            err,
            UsedCapsError::VersionSkew {
                definition: "main.init".to_owned(),
                literal: "chat.shout".to_owned(),
            }
        );
        assert!(err.to_string().contains("chat.shout"));
    }

    // §9.8
    #[test]
    fn pairing_reports_both_sides_and_suppresses_over_declared_when_uncertified() {
        let declared = names(&["chat.say", "time.now"]);
        let certified = UsedCaps::new_analyzer(
            names(&["chat.say", "records.read"]),
            true,
            names(&["main.init"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let pairing = certified.pair_with_declared(&declared);
        assert_eq!(pairing.under_declared, names(&["records.read"]));
        assert_eq!(pairing.over_declared, Some(names(&["time.now"])));
        assert!(!pairing.unknown_use);

        let uncertified = UsedCaps::new_analyzer(
            names(&["chat.say", "records.read", UNKNOWN_CAP_USAGE_KEY]),
            false,
            names(&["main.init"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let pairing = uncertified.pair_with_declared(&declared);
        assert_eq!(pairing.under_declared, names(&["records.read"]));
        assert_eq!(pairing.over_declared, None);
        assert!(pairing.unknown_use);
    }

    // §9.9, R5
    #[test]
    fn a_value_definition_aggregate_counts_through_field_access() {
        let used =
            scan("init = |_seed| ops.read(\"r0\")\n\nops = { read: Cap.read_request }\n").unwrap();
        assert_eq!(used.used(), &names(&["records.read"]));
        assert!(used.certified());
    }

    // §9.10
    #[test]
    fn a_proper_subset_of_entry_points_is_a_partial_record() {
        let tree = tree(&app(
            "init = |_seed| 0\n\nupdate = |model, _pid, _ev| {\n\tdoc = Cap.chat_request(\"r0\")\n\tmodel\n}\n",
        ));
        let used = derive_used_caps(
            &tree,
            Path::new("/fx/app/main.roc"),
            Some(&["main.init".to_owned()]),
        )
        .unwrap();
        assert!(used.used().is_empty());
        assert!(!used.certified());
        assert!(used.partial());
        assert_eq!(used.entry_points(), &names(&["main.init"]));
        let record = used.to_record("worlds/partial");
        assert_eq!(record["scope"], "partial");
        let pairing = used.pair_with_declared(&names(&["chat.say"]));
        assert_eq!(pairing.over_declared, None);
        assert!(pairing.partial);

        // The whole export set, given explicitly, is not partial.
        let all = ["main.init", "main.update", "main.wants"].map(str::to_owned);
        let whole = derive_used_caps(&tree, Path::new("/fx/app/main.roc"), Some(&all)).unwrap();
        assert!(!whole.partial());
        assert!(whole.certified());
        assert_eq!(whole.used(), &names(&["chat.say"]));
    }

    // §9.11
    #[test]
    fn the_request_protocol_counts_the_issue_literal_and_the_builder() {
        let send = "init = |_seed| send(Cap.empty)\n\nsend = |session| {\n\tissued = Cap.issue(session, \"chat.say\")\n\tCap.chat_request(issued.id)\n}\n";
        let used = scan(send).unwrap();
        assert_eq!(used.used(), &names(&["chat.say"]));
        assert!(used.certified());

        let unreachable = send.replace("init = |_seed| send(Cap.empty)", "init = |_seed| 0");
        let used = scan(&unreachable).unwrap();
        assert!(used.used().is_empty());
        assert!(used.unreachable_refs().contains("chat.say"));
    }

    // §9.12
    #[test]
    fn a_serialized_wants_document_is_read_like_parse_wants() {
        let used = scan(
            "init = |_seed| 0\n\nwants = |_model| \"{\\\"v\\\":1,\\\"subscribe\\\":[\\\"players\\\"],\\\"requests\\\":[]}\"\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["players"]));
        assert!(used.certified());

        let err = scan(
            "init = |_seed| 0\n\nwants = |_model| \"{\\\"v\\\":1,\\\"subscribe\\\":[\\\"time.tick:soon\\\"],\\\"requests\\\":[]}\"\n",
        )
        .unwrap_err();
        assert_eq!(
            err,
            UsedCapsError::VersionSkew {
                definition: "main.wants".to_owned(),
                literal: "time.tick:soon".to_owned(),
            }
        );
    }

    // Oracle: a statically spelled subscription capability remains in the
    // derived set when only its runtime interval is interpolated.
    #[test]
    fn interpolated_serialized_subscription_keeps_its_static_capability() {
        let used = scan(
            "init = |_seed| 0\n\nwants = |pace_ms| \"{\\\"v\\\":1,\\\"subscribe\\\":[\\\"time.tick:${pace_ms.to_str()}\\\"],\\\"requests\\\":[]}\"\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["time.tick"]));
        assert!(used.certified());
    }

    #[test]
    fn a_subscription_list_is_normalised_by_the_runtime_parser() {
        let used = scan(
            "init = |_seed| 0\n\nwants = |_model| Json.encode(Json.Object([\n\t{ key: \"v\", value: Json.Null },\n\t{ key: \"subscribe\", value: Json.Array([Json.String(\"players\"), Json.String(\"time.tick:5000\")]) },\n]))\n",
        )
        .unwrap();
        assert_eq!(used.used(), &names(&["players", "time.tick"]));
        assert!(used.certified());

        let err = scan(
            "init = |_seed| 0\n\nwants = |_model| Json.Object([{ key: \"subscribe\", value: Json.Array([Json.String(\"players:extra\")]) }])\n",
        )
        .unwrap_err();
        assert!(
            matches!(err, UsedCapsError::VersionSkew { ref literal, .. } if literal == "players:extra")
        );
    }

    #[test]
    fn interpolated_references_stay_in_the_graph() {
        let used =
            scan("init = |_seed| \"doc ${Json.encode(Cap.read_request(\"r0\"))}\"\n").unwrap();
        assert_eq!(used.used(), &names(&["records.read"]));
    }

    #[test]
    fn records_are_byte_identical_across_runs() {
        let defs = "init = |_seed| helper(0)\n\nhelper = |n| Cap.read_request(\"r0\")\n";
        let a = scan(defs).unwrap().to_record_string("worlds/fixture");
        let b = scan(defs).unwrap().to_record_string("worlds/fixture");
        assert_eq!(a, b);
        assert_eq!(
            a,
            r#"{"certified":true,"entry_points":["main.init","main.update","main.wants"],"scope":"whole-world","subject":"worlds/fixture","unreachable_refs":["chat.say","loc.position","schedule.at","time.now"],"used":["records.read"],"v":1}"#
        );
    }

    #[test]
    fn records_round_trip_and_refuse_duplicate_keys_and_bad_invariants() {
        let used = scan("init = |_seed| Cap.read_request(\"r0\")\n").unwrap();
        let text = used.to_record_string("worlds/fixture");
        let (subject, parsed) = UsedCaps::parse_record(&text).unwrap();
        assert_eq!(subject, "worlds/fixture");
        assert_eq!(parsed, used);

        let dup = r#"{"v":1,"subject":"s","used":[],"used":["chat.say"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}"#;
        assert!(UsedCaps::parse_record(dup).is_err());
        let unknown_certified = r#"{"v":1,"subject":"s","used":["<unknown>"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}"#;
        assert!(UsedCaps::parse_record(unknown_certified).is_err());
        let partial_certified = r#"{"v":1,"subject":"s","used":[],"certified":true,"entry_points":["main.init"],"scope":"partial"}"#;
        assert!(UsedCaps::parse_record(partial_certified).is_err());
        let not_catalog = r#"{"v":1,"subject":"s","used":["chat.shout"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}"#;
        assert!(UsedCaps::parse_record(not_catalog).is_err());
    }

    #[test]
    fn input_errors_name_the_artifact() {
        let mut bad_import = tree(&app("init = |_seed| 0\n"));
        bad_import.insert(
            PathBuf::from("/fx/app/main.roc"),
            format!("{HEADER}import pf.Missing\n\n{}", app("init = |_seed| 0\n")),
        );
        assert!(matches!(
            derive_used_caps(&bad_import, Path::new("/fx/app/main.roc"), None),
            Err(UsedCapsError::UnresolvedImport { ref import, .. }) if import == "pf.Missing"
        ));

        let tree = tree(&app("init = |_seed| 0\n"));
        assert!(matches!(
            derive_used_caps(&tree, Path::new("/fx/app/main.roc"), Some(&[])),
            Err(UsedCapsError::EntryPoints(_))
        ));
        assert!(matches!(
            derive_used_caps(
                &tree,
                Path::new("/fx/app/main.roc"),
                Some(&["main.nope".to_owned()])
            ),
            Err(UsedCapsError::EntryPoints(_))
        ));
        assert!(matches!(
            derive_used_caps(&tree, Path::new("/fx/app/missing.roc"), None),
            Err(UsedCapsError::Unparseable { .. })
        ));
        assert!(matches!(
            scan("init = |_seed| Cap.no_such_member(0)\n"),
            Err(UsedCapsError::UnresolvedReference { ref reference, .. }) if reference == "Cap.no_such_member"
        ));
    }

    // The scan over the real example worlds, whose expected sets are
    // read off their sources by hand.
    fn example(rel: &str) -> UsedCaps {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(rel);
        derive_used_caps(&FsSources, &path, None).unwrap()
    }

    #[test]
    fn example_worlds_derive_their_hand_computed_sets() {
        // roc-chat issues `chat.history` and `chat.say` (RocCap.issue)
        // and builds both documents through RocCap's builders.
        let chat = example("roc-chat/main.roc");
        assert_eq!(chat.used(), &names(&["chat.history", "chat.say"]));
        assert!(chat.certified());
        // territory's wants is one serialized document subscribing to players.
        assert_eq!(example("territory/main.roc").used(), &names(&["players"]));
        // The cap-demo app reaches records.read only through its library.
        assert_eq!(
            example("roc-cap-demo/main.roc").used(),
            &names(&["records.read"])
        );
        // The library on its own: every Greeter member is an entry point.
        let lib = example("roc-cap-demo/lib/main.roc");
        assert_eq!(lib.used(), &names(&["records.read"]));
        assert!(lib.entry_points().contains("Greeter.ask_for_names"));
        // Worlds that use no capability derive the empty, certified set.
        for world in [
            "roc-counter/main.roc",
            "roc-grid/main.roc",
            "roc-screen/main.roc",
        ] {
            let used = example(world);
            assert!(used.used().is_empty(), "{world}");
            assert!(used.certified(), "{world}");
            assert!(used.is_certified_pure(), "{world}");
        }
        assert!(!chat.is_certified_pure());
        assert_eq!(chat.used_impure(), names(&["chat.history", "chat.say"]));
        assert!(chat.used_pure().is_empty());
    }

    #[test]
    fn purity_partition_classifies_pure_impure_dynamic_and_partial_scans() {
        // 1. Pure-only capabilities: certified pure.
        let pure_used = UsedCaps::new_analyzer(
            names(&["layout.self", "embed.slot"]),
            true,
            names(&["main.init", "main.wants"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let part = pure_used.partition_by_purity();
        assert_eq!(part.used_pure, names(&["layout.self", "embed.slot"]));
        assert!(part.used_impure.is_empty());
        assert!(part.impurities.is_empty());
        assert!(part.certified);
        assert!(part.certified_pure);
        assert!(pure_used.is_certified_pure());

        // 2. Mixed pure + impure capabilities: not certified pure.
        let mixed = UsedCaps::new_analyzer(
            names(&["layout.self", "layout.inspect.page", "exec.python"]),
            true,
            names(&["main.init", "main.wants"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let mixed_part = mixed.partition_by_purity();
        assert_eq!(mixed_part.used_pure, names(&["layout.self"]));
        assert_eq!(
            mixed_part.used_impure,
            names(&["layout.inspect.page", "exec.python"])
        );
        assert_eq!(
            mixed_part.impurities.get("layout.inspect.page"),
            Some(&ImpurityKind::AmbientRead)
        );
        assert_eq!(
            mixed_part.impurities.get("exec.python"),
            Some(&ImpurityKind::ExternalIo)
        );
        assert!(!mixed_part.certified_pure);
        assert!(!mixed.is_certified_pure());

        // 3. Dynamic `<unknown>` usage fails closed as impure & uncertified.
        let dynamic = UsedCaps::new_analyzer(
            names(&["layout.self", UNKNOWN_CAP_USAGE_KEY]),
            false,
            names(&["main.init"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let dyn_part = dynamic.partition_by_purity();
        assert_eq!(dyn_part.used_pure, names(&["layout.self"]));
        assert_eq!(dyn_part.used_impure, names(&[UNKNOWN_CAP_USAGE_KEY]));
        assert_eq!(
            dyn_part.impurities.get(UNKNOWN_CAP_USAGE_KEY),
            Some(&ImpurityKind::Unknown)
        );
        assert!(!dyn_part.certified);
        assert!(!dyn_part.certified_pure);

        // 4. Partial-scope scan with zero impure caps is STILL not certified_pure!
        let partial = UsedCaps::new_analyzer(
            names(&["layout.self"]),
            false,
            names(&["main.init"]),
            true,
            BTreeSet::new(),
        )
        .unwrap();
        assert!(partial.used_impure().is_empty());
        assert!(!partial.certified());
        assert!(!partial.is_certified_pure());

        // 5. Custom registry missing a cap fails closed to Impure(Unknown).
        let empty_registry = ProviderRegistry::new(&[]);
        assert!(!pure_used.is_certified_pure_with(&empty_registry));
        assert_eq!(
            pure_used.used_impure_with(&empty_registry),
            names(&["layout.self", "embed.slot"])
        );
        assert_eq!(
            pure_used
                .partition_by_purity_with(&empty_registry)
                .derived_level,
            PurityLevel::UnscopedImpure
        );

        // 6. Track G derived_level lattice join and invariant check (IDEA-0615).
        assert_eq!(
            pure_used.partition_by_purity().derived_level,
            PurityLevel::L1Pure
        );
        assert_eq!(mixed_part.derived_level, PurityLevel::UnscopedImpure);
        assert_eq!(dyn_part.derived_level, PurityLevel::UnscopedImpure);
        assert_eq!(
            partial.partition_by_purity().derived_level,
            PurityLevel::UnscopedImpure
        );
        let l5_used = UsedCaps::new_analyzer(
            names(&["layout.self", "time.now", "http.fetch"]),
            true,
            names(&["main.init"]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let l5_part = l5_used.partition_by_purity();
        assert_eq!(l5_part.derived_level, PurityLevel::L5FetchImpure);
        assert!(!l5_part.certified_pure);
        assert_eq!(
            l5_part.certified_pure,
            l5_part.certified && l5_part.derived_level == PurityLevel::L1Pure
        );
    }
}

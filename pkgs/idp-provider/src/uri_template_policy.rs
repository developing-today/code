//! URI Template expansion-level and reserved-operator policy
//! (issue #25047). Oracle: RFC 6570 — operators and their
//! expansion levels (§2.2, §3.2), and the encoding rule that
//! decides whether a value is safe to expand into a URI: under
//! simple, path, label, query and form-style expansion the
//! reserved set (`:/?#[]@!$&'()*+,;=` plus `%`) is percent-encoded,
//! while under reserved (`{+var}`) and fragment (`{#var}`)
//! expansion those characters pass through *unescaped*
//! (RFC 6570 §3.2.2–§3.2.3). A reserved expansion of an
//! untrusted value therefore lets the value smuggle `/`, `?`,
//! `#` and friends into the finished URI — it can grow extra
//! path segments, start a query, or start a fragment the
//! template author never wrote.
//!
//! The policy this module enforces, per the issue:
//!
//! - Untrusted path parameters are expanded with simple
//!   (`{var}`) or path (`{/var}`) expansion only — never
//!   reserved (`{+var}`) or fragment (`{#var}`) expansion.
//! - Every template declares, explicitly, the RFC 6570 level
//!   (1–4) it relies on; an audit fails a template whose
//!   declared level is missing or differs from the level its
//!   expressions actually require.
//!
//! Level assignment follows RFC 6570 §2.2: level 1 is a single
//! variable in simple expansion; level 2 adds the reserved and
//! fragment operators; level 3 adds multiple variables per
//! expression and the label, path-segment, path-style and
//! query operators; level 4 adds the explode (`*`) and prefix
//! (`:n`) value modifiers, for any operator.
//!
//! The module is deliberately dependency-free: it parses,
//! classifies, expands (string values) and audits templates so
//! the contract can be tested in the crate's normal test path.

/// A URI Template operator (RFC 6570 §2.2, §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// No operator character: `{var}`.
    Simple,
    /// `+`: `{+var}` — reserved expansion, passes reserved
    /// characters through unescaped.
    Reserved,
    /// `#`: `{#var}` — fragment expansion, same unescaped
    /// character set as reserved expansion, prefixed by `#`.
    Fragment,
    /// `.`: `{.var}` — label expansion.
    Label,
    /// `/`: `{/var}` — path-segment expansion.
    Path,
    /// `;`: `{;var}` — path-style (matrix) parameter expansion.
    PathStyle,
    /// `?`: `{?var}` — query expansion, first parameter.
    Query,
    /// `&`: `{&var}` — query expansion, continuation.
    QueryContinuation,
}

impl Operator {
    /// The operator character, or `None` for simple expansion.
    pub fn marker(self) -> Option<char> {
        match self {
            Operator::Simple => None,
            Operator::Reserved => Some('+'),
            Operator::Fragment => Some('#'),
            Operator::Label => Some('.'),
            Operator::Path => Some('/'),
            Operator::PathStyle => Some(';'),
            Operator::Query => Some('?'),
            Operator::QueryContinuation => Some('&'),
        }
    }

    /// True when this operator passes reserved characters in a
    /// value through unescaped (RFC 6570 §3.2.2–§3.2.3): only
    /// reserved and fragment expansion do.
    pub fn allows_reserved_chars(self) -> bool {
        matches!(self, Operator::Reserved | Operator::Fragment)
    }

    /// The lowest RFC 6570 level at which this operator, used
    /// with a single unmodified variable, appears.
    fn base_level(self) -> u8 {
        match self {
            Operator::Simple => 1,
            Operator::Reserved | Operator::Fragment => 2,
            _ => 3,
        }
    }
}

/// One variable specification inside an expression
/// (RFC 6570 §2.3): a name with an optional explode (`*`) or
/// prefix (`:n`) modifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarSpec {
    pub name: String,
    pub explode: bool,
    pub prefix: Option<u32>,
}

/// One `{...}` expression: an operator plus its variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expression {
    pub operator: Operator,
    pub vars: Vec<VarSpec>,
}

impl Expression {
    /// The RFC 6570 level this single expression requires:
    /// the operator's base level, raised to 3 when more than
    /// one variable is named (level-3 feature for the level-1/2
    /// operators), and to 4 when any variable carries an
    /// explode or prefix modifier.
    pub fn required_level(&self) -> u8 {
        let mut level = self.operator.base_level();
        if self.vars.len() > 1 && level < 3 {
            level = 3;
        }
        if self.vars.iter().any(|v| v.explode || v.prefix.is_some()) {
            level = 4;
        }
        level
    }
}

/// A piece of a parsed template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Literal(String),
    Expression(Expression),
}

/// Why a template could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// A `{` with no closing `}`.
    UnclosedExpression,
    /// A `}` with no opening `{`.
    StrayCloseBrace,
    /// `{}` or an operator with no variable.
    EmptyExpression,
    /// A character that may not appear in a variable name or
    /// modifier (RFC 6570 §2.3: `varchar` / `pct-encoded`).
    InvalidChar(char),
    /// A prefix modifier that is not 1–4 digits, or is zero.
    InvalidPrefix(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::UnclosedExpression => write!(f, "unclosed expression"),
            ParseError::StrayCloseBrace => write!(f, "stray close brace"),
            ParseError::EmptyExpression => write!(f, "empty expression"),
            ParseError::InvalidChar(c) => write!(f, "invalid character {c:?} in expression"),
            ParseError::InvalidPrefix(s) => write!(f, "invalid prefix modifier :{s}"),
        }
    }
}
impl std::error::Error for ParseError {}

fn is_varchar(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '%'
}

fn parse_varspec(text: &str) -> Result<VarSpec, ParseError> {
    if text.is_empty() {
        return Err(ParseError::EmptyExpression);
    }
    let (name_part, explode, prefix) = if let Some(stripped) = text.strip_suffix('*') {
        (stripped, true, None)
    } else if let Some(idx) = text.find(':') {
        let digits = &text[idx + 1..];
        if digits.is_empty()
            || digits.len() > 4
            || !digits.chars().all(|c| c.is_ascii_digit())
            || digits.parse::<u32>().map(|n| n == 0).unwrap_or(true)
        {
            return Err(ParseError::InvalidPrefix(digits.to_string()));
        }
        (&text[..idx], false, Some(digits.parse::<u32>().unwrap()))
    } else {
        (text, false, None)
    };
    // A varname is dot-separated varchar runs (RFC 6570 §2.3).
    if name_part.is_empty()
        || name_part.starts_with('.')
        || name_part.ends_with('.')
        || name_part.chars().any(|c| !is_varchar(c) && c != '.')
    {
        let bad = name_part
            .chars()
            .find(|c| !is_varchar(*c) && *c != '.')
            .unwrap_or('\0');
        return Err(ParseError::InvalidChar(bad));
    }
    Ok(VarSpec {
        name: name_part.to_string(),
        explode,
        prefix,
    })
}

fn parse_expression(inner: &str) -> Result<Expression, ParseError> {
    if inner.is_empty() {
        return Err(ParseError::EmptyExpression);
    }
    let mut chars = inner.chars();
    let first = chars.next().unwrap();
    let (operator, rest) = match first {
        '+' => (Operator::Reserved, chars.as_str()),
        '#' => (Operator::Fragment, chars.as_str()),
        '.' => (Operator::Label, chars.as_str()),
        '/' => (Operator::Path, chars.as_str()),
        ';' => (Operator::PathStyle, chars.as_str()),
        '?' => (Operator::Query, chars.as_str()),
        '&' => (Operator::QueryContinuation, chars.as_str()),
        // RFC 6570 §2.2 reserves `=`, `,`, `!`, `@`, `|` for
        // future operators; they are not valid varname starts.
        '=' | ',' | '!' | '@' | '|' => return Err(ParseError::InvalidChar(first)),
        _ => (Operator::Simple, inner),
    };
    if rest.is_empty() {
        return Err(ParseError::EmptyExpression);
    }
    let mut vars = Vec::new();
    for part in rest.split(',') {
        vars.push(parse_varspec(part)?);
    }
    Ok(Expression { operator, vars })
}

/// Parse a URI Template into literal and expression segments.
pub fn parse_template(template: &str) -> Result<Vec<Segment>, ParseError> {
    let mut segments = Vec::new();
    let mut literal = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let mut inner = String::new();
                let mut closed = false;
                for c2 in chars.by_ref() {
                    if c2 == '}' {
                        closed = true;
                        break;
                    }
                    inner.push(c2);
                }
                if !closed {
                    return Err(ParseError::UnclosedExpression);
                }
                if !literal.is_empty() {
                    segments.push(Segment::Literal(std::mem::take(&mut literal)));
                }
                segments.push(Segment::Expression(parse_expression(&inner)?));
            }
            '}' => return Err(ParseError::StrayCloseBrace),
            _ => literal.push(c),
        }
    }
    if !literal.is_empty() {
        segments.push(Segment::Literal(literal));
    }
    Ok(segments)
}

/// The RFC 6570 level a whole template relies on: the maximum
/// over its expressions, or 0 for a template with no
/// expressions at all.
pub fn required_level(template: &str) -> Result<u8, ParseError> {
    let mut level = 0u8;
    for segment in parse_template(template)? {
        if let Segment::Expression(expr) = segment {
            level = level.max(expr.required_level());
        }
    }
    Ok(level)
}

/// Percent-encode one byte as `%XX` (uppercase hex, RFC 3986
/// §2.1 as used by RFC 6570 §3.2).
fn pct(byte: u8) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(3);
    out.push('%');
    out.push(HEX[(byte >> 4) as usize] as char);
    out.push(HEX[(byte & 0xF) as usize] as char);
    out
}

/// RFC 3986 unreserved characters: the only set every
/// expansion passes through unescaped.
fn is_unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')
}

/// RFC 3986 reserved characters (gen-delims + sub-delims):
/// passed through only by reserved/fragment expansion.
fn is_reserved(c: char) -> bool {
    matches!(
        c,
        ':' | '/'
            | '?'
            | '#'
            | '['
            | ']'
            | '@'
            | '!'
            | '$'
            | '&'
            | '\''
            | '('
            | ')'
            | '*'
            | '+'
            | ','
            | ';'
            | '='
    )
}

/// Encode one value for one operator. Under an operator that
/// does not allow reserved characters, everything outside the
/// unreserved set is percent-encoded (UTF-8 byte by byte);
/// under reserved/fragment expansion the reserved set — and
/// already-encoded `%XX` triplets — pass through, which is
/// exactly why those operators are unsafe for untrusted
/// values.
fn encode_value(operator: Operator, value: &str) -> String {
    let allow_reserved = operator.allows_reserved_chars();
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = value[i..].chars().next().unwrap();
        if is_unreserved(c) || (allow_reserved && is_reserved(c)) {
            out.push(c);
            i += c.len_utf8();
        } else if allow_reserved
            && c == '%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            // An existing pct-encoded triplet passes through
            // under reserved expansion (RFC 6570 §3.2.2).
            out.push_str(&value[i..i + 3]);
            i += 3;
        } else {
            for byte in c.encode_utf8(&mut [0u8; 4]).bytes() {
                out.push_str(&pct(byte));
            }
            i += c.len_utf8();
        }
    }
    out
}

/// Why an expansion could not be produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandError {
    Parse(ParseError),
    /// A variable named by the template has no supplied value.
    UndefinedVariable(String),
}

impl std::fmt::Display for ExpandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExpandError::Parse(e) => write!(f, "template parse error: {e}"),
            ExpandError::UndefinedVariable(name) => {
                write!(f, "no value supplied for variable {name:?}")
            }
        }
    }
}
impl std::error::Error for ExpandError {}

fn lookup<'a>(vars: &'a [(&str, &str)], name: &str) -> Result<&'a str, ExpandError> {
    vars.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .ok_or_else(|| ExpandError::UndefinedVariable(name.to_string()))
}

fn apply_prefix(spec: &VarSpec, value: &str) -> String {
    match spec.prefix {
        Some(n) => value.chars().take(n as usize).collect(),
        None => value.to_string(),
    }
}

/// Expand a template with string values, following RFC 6570
/// §3.2 for each operator. Prefix modifiers truncate before
/// encoding; explode on a plain string value has no effect
/// (it applies to lists/maps, which this policy surface does
/// not expand).
pub fn expand(template: &str, vars: &[(&str, &str)]) -> Result<String, ExpandError> {
    let segments = parse_template(template).map_err(ExpandError::Parse)?;
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Literal(text) => out.push_str(&text),
            Segment::Expression(expr) => {
                let op = expr.operator;
                match op {
                    Operator::Simple | Operator::Reserved => {
                        let parts: Result<Vec<String>, ExpandError> = expr
                            .vars
                            .iter()
                            .map(|spec| {
                                Ok(encode_value(
                                    op,
                                    &apply_prefix(spec, lookup(vars, &spec.name)?),
                                ))
                            })
                            .collect();
                        out.push_str(&parts?.join(","));
                    }
                    Operator::Fragment => {
                        let parts: Result<Vec<String>, ExpandError> = expr
                            .vars
                            .iter()
                            .map(|spec| {
                                Ok(encode_value(
                                    op,
                                    &apply_prefix(spec, lookup(vars, &spec.name)?),
                                ))
                            })
                            .collect();
                        let joined = parts?.join(",");
                        if !joined.is_empty() {
                            out.push('#');
                            out.push_str(&joined);
                        }
                    }
                    Operator::Label => {
                        for spec in &expr.vars {
                            let value =
                                encode_value(op, &apply_prefix(spec, lookup(vars, &spec.name)?));
                            if !value.is_empty() {
                                out.push('.');
                                out.push_str(&value);
                            }
                        }
                    }
                    Operator::Path => {
                        for spec in &expr.vars {
                            let value =
                                encode_value(op, &apply_prefix(spec, lookup(vars, &spec.name)?));
                            if !value.is_empty() {
                                out.push('/');
                                out.push_str(&value);
                            }
                        }
                    }
                    Operator::PathStyle => {
                        for spec in &expr.vars {
                            let value =
                                encode_value(op, &apply_prefix(spec, lookup(vars, &spec.name)?));
                            out.push(';');
                            out.push_str(&spec.name);
                            if !value.is_empty() {
                                out.push('=');
                                out.push_str(&value);
                            }
                        }
                    }
                    Operator::Query | Operator::QueryContinuation => {
                        let lead = if op == Operator::Query { '?' } else { '&' };
                        let mut first = true;
                        for spec in &expr.vars {
                            let value =
                                encode_value(op, &apply_prefix(spec, lookup(vars, &spec.name)?));
                            if value.is_empty() {
                                continue;
                            }
                            out.push(if first { lead } else { '&' });
                            first = false;
                            out.push_str(&spec.name);
                            out.push('=');
                            out.push_str(&value);
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

/// One policy violation found by [`audit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// The template does not parse.
    Parse(ParseError),
    /// An untrusted variable is expanded by an operator that
    /// passes reserved characters through unescaped.
    ReservedExpansionForUntrusted { var: String, operator: Operator },
    /// No RFC 6570 level was declared for the template.
    UndeclaredLevel { required: u8 },
    /// The declared level differs from the level the
    /// template's expressions actually require.
    LevelMismatch { declared: u8, required: u8 },
}

/// Audit one template against the policy: `declared_level` is
/// the level recorded where the template is defined (the
/// issue requires it to be explicit), and `untrusted_vars`
/// names the variables whose values are not trusted (path
/// parameters in particular). Returns every violation found;
/// an empty vector means the template complies.
pub fn audit(
    template: &str,
    declared_level: Option<u8>,
    untrusted_vars: &[&str],
) -> Vec<Violation> {
    let segments = match parse_template(template) {
        Ok(segments) => segments,
        Err(e) => return vec![Violation::Parse(e)],
    };
    let mut violations = Vec::new();
    let mut required = 0u8;
    for segment in &segments {
        if let Segment::Expression(expr) = segment {
            required = required.max(expr.required_level());
            if expr.operator.allows_reserved_chars() {
                for spec in &expr.vars {
                    if untrusted_vars.contains(&spec.name.as_str()) {
                        violations.push(Violation::ReservedExpansionForUntrusted {
                            var: spec.name.clone(),
                            operator: expr.operator,
                        });
                    }
                }
            }
        }
    }
    match declared_level {
        None => violations.push(Violation::UndeclaredLevel { required }),
        Some(declared) if declared != required => {
            violations.push(Violation::LevelMismatch { declared, required });
        }
        Some(_) => {}
    }
    violations
}

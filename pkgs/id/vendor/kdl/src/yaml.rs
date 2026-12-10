//! KDL ⇄ YAML through the canonical JSON (#5906 §4.2). Fork addition
//! (#5753 Packet B), behind the `yaml` feature.
//!
//! YAML is a rendering of the canonical JSON, not a form of its own:
//! KDL → YAML is KDL → canonical JSON → YAML, and YAML → KDL is
//! YAML → JSON → canonical JSON → KDL, so there is one conversion to
//! test and this module only swaps the serialiser.
//!
//! The emitter writes YAML 1.2 core schema in block style. It writes a
//! string plain only when no YAML 1.1 or 1.2 reader could take it for
//! anything else, and double-quotes every other string, so `no`, `on`,
//! `y`, `null`, `1.0` and `12:30` stay strings (the Norway problem). It
//! never writes anchors, aliases, merge keys or tags.
//!
//! The reader resolves plain scalars by the YAML 1.2 core schema and
//! refuses what has no KDL meaning: anchors and aliases, merge keys,
//! tags outside the core schema, complex (non-scalar) keys, repeated
//! keys, and more than one document. `!!binary` is the one extra tag:
//! it becomes a `(base64)`-annotated string, the spec's reserved
//! annotation for binary.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Write as _};

use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::TScalarStyle;

use crate::canonical::{Json, format_float, parse_json, write_json};
use crate::{CanonicalError, KdlDocument, canonical_json_to_kdl, canonicalize_json};

const CORE: &str = "tag:yaml.org,2002:";

/// Why YAML could not be read as a KDL document.
#[derive(Debug, Clone, PartialEq)]
pub enum YamlError {
    /// The text is not well-formed YAML.
    Syntax(String),
    /// The stream holds no document.
    Empty,
    /// The stream holds more than one document; split it and convert
    /// each.
    MultipleDocuments,
    /// An anchor (`&name`); expanding it would change the document.
    Anchor,
    /// An alias (`*name`).
    Alias,
    /// A merge key (`<<`).
    MergeKey,
    /// A tag outside the core schema (other than `!!binary`), or a core
    /// tag on a value it does not describe.
    Tag(String),
    /// A mapping key that is a mapping or a sequence.
    ComplexKey,
    /// The same mapping key twice.
    DuplicateKey(String),
    /// A number the core schema recognises but KDL cannot hold.
    Number(String),
    /// The YAML read as JSON, but not as a canonical KDL document.
    Canonical(CanonicalError),
}

impl Display for YamlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(m) => write!(f, "not well-formed YAML: {m}"),
            Self::Empty => write!(f, "the YAML stream holds no document"),
            Self::MultipleDocuments => write!(f, "the YAML stream holds more than one document"),
            Self::Anchor => write!(f, "YAML anchors are not accepted"),
            Self::Alias => write!(f, "YAML aliases are not accepted"),
            Self::MergeKey => write!(f, "YAML merge keys are not accepted"),
            Self::Tag(t) => write!(f, "the YAML tag {t} has no KDL meaning here"),
            Self::ComplexKey => write!(f, "a YAML mapping key must be a scalar"),
            Self::DuplicateKey(k) => write!(f, "the YAML key {k:?} appears more than once"),
            Self::Number(n) => write!(f, "the YAML number {n} does not fit a KDL value"),
            Self::Canonical(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for YamlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Canonical(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CanonicalError> for YamlError {
    fn from(e: CanonicalError) -> Self {
        Self::Canonical(e)
    }
}

/// Parses KDL 2.0 text and renders it as YAML.
pub fn kdl_to_yaml(src: &str) -> Result<String, CanonicalError> {
    KdlDocument::parse_v2(src)?.to_yaml()
}

/// Renders canonical JSON (or JSON of the same shape) as YAML.
pub fn canonical_json_to_yaml(src: &str) -> Result<String, CanonicalError> {
    KdlDocument::from_canonical_json(src)?.to_yaml()
}

/// Reads YAML and returns the canonical JSON of the KDL document it
/// renders.
pub fn yaml_to_canonical_json(src: &str) -> Result<String, YamlError> {
    Ok(canonicalize_json(&yaml_to_json_text(src)?)?)
}

/// Reads YAML and renders the KDL document it holds as KDL 2.0 text.
pub fn yaml_to_kdl(src: &str) -> Result<String, YamlError> {
    Ok(canonical_json_to_kdl(&yaml_to_json_text(src)?)?)
}

impl KdlDocument {
    /// This document as YAML 1.2 core schema, through its canonical
    /// JSON, with a trailing newline.
    pub fn to_yaml(&self) -> Result<String, CanonicalError> {
        let json = parse_json(&self.to_canonical_json()?)?;
        let mut out = String::new();
        emit_block(&mut out, &json, 0);
        Ok(out)
    }

    /// Builds a document from YAML that renders a canonical KDL
    /// document.
    pub fn from_yaml(src: &str) -> Result<KdlDocument, YamlError> {
        Ok(KdlDocument::from_canonical_json(&yaml_to_json_text(src)?)?)
    }
}

// ---------------------------------------------------------------------
// Emitting
// ---------------------------------------------------------------------

/// Writes `j` as block YAML whose lines start at `indent`. Only an
/// object or array reaches here at the top; scalars are written inline.
fn emit_block(out: &mut String, j: &Json, indent: usize) {
    match j {
        Json::Obj(map) if !map.is_empty() => {
            for (k, v) in map {
                pad(out, indent);
                emit_string(out, k);
                out.push(':');
                emit_after_colon(out, v, indent);
            }
        }
        Json::Arr(items) if !items.is_empty() => {
            for item in items {
                pad(out, indent);
                out.push('-');
                match item {
                    Json::Obj(m) if !m.is_empty() => {
                        out.push(' ');
                        emit_nested_first_line_inline(out, item, indent + 2);
                    }
                    Json::Arr(a) if !a.is_empty() => {
                        out.push(' ');
                        emit_nested_first_line_inline(out, item, indent + 2);
                    }
                    scalar => {
                        out.push(' ');
                        emit_inline(out, scalar);
                        out.push('\n');
                    }
                }
            }
        }
        scalar => {
            pad(out, indent);
            emit_inline(out, scalar);
            out.push('\n');
        }
    }
}

/// After `key:` — a nested collection on the following lines, or a
/// scalar on the same line.
fn emit_after_colon(out: &mut String, v: &Json, indent: usize) {
    match v {
        Json::Obj(m) if !m.is_empty() => {
            out.push('\n');
            emit_block(out, v, indent + 2);
        }
        Json::Arr(a) if !a.is_empty() => {
            out.push('\n');
            emit_block(out, v, indent + 2);
        }
        scalar => {
            out.push(' ');
            emit_inline(out, scalar);
            out.push('\n');
        }
    }
}

/// A collection inside `- `: its first line continues the dash line.
fn emit_nested_first_line_inline(out: &mut String, j: &Json, indent: usize) {
    let mut nested = String::new();
    emit_block(&mut nested, j, indent);
    out.push_str(&nested[indent..]);
}

fn pad(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push(' ');
    }
}

fn emit_inline(out: &mut String, j: &Json) {
    match j {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Int(i) => {
            let _ = write!(out, "{i}");
        }
        // Canonical JSON wraps the floats YAML would spell `.inf` or
        // `.nan`, so only finite values reach here.
        Json::Float(x) => out.push_str(&format_float(*x)),
        Json::Str(s) => emit_string(out, s),
        Json::Arr(_) => out.push_str("[]"),
        Json::Obj(_) => out.push_str("{}"),
    }
}

/// Words some YAML reader (1.1 or 1.2) takes for a boolean or null.
const RESERVED_WORDS: &[&str] = &["y", "n", "yes", "no", "on", "off", "true", "false", "null"];

/// Whether `s` reads back as the same string under YAML 1.1 and 1.2
/// when written plain.
fn plain_safe(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && !RESERVED_WORDS.iter().any(|w| s.eq_ignore_ascii_case(w))
}

fn emit_string(out: &mut String, s: &str) {
    if plain_safe(s) {
        out.push_str(s);
        return;
    }
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20
                || (0x7F..=0x9F).contains(&(c as u32))
                || matches!(
                    c,
                    '\u{2028}' | '\u{2029}' | '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}'
                ) =>
            {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ---------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------

enum Frame {
    Seq(Vec<Json>),
    Map(BTreeMap<String, Json>, Option<String>),
}

fn yaml_to_json_text(src: &str) -> Result<String, YamlError> {
    let json = load(src)?;
    let mut text = String::new();
    write_json(&mut text, &json);
    Ok(text)
}

fn is_core(tag: &Tag, suffix: &str) -> bool {
    tag.handle == CORE && tag.suffix == suffix
}

fn is_non_specific(tag: &Tag) -> bool {
    (tag.handle.is_empty() && tag.suffix == "!") || (tag.handle == "!" && tag.suffix.is_empty())
}

fn tag_name(tag: &Tag) -> String {
    format!("{}{}", tag.handle, tag.suffix)
}

fn load(src: &str) -> Result<Json, YamlError> {
    let mut parser = Parser::new_from_str(src);
    let mut stack: Vec<Frame> = Vec::new();
    let mut root: Option<Json> = None;
    let mut documents = 0;
    loop {
        let (event, _) = parser
            .next_token()
            .map_err(|e| YamlError::Syntax(e.to_string()))?;
        match event {
            Event::StreamEnd => break,
            Event::DocumentStart => {
                documents += 1;
                if documents > 1 {
                    return Err(YamlError::MultipleDocuments);
                }
            }
            Event::Alias(_) => return Err(YamlError::Alias),
            Event::Scalar(value, style, anchor, tag) => {
                if anchor > 0 {
                    return Err(YamlError::Anchor);
                }
                if let Some(Frame::Map(_, key @ None)) = stack.last_mut() {
                    if style == TScalarStyle::Plain && value == "<<" {
                        return Err(YamlError::MergeKey);
                    }
                    if let Some(t) = &tag
                        && !(is_core(t, "str") || is_non_specific(t))
                    {
                        return Err(YamlError::Tag(tag_name(t)));
                    }
                    *key = Some(value);
                    continue;
                }
                let v = resolve_scalar(&value, style, tag.as_ref())?;
                push_value(&mut stack, &mut root, v)?;
            }
            Event::SequenceStart(anchor, tag) => {
                open(&mut stack, anchor, tag.as_ref(), "seq")?;
                stack.push(Frame::Seq(Vec::new()));
            }
            Event::MappingStart(anchor, tag) => {
                open(&mut stack, anchor, tag.as_ref(), "map")?;
                stack.push(Frame::Map(BTreeMap::new(), None));
            }
            Event::SequenceEnd => {
                let Some(Frame::Seq(items)) = stack.pop() else {
                    return Err(YamlError::Syntax("unbalanced sequence".into()));
                };
                push_value(&mut stack, &mut root, Json::Arr(items))?;
            }
            Event::MappingEnd => {
                let Some(Frame::Map(map, None)) = stack.pop() else {
                    return Err(YamlError::Syntax("unbalanced mapping".into()));
                };
                push_value(&mut stack, &mut root, Json::Obj(map))?;
            }
            Event::StreamStart | Event::DocumentEnd | Event::Nothing => {}
        }
    }
    if documents == 0 {
        return Err(YamlError::Empty);
    }
    root.ok_or(YamlError::Empty)
}

/// Checks a collection's start: no anchor, no tag but its own core
/// one, and not in a key position.
fn open(
    stack: &mut [Frame],
    anchor: usize,
    tag: Option<&Tag>,
    core: &str,
) -> Result<(), YamlError> {
    if anchor > 0 {
        return Err(YamlError::Anchor);
    }
    if let Some(t) = tag
        && !is_core(t, core)
    {
        return Err(YamlError::Tag(tag_name(t)));
    }
    if matches!(stack.last(), Some(Frame::Map(_, None))) {
        return Err(YamlError::ComplexKey);
    }
    Ok(())
}

fn push_value(stack: &mut [Frame], root: &mut Option<Json>, v: Json) -> Result<(), YamlError> {
    match stack.last_mut() {
        None => *root = Some(v),
        Some(Frame::Seq(items)) => items.push(v),
        Some(Frame::Map(map, key)) => {
            let k = key.take().ok_or(YamlError::ComplexKey)?;
            if map.contains_key(&k) {
                return Err(YamlError::DuplicateKey(k));
            }
            map.insert(k, v);
        }
    }
    Ok(())
}

fn wrap(key: &str, value: &str) -> Json {
    let mut m = BTreeMap::new();
    m.insert(key.to_string(), Json::Str(value.to_string()));
    Json::Obj(m)
}

fn resolve_scalar(value: &str, style: TScalarStyle, tag: Option<&Tag>) -> Result<Json, YamlError> {
    match tag {
        None if style == TScalarStyle::Plain => resolve_plain(value),
        None => Ok(Json::Str(value.to_string())),
        Some(t) if is_core(t, "str") || is_non_specific(t) => Ok(Json::Str(value.to_string())),
        Some(t) if is_core(t, "binary") => {
            let mut m = BTreeMap::new();
            m.insert("type".to_string(), Json::Str("base64".to_string()));
            let packed: String = value.chars().filter(|c| !c.is_whitespace()).collect();
            m.insert("value".to_string(), Json::Str(packed));
            Ok(Json::Obj(m))
        }
        Some(t) => {
            let resolved = resolve_plain(value)?;
            let fits = match t.suffix.as_str() {
                "null" => matches!(resolved, Json::Null),
                "bool" => matches!(resolved, Json::Bool(_)),
                "int" => matches!(resolved, Json::Int(_)),
                "float" => match &resolved {
                    Json::Float(_) => true,
                    Json::Obj(m) => m.contains_key("$float"),
                    _ => false,
                },
                _ => false,
            };
            if t.handle == CORE && fits {
                Ok(resolved)
            } else {
                Err(YamlError::Tag(tag_name(t)))
            }
        }
    }
}

/// Resolves a plain scalar by the YAML 1.2 core schema.
fn resolve_plain(s: &str) -> Result<Json, YamlError> {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Ok(Json::Null),
        "true" | "True" | "TRUE" => return Ok(Json::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(Json::Bool(false)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Ok(wrap("$float", "inf")),
        "-.inf" | "-.Inf" | "-.INF" => return Ok(wrap("$float", "-inf")),
        ".nan" | ".NaN" | ".NAN" => return Ok(wrap("$float", "nan")),
        _ => {}
    }
    let number = |r: Result<i128, _>| {
        r.map(Json::Int)
            .map_err(|_| YamlError::Number(s.to_string()))
    };
    if let Some(oct) = s.strip_prefix("0o")
        && !oct.is_empty()
        && oct.bytes().all(|b| (b'0'..=b'7').contains(&b))
    {
        return number(i128::from_str_radix(oct, 8));
    }
    if let Some(hex) = s.strip_prefix("0x")
        && !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return number(i128::from_str_radix(hex, 16));
    }
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    if !unsigned.is_empty() && unsigned.bytes().all(|b| b.is_ascii_digit()) {
        return number(s.parse::<i128>());
    }
    if is_core_float(unsigned) {
        let x: f64 = s.parse().map_err(|_| YamlError::Number(s.to_string()))?;
        if !x.is_finite() {
            return Err(YamlError::Number(s.to_string()));
        }
        return Ok(Json::Float(x));
    }
    Ok(Json::Str(s.to_string()))
}

/// `(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`, unsigned.
fn is_core_float(s: &str) -> bool {
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some(("", frac)) => digits(frac),
        Some((int, frac)) => digits(int) && (frac.is_empty() || digits(frac)),
        None => digits(mantissa),
    };
    let exponent_ok = match exponent {
        None => true,
        Some(e) => digits(e.strip_prefix(['-', '+']).unwrap_or(e)),
    };
    // A bare integer is not a float; the caller has already taken those.
    mantissa_ok && exponent_ok && (mantissa.contains('.') || exponent.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_scalars_follow_the_core_schema() {
        assert_eq!(resolve_plain("~").unwrap(), Json::Null);
        assert_eq!(resolve_plain("TRUE").unwrap(), Json::Bool(true));
        assert_eq!(resolve_plain("yes").unwrap(), Json::Str("yes".into()));
        assert_eq!(resolve_plain("-12").unwrap(), Json::Int(-12));
        assert_eq!(resolve_plain("0x1F").unwrap(), Json::Int(31));
        assert_eq!(resolve_plain("0o17").unwrap(), Json::Int(15));
        assert_eq!(resolve_plain("1.5e3").unwrap(), Json::Float(1500.0));
        assert_eq!(resolve_plain(".5").unwrap(), Json::Float(0.5));
        assert_eq!(resolve_plain("-.inf").unwrap(), wrap("$float", "-inf"));
        assert_eq!(resolve_plain("1_000").unwrap(), Json::Str("1_000".into()));
        assert_eq!(resolve_plain("12:30").unwrap(), Json::Str("12:30".into()));
        assert!(matches!(resolve_plain("1e999"), Err(YamlError::Number(_))));
        assert!(matches!(
            resolve_plain("999999999999999999999999999999999999999999"),
            Err(YamlError::Number(_))
        ));
    }

    #[test]
    fn risky_strings_are_quoted() {
        for s in [
            "no", "No", "ON", "y", "null", "true", "", "1.0", "0x1F", "1_000", "12:30", "~",
            ".inf", "a b", "-dash", "$int",
        ] {
            let mut out = String::new();
            emit_string(&mut out, s);
            assert!(out.starts_with('"'), "{s} -> {out}");
        }
        for s in ["node", "name", "args", "a_b-c.d", "Norway"] {
            let mut out = String::new();
            emit_string(&mut out, s);
            assert_eq!(out, s);
        }
    }
}

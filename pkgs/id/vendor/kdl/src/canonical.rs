//! Fork extension (#5753 Packet B): the canonical JSON form of a KDL
//! document, and the conversion back.
//!
//! The contract is the decision record
//! `doc/2026-11-08_decision_id5906_kdl_json_contract.md` (#5906):
//!
//! ```json
//! {"kdl":2,"nodes":[{"args":["Brian"],"children":[…],"name":"character","type":"subject"}]}
//! ```
//!
//! - The envelope is `{"kdl":2,"nodes":[…]}`, plus `"$kdlx"` when the
//!   document is extended (#5753 decision record, Q2).
//! - A node is `{name, type|types?, args?, props?, propTypes?,
//!   children?, childrenType|childrenTypes?}`; empty lists and maps
//!   are omitted.
//! - A value is a plain JSON scalar where JSON is exact, `{"$int":"…"}`
//!   for integers beyond ±(2^53−1), and `{"$float":"…"}` for `-0.0`,
//!   `inf`, `-inf` and `nan`. An annotated value is
//!   `{"type":"u8","value":123}`.
//! - One annotation is spelled `"type":"x"`, several `"types":[…]`. A
//!   reader accepts both; the writer emits the singular form for a
//!   one-element list. Annotation payloads are opaque strings: this
//!   layer never interprets `#` or `:` inside them (#5906 I10).
//! - The bytes are fixed (#5906 §3.6): UTF-8, no insignificant
//!   whitespace, object keys sorted by code point, minimal string
//!   escaping, integral floats carry `.0`, one trailing newline.
//!
//! `JSON → KDL → JSON` is byte-identical, and `KDL → JSON → KDL` keeps
//! every Tier A fact (tree, names, typed values, annotations, argument
//! and child order). Comments, whitespace, string spelling and
//! property order are Tier B and are dropped. Anything this layer
//! cannot carry is refused with a [`CanonicalError`], never dropped.
//!
//! Limits of this slice, recorded in `FORK.md`: only KDL 2.0 text is
//! read and written (`"kdl":1` is refused), and the YAML and XML
//! renderings and the triple stream are later slices.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Write as _};

use crate::kdlx::{KDLX_NODE_NAME, KdlxDeclaration};
use crate::{KdlDocument, KdlEntry, KdlError, KdlIdentifier, KdlNode, KdlValue};

/// The largest integer every JSON consumer reads exactly (2^53 − 1).
const MAX_SAFE_INT: i128 = (1 << 53) - 1;

/// Why a conversion was refused. A refused conversion produces no
/// output at all (#5906 I12).
#[derive(Debug, Clone, PartialEq)]
pub enum CanonicalError {
    /// The KDL text did not parse.
    Parse(KdlError),
    /// The JSON text is not well-formed JSON.
    Json {
        /// Byte offset of the problem in the input.
        offset: usize,
        /// What was wrong.
        message: String,
    },
    /// The JSON is well-formed but is not a canonical KDL document.
    Shape {
        /// Where in the document, as a JSON-pointer-like path.
        path: String,
        /// What was wrong.
        message: String,
    },
    /// The document's major KDL version is one this slice does not
    /// read or write.
    UnsupportedVersion(i128),
    /// A node carries the same property key twice.
    DuplicateProperty {
        /// Path of the node.
        path: String,
        /// The repeated key.
        key: String,
    },
    /// An annotated children block is empty, so canonical JSON (which
    /// omits empty children) has nowhere to keep the annotation.
    AnnotatedEmptyChildren {
        /// Path of the node.
        path: String,
    },
    /// The first node is named `kdlx` but is not a plain extension
    /// declaration, so it can be neither metadata nor content safely.
    MalformedDeclaration {
        /// What was wrong.
        message: String,
    },
}

impl Display for CanonicalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CanonicalError::Parse(e) => write!(f, "the KDL did not parse: {e}"),
            CanonicalError::Json { offset, message } => {
                write!(f, "the JSON is not valid at byte {offset}: {message}")
            }
            CanonicalError::Shape { path, message } => {
                write!(f, "not a canonical KDL document at {path}: {message}")
            }
            CanonicalError::UnsupportedVersion(v) => write!(
                f,
                "\"kdl\":{v} is not supported; this converter reads and writes KDL 2 only"
            ),
            CanonicalError::DuplicateProperty { path, key } => {
                write!(f, "the node at {path} has the property {key:?} twice")
            }
            CanonicalError::AnnotatedEmptyChildren { path } => write!(
                f,
                "the node at {path} annotates an empty children block, which canonical JSON cannot carry"
            ),
            CanonicalError::MalformedDeclaration { message } => {
                write!(
                    f,
                    "the first node is named kdlx but is not a declaration: {message}"
                )
            }
        }
    }
}

impl std::error::Error for CanonicalError {}

impl From<KdlError> for CanonicalError {
    fn from(e: KdlError) -> Self {
        CanonicalError::Parse(e)
    }
}

// ---------------------------------------------------------------------
// A small JSON tree. Objects are BTreeMaps, so writing them sorts keys
// by code point (UTF-8 byte order is code point order).
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

pub(crate) fn write_json(out: &mut String, j: &Json) {
    match j {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Json::Float(x) => out.push_str(&format_float(*x)),
        Json::Str(s) => write_json_string(out, s),
        Json::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(out, item);
            }
            out.push(']');
        }
        Json::Obj(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_string(out, k);
                out.push(':');
                write_json(out, v);
            }
            out.push('}');
        }
    }
}

/// Shortest decimal that reads back as the same `f64`, with `.0` on
/// integral values so a reader can tell `1.0` from `1` (#5906 §3.6
/// rule 5). Only finite values other than `-0.0` reach here.
pub(crate) fn format_float(x: f64) -> String {
    let s = format!("{x:?}");
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        s + ".0"
    }
}

fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonReader<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonReader<'a> {
    fn err(&self, message: impl Into<String>) -> CanonicalError {
        CanonicalError::Json {
            offset: self.pos,
            message: message.into(),
        }
    }

    fn ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.src.get(self.pos) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, lit: &str) -> bool {
        if self.src[self.pos..].starts_with(lit.as_bytes()) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, CanonicalError> {
        if depth > 512 {
            return Err(self.err("nesting is deeper than 512 levels"));
        }
        self.ws();
        match self.src.get(self.pos) {
            None => Err(self.err("unexpected end of input")),
            Some(b'n') if self.eat("null") => Ok(Json::Null),
            Some(b't') if self.eat("true") => Ok(Json::Bool(true)),
            Some(b'f') if self.eat("false") => Ok(Json::Bool(false)),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                self.ws();
                if self.eat("]") {
                    return Ok(Json::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("]") {
                        return Ok(Json::Arr(items));
                    }
                    return Err(self.err("expected , or ] in an array"));
                }
            }
            Some(b'{') => {
                self.pos += 1;
                let mut map = BTreeMap::new();
                self.ws();
                if self.eat("}") {
                    return Ok(Json::Obj(map));
                }
                loop {
                    self.ws();
                    if self.src.get(self.pos) != Some(&b'"') {
                        return Err(self.err("expected a string key"));
                    }
                    let key_at = self.pos;
                    let key = self.string()?;
                    self.ws();
                    if !self.eat(":") {
                        return Err(self.err("expected : after a key"));
                    }
                    let v = self.value(depth + 1)?;
                    if map.insert(key.clone(), v).is_some() {
                        return Err(CanonicalError::Json {
                            offset: key_at,
                            message: format!("the key {key:?} appears twice in one object"),
                        });
                    }
                    self.ws();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("}") {
                        return Ok(Json::Obj(map));
                    }
                    return Err(self.err("expected , or } in an object"));
                }
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.err("unexpected character")),
        }
    }

    fn number(&mut self) -> Result<Json, CanonicalError> {
        let start = self.pos;
        let digits = |r: &mut Self| {
            let s = r.pos;
            while let Some(b'0'..=b'9') = r.src.get(r.pos) {
                r.pos += 1;
            }
            r.pos > s
        };
        self.eat("-");
        let int_start = self.pos;
        if !digits(self) {
            return Err(self.err("a number needs digits"));
        }
        if self.src[int_start] == b'0' && self.pos - int_start > 1 {
            return Err(self.err("a number may not have a leading zero"));
        }
        let mut float = false;
        if self.eat(".") {
            float = true;
            if !digits(self) {
                return Err(self.err("a fraction needs digits"));
            }
        }
        if let Some(b'e' | b'E') = self.src.get(self.pos) {
            float = true;
            self.pos += 1;
            if let Some(b'+' | b'-') = self.src.get(self.pos) {
                self.pos += 1;
            }
            if !digits(self) {
                return Err(self.err("an exponent needs digits"));
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).expect("ASCII");
        if float {
            text.parse::<f64>()
                .map(Json::Float)
                .map_err(|_| self.err("not a number"))
        } else {
            text.parse::<i128>()
                .map(Json::Int)
                .map_err(|_| self.err("an integer outside the i128 range"))
        }
    }

    fn hex4(&mut self) -> Result<u32, CanonicalError> {
        let h = self
            .src
            .get(self.pos..self.pos + 4)
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .ok_or_else(|| self.err("a \\u escape needs four hex digits"))?;
        self.pos += 4;
        Ok(h)
    }

    fn string(&mut self) -> Result<String, CanonicalError> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            let start = self.pos;
            while let Some(&b) = self.src.get(self.pos) {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(
                std::str::from_utf8(&self.src[start..self.pos])
                    .map_err(|_| self.err("a string is not valid UTF-8"))?,
            );
            match self.src.get(self.pos) {
                None => return Err(self.err("a string is not closed")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let esc = *self
                        .src
                        .get(self.pos)
                        .ok_or_else(|| self.err("a string is not closed"))?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xd800..0xdc00).contains(&hi) {
                                if !self.eat("\\u") {
                                    return Err(self.err("a high surrogate needs its low half"));
                                }
                                let lo = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&lo) {
                                    return Err(self.err("not a low surrogate"));
                                }
                                0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00)
                            } else {
                                hi
                            };
                            out.push(
                                char::from_u32(code).ok_or_else(|| self.err("a lone surrogate"))?,
                            );
                        }
                        _ => return Err(self.err("an unknown escape")),
                    }
                }
                Some(_) => return Err(self.err("a raw control character in a string")),
            }
        }
    }
}

pub(crate) fn parse_json(src: &str) -> Result<Json, CanonicalError> {
    let mut r = JsonReader {
        src: src.as_bytes(),
        pos: 0,
    };
    let v = r.value(0)?;
    r.ws();
    if r.pos != r.src.len() {
        return Err(r.err("trailing content after the document"));
    }
    Ok(v)
}

// ---------------------------------------------------------------------
// KDL -> canonical JSON
// ---------------------------------------------------------------------

/// Parses KDL 2.0 text and returns its canonical JSON (with the
/// trailing newline).
pub fn kdl_to_canonical_json(src: &str) -> Result<String, CanonicalError> {
    let doc = KdlDocument::parse_v2(src)?;
    doc.to_canonical_json()
}

/// Reads canonical JSON (or any JSON of the same shape) and renders it
/// as KDL 2.0 text.
pub fn canonical_json_to_kdl(src: &str) -> Result<String, CanonicalError> {
    let mut doc = KdlDocument::from_canonical_json(src)?;
    doc.autoformat();
    Ok(doc.to_string())
}

/// Re-serializes JSON of the canonical shape in canonical bytes, so a
/// document that was not written by this converter can be hashed and
/// compared.
pub fn canonicalize_json(src: &str) -> Result<String, CanonicalError> {
    KdlDocument::from_canonical_json(src)?.to_canonical_json()
}

impl KdlDocument {
    /// This document as canonical JSON (#5906), with the trailing
    /// newline. Refuses, with no output, anything canonical JSON cannot
    /// carry.
    pub fn to_canonical_json(&self) -> Result<String, CanonicalError> {
        let mut env = BTreeMap::new();
        env.insert("kdl".to_string(), Json::Int(2));
        let mut nodes = self.nodes();
        let declared = match nodes.first() {
            Some(n) if n.name().value() == KDLX_NODE_NAME => {
                check_declaration(n)?;
                nodes = &nodes[1..];
                self.kdlx_declaration()
            }
            _ => None,
        };
        let used = crate::kdlx::used_extensions(nodes);
        let marker = match declared {
            Some(d) => Some(d),
            // An extended document always carries the marker, so it
            // never reads as strict KDL (#5906 I11).
            None if !used.is_empty() => Some(KdlxDeclaration {
                version: Some(1),
                extensions: used.iter().map(|s| s.to_string()).collect(),
            }),
            None => None,
        };
        if let Some(d) = marker {
            let mut m = BTreeMap::new();
            if let Some(v) = d.version {
                m.insert("version".to_string(), Json::Int(v));
            }
            if !d.extensions.is_empty() {
                m.insert(
                    "extensions".to_string(),
                    Json::Arr(d.extensions.into_iter().map(Json::Str).collect()),
                );
            }
            env.insert("$kdlx".to_string(), Json::Obj(m));
        }
        env.insert(
            "nodes".to_string(),
            Json::Arr(
                nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| node_to_json(n, &format!("/nodes/{i}")))
                    .collect::<Result<_, _>>()?,
            ),
        );
        let mut out = String::new();
        write_json(&mut out, &Json::Obj(env));
        out.push('\n');
        Ok(out)
    }

    /// Builds a document from canonical JSON. Both annotation
    /// spellings (`type` and `types`) are accepted; anything else
    /// outside the #5906 shape is refused.
    pub fn from_canonical_json(src: &str) -> Result<KdlDocument, CanonicalError> {
        let j = parse_json(src)?;
        let mut env = expect_obj(j, "")?;
        let version = match env.remove("kdl") {
            Some(Json::Int(v)) => v,
            Some(_) => return Err(shape("/kdl", "must be an integer")),
            None => return Err(shape("", "the \"kdl\" version is missing")),
        };
        if version != 2 {
            return Err(CanonicalError::UnsupportedVersion(version));
        }
        let marker = env.remove("$kdlx").map(json_to_declaration).transpose()?;
        let nodes = match env.remove("nodes") {
            Some(Json::Arr(a)) => a,
            Some(_) => return Err(shape("/nodes", "must be an array")),
            None => return Err(shape("", "\"nodes\" is missing")),
        };
        reject_unknown(&env, "")?;
        let mut doc = KdlDocument::new();
        if let Some(node) = marker {
            doc.nodes_mut().push(node);
        }
        for (i, n) in nodes.into_iter().enumerate() {
            let path = format!("/nodes/{i}");
            let node = json_to_node(n, &path)?;
            if i == 0 && doc.nodes().is_empty() && node.name().value() == KDLX_NODE_NAME {
                return Err(shape(
                    &path,
                    "a first node named kdlx would read back as the extension declaration; use \"$kdlx\"",
                ));
            }
            doc.nodes_mut().push(node);
        }
        Ok(doc)
    }
}

/// The first node is named `kdlx`: it must be exactly the declaration
/// shape, or it is refused.
fn check_declaration(n: &KdlNode) -> Result<(), CanonicalError> {
    let bad = |m: &str| CanonicalError::MalformedDeclaration {
        message: m.to_string(),
    };
    if !n.annotations().is_empty() || !n.children_annotations().is_empty() {
        return Err(bad("it carries annotations"));
    }
    if n.children().is_some_and(|c| !c.nodes().is_empty()) {
        return Err(bad("it has children"));
    }
    let mut seen = Vec::new();
    for e in n.entries() {
        let Some(name) = e.name() else {
            return Err(bad("it has arguments"));
        };
        if !e.annotations().is_empty() || !e.key_annotations().is_empty() {
            return Err(bad("an entry carries annotations"));
        }
        if seen.contains(&name.value()) {
            return Err(bad("a property appears twice"));
        }
        seen.push(name.value());
        match (name.value(), e.value()) {
            ("version", KdlValue::Integer(_)) | ("extensions", KdlValue::String(_)) => {}
            ("version", _) => return Err(bad("version is not an integer")),
            ("extensions", _) => return Err(bad("extensions is not a string")),
            (other, _) => return Err(bad(&format!("unknown property {other:?}"))),
        }
    }
    Ok(())
}

fn annotations_to_json(slot: &str, anns: &[KdlIdentifier], obj: &mut BTreeMap<String, Json>) {
    match anns {
        [] => {}
        [one] => {
            obj.insert(slot.to_string(), Json::Str(one.value().to_string()));
        }
        many => {
            obj.insert(
                format!("{slot}s"),
                Json::Arr(
                    many.iter()
                        .map(|a| Json::Str(a.value().to_string()))
                        .collect(),
                ),
            );
        }
    }
}

fn annotation_list_json(anns: &[KdlIdentifier]) -> Json {
    match anns {
        [one] => Json::Str(one.value().to_string()),
        many => Json::Arr(
            many.iter()
                .map(|a| Json::Str(a.value().to_string()))
                .collect(),
        ),
    }
}

fn scalar_to_json(v: &KdlValue) -> Json {
    let wrap = |k: &str, s: String| {
        let mut m = BTreeMap::new();
        m.insert(k.to_string(), Json::Str(s));
        Json::Obj(m)
    };
    match v {
        KdlValue::String(s) => Json::Str(s.clone()),
        KdlValue::Bool(b) => Json::Bool(*b),
        KdlValue::Null => Json::Null,
        KdlValue::Integer(i) if (-MAX_SAFE_INT..=MAX_SAFE_INT).contains(i) => Json::Int(*i),
        KdlValue::Integer(i) => wrap("$int", i.to_string()),
        KdlValue::Float(x) if x.is_nan() => wrap("$float", "nan".into()),
        KdlValue::Float(x) if *x == f64::INFINITY => wrap("$float", "inf".into()),
        KdlValue::Float(x) if *x == f64::NEG_INFINITY => wrap("$float", "-inf".into()),
        KdlValue::Float(x) if *x == 0.0 && x.is_sign_negative() => wrap("$float", "-0".into()),
        KdlValue::Float(x) => Json::Float(*x),
    }
}

fn entry_value_to_json(e: &KdlEntry) -> Json {
    let v = scalar_to_json(e.value());
    if e.annotations().is_empty() {
        return v;
    }
    let mut m = BTreeMap::new();
    annotations_to_json("type", e.annotations(), &mut m);
    m.insert("value".to_string(), v);
    Json::Obj(m)
}

fn node_to_json(n: &KdlNode, path: &str) -> Result<Json, CanonicalError> {
    let mut obj = BTreeMap::new();
    obj.insert("name".to_string(), Json::Str(n.name().value().to_string()));
    annotations_to_json("type", n.annotations(), &mut obj);
    let mut args = Vec::new();
    let mut props = BTreeMap::new();
    let mut prop_types = BTreeMap::new();
    for e in n.entries() {
        match e.name() {
            None => args.push(entry_value_to_json(e)),
            Some(key) => {
                let key = key.value().to_string();
                if !e.key_annotations().is_empty() {
                    prop_types.insert(key.clone(), annotation_list_json(e.key_annotations()));
                }
                if props.insert(key.clone(), entry_value_to_json(e)).is_some() {
                    return Err(CanonicalError::DuplicateProperty {
                        path: path.to_string(),
                        key,
                    });
                }
            }
        }
    }
    if !args.is_empty() {
        obj.insert("args".to_string(), Json::Arr(args));
    }
    if !props.is_empty() {
        obj.insert("props".to_string(), Json::Obj(props));
    }
    if !prop_types.is_empty() {
        obj.insert("propTypes".to_string(), Json::Obj(prop_types));
    }
    let children = n.children().map(|c| c.nodes()).unwrap_or(&[]);
    if children.is_empty() && !n.children_annotations().is_empty() {
        return Err(CanonicalError::AnnotatedEmptyChildren {
            path: path.to_string(),
        });
    }
    if !children.is_empty() {
        obj.insert(
            "children".to_string(),
            Json::Arr(
                children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| node_to_json(c, &format!("{path}/children/{i}")))
                    .collect::<Result<_, _>>()?,
            ),
        );
        annotations_to_json("childrenType", n.children_annotations(), &mut obj);
    }
    Ok(Json::Obj(obj))
}

// ---------------------------------------------------------------------
// canonical JSON -> KDL
// ---------------------------------------------------------------------

fn shape(path: &str, message: &str) -> CanonicalError {
    CanonicalError::Shape {
        path: if path.is_empty() {
            "/".into()
        } else {
            path.into()
        },
        message: message.to_string(),
    }
}

fn expect_obj(j: Json, path: &str) -> Result<BTreeMap<String, Json>, CanonicalError> {
    match j {
        Json::Obj(m) => Ok(m),
        _ => Err(shape(path, "must be an object")),
    }
}

fn reject_unknown(rest: &BTreeMap<String, Json>, path: &str) -> Result<(), CanonicalError> {
    match rest.keys().next() {
        Some(k) => Err(shape(path, &format!("unknown key {k:?}"))),
        None => Ok(()),
    }
}

fn expect_str(j: Json, path: &str) -> Result<String, CanonicalError> {
    match j {
        Json::Str(s) => Ok(s),
        _ => Err(shape(path, "must be a string")),
    }
}

/// Reads one annotation slot, accepting `slot` (a string) or `slots`
/// (an array of strings), never both.
fn take_annotations(
    obj: &mut BTreeMap<String, Json>,
    slot: &str,
    path: &str,
) -> Result<Vec<KdlIdentifier>, CanonicalError> {
    let one = obj.remove(slot);
    let many = obj.remove(&format!("{slot}s"));
    match (one, many) {
        (Some(_), Some(_)) => Err(shape(
            path,
            &format!("both \"{slot}\" and \"{slot}s\" are present"),
        )),
        (Some(j), None) => Ok(vec![expect_str(j, &format!("{path}/{slot}"))?.into()]),
        (None, Some(j)) => annotation_list(j, &format!("{path}/{slot}s")),
        (None, None) => Ok(Vec::new()),
    }
}

fn annotation_list(j: Json, path: &str) -> Result<Vec<KdlIdentifier>, CanonicalError> {
    match j {
        Json::Str(s) => Ok(vec![s.into()]),
        Json::Arr(items) => items
            .into_iter()
            .enumerate()
            .map(|(i, a)| expect_str(a, &format!("{path}/{i}")).map(KdlIdentifier::from))
            .collect(),
        _ => Err(shape(path, "must be a string or an array of strings")),
    }
}

fn json_to_scalar(j: Json, path: &str) -> Result<KdlValue, CanonicalError> {
    Ok(match j {
        Json::Null => KdlValue::Null,
        Json::Bool(b) => KdlValue::Bool(b),
        Json::Int(i) => KdlValue::Integer(i),
        Json::Float(x) => KdlValue::Float(x),
        Json::Str(s) => KdlValue::String(s),
        Json::Obj(mut m) if m.len() == 1 && m.contains_key("$int") => {
            let s = expect_str(m.remove("$int").unwrap(), &format!("{path}/$int"))?;
            KdlValue::Integer(
                s.parse()
                    .map_err(|_| shape(path, "\"$int\" is not an integer in the i128 range"))?,
            )
        }
        Json::Obj(mut m) if m.len() == 1 && m.contains_key("$float") => {
            let s = expect_str(m.remove("$float").unwrap(), &format!("{path}/$float"))?;
            KdlValue::Float(match s.as_str() {
                "inf" => f64::INFINITY,
                "-inf" => f64::NEG_INFINITY,
                "nan" => f64::NAN,
                other => other
                    .parse()
                    .map_err(|_| shape(path, "\"$float\" is not a float"))?,
            })
        }
        _ => return Err(shape(path, "is not a KDL value")),
    })
}

/// A value position: a scalar, a wrapper, or `{type|types, value}`.
fn json_to_entry_value(
    j: Json,
    path: &str,
) -> Result<(KdlValue, Vec<KdlIdentifier>), CanonicalError> {
    match j {
        Json::Obj(mut m) if m.contains_key("value") => {
            let v = json_to_scalar(m.remove("value").unwrap(), &format!("{path}/value"))?;
            let anns = take_annotations(&mut m, "type", path)?;
            reject_unknown(&m, path)?;
            Ok((v, anns))
        }
        other => Ok((json_to_scalar(other, path)?, Vec::new())),
    }
}

fn json_to_node(j: Json, path: &str) -> Result<KdlNode, CanonicalError> {
    let mut obj = expect_obj(j, path)?;
    let name = match obj.remove("name") {
        Some(j) => expect_str(j, &format!("{path}/name"))?,
        None => return Err(shape(path, "\"name\" is missing")),
    };
    let mut node = KdlNode::new(name);
    node.set_annotations(take_annotations(&mut obj, "type", path)?);
    if let Some(args) = obj.remove("args") {
        let Json::Arr(args) = args else {
            return Err(shape(&format!("{path}/args"), "must be an array"));
        };
        for (i, a) in args.into_iter().enumerate() {
            let (v, anns) = json_to_entry_value(a, &format!("{path}/args/{i}"))?;
            let mut e = KdlEntry::new(v);
            e.set_annotations(anns);
            node.entries_mut().push(e);
        }
    }
    let mut prop_types = match obj.remove("propTypes") {
        Some(j) => expect_obj(j, &format!("{path}/propTypes"))?,
        None => BTreeMap::new(),
    };
    if let Some(props) = obj.remove("props") {
        for (key, v) in expect_obj(props, &format!("{path}/props"))? {
            let vpath = format!("{path}/props/{key}");
            let (v, anns) = json_to_entry_value(v, &vpath)?;
            let mut e = KdlEntry::new_prop(key.as_str(), v);
            e.set_annotations(anns);
            if let Some(kt) = prop_types.remove(&key) {
                e.set_key_annotations(annotation_list(kt, &format!("{path}/propTypes/{key}"))?);
            }
            node.entries_mut().push(e);
        }
    }
    if let Some(key) = prop_types.keys().next() {
        return Err(shape(
            &format!("{path}/propTypes"),
            &format!("annotates {key:?}, which is not a property of this node"),
        ));
    }
    let children_anns = take_annotations(&mut obj, "childrenType", path)?;
    match obj.remove("children") {
        Some(Json::Arr(children)) => {
            let mut doc = KdlDocument::new();
            for (i, c) in children.into_iter().enumerate() {
                doc.nodes_mut()
                    .push(json_to_node(c, &format!("{path}/children/{i}"))?);
            }
            if doc.nodes().is_empty() && !children_anns.is_empty() {
                return Err(shape(
                    path,
                    "\"childrenType\" annotates an empty children block",
                ));
            }
            if !doc.nodes().is_empty() {
                node.set_children(doc);
            }
        }
        Some(_) => return Err(shape(&format!("{path}/children"), "must be an array")),
        None if !children_anns.is_empty() => {
            return Err(shape(path, "\"childrenType\" without \"children\""));
        }
        None => {}
    }
    node.set_children_annotations(children_anns);
    reject_unknown(&obj, path)?;
    Ok(node)
}

/// `"$kdlx"` back to the declaration node.
fn json_to_declaration(j: Json) -> Result<KdlNode, CanonicalError> {
    let mut m = expect_obj(j, "/$kdlx")?;
    let mut node = KdlNode::new(KDLX_NODE_NAME);
    match m.remove("version") {
        Some(Json::Int(v)) => node.entries_mut().push(KdlEntry::new_prop("version", v)),
        Some(_) => return Err(shape("/$kdlx/version", "must be an integer")),
        None => {}
    }
    match m.remove("extensions") {
        Some(Json::Arr(items)) => {
            let tokens = items
                .into_iter()
                .enumerate()
                .map(|(i, t)| expect_str(t, &format!("/$kdlx/extensions/{i}")))
                .collect::<Result<Vec<_>, _>>()?;
            if tokens
                .iter()
                .any(|t| t.is_empty() || t.contains(char::is_whitespace))
            {
                return Err(shape(
                    "/$kdlx/extensions",
                    "a token is empty or has whitespace",
                ));
            }
            if !tokens.is_empty() {
                node.entries_mut()
                    .push(KdlEntry::new_prop("extensions", tokens.join(" ")));
            }
        }
        Some(_) => return Err(shape("/$kdlx/extensions", "must be an array of strings")),
        None => {}
    }
    reject_unknown(&m, "/$kdlx")?;
    Ok(node)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn worked_example_from_the_contract() {
        let kdl = r#"(subject)character "Brian" {
    (predicate)"writesBooks" (object)"Wish It, Want It, Do It" (object)"Faster Than the Speed of Love"
}"#;
        assert_eq!(
            kdl_to_canonical_json(kdl).unwrap(),
            concat!(
                r#"{"kdl":2,"nodes":[{"args":["Brian"],"children":[{"args":["#,
                r#"{"type":"object","value":"Wish It, Want It, Do It"},"#,
                r#"{"type":"object","value":"Faster Than the Speed of Love"}],"#,
                r#""name":"writesBooks","type":"predicate"}],"name":"character","type":"subject"}]}"#,
                "\n"
            )
        );
    }

    #[test]
    fn numbers_follow_the_gap_rule() {
        let got = kdl_to_canonical_json(
            "n 9007199254740991 9007199254740992 1.0 0.5 -0.0 #inf #-inf #nan 1e3",
        )
        .unwrap();
        assert_eq!(
            got,
            concat!(
                r#"{"kdl":2,"nodes":[{"args":[9007199254740991,{"$int":"9007199254740992"},"#,
                r#"1.0,0.5,{"$float":"-0"},{"$float":"inf"},{"$float":"-inf"},{"$float":"nan"},1000.0],"#,
                r#""name":"n"}]}"#,
                "\n"
            )
        );
    }

    #[test]
    fn strings_escape_minimally() {
        let got = kdl_to_canonical_json(r#"n "a\"b\\c\nd\u{1}é😀/""#).unwrap();
        assert_eq!(
            got,
            "{\"kdl\":2,\"nodes\":[{\"args\":[\"a\\\"b\\\\c\\u000ad\\u0001é😀/\"],\"name\":\"n\"}]}\n"
        );
    }

    #[test]
    fn json_reader_refuses_malformed_input() {
        for bad in [
            "",
            "{",
            "[1,]",
            "01",
            "1.",
            "\"\\x\"",
            "{\"a\":1,\"a\":2}",
            "{} x",
            "\"\u{1}\"",
        ] {
            assert!(
                matches!(parse_json(bad), Err(CanonicalError::Json { .. })),
                "{bad:?} should be refused"
            );
        }
        assert_eq!(
            parse_json(r#""\ud83d\ude00""#).unwrap(),
            Json::Str("😀".to_string())
        );
    }
}

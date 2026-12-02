//! KDL → XML export (#5906 §4.1). Fork addition (#5753 Packet B).
//!
//! The export is one way and lossy by design: XML has no argument list,
//! no scalar types and no annotation list, so this module writes a
//! documented convention in the `kdl` namespace and never reads XML
//! back. Its output is not a canonical form; hash the canonical JSON
//! instead.
//!
//! The mapping:
//!
//! - The document is `<kdl:document xmlns:kdl="…" kdl:version="2">`.
//! - A node is an element named after the node. A name that is not a
//!   valid XML name is escaped with [`escape_xml_name`] (`_xHHHH_` per
//!   offending character), reversible with [`unescape_xml_name`].
//! - A node's type annotation is the `kdl:type` attribute.
//! - Each argument is a `<kdl:arg>` child, in order, carrying
//!   `kdl:value-type` (`string`, `int`, `float`, `bool`, `null`) and
//!   `kdl:type` when annotated. The value is the element's text.
//! - A property whose key is an XML name and whose value is an
//!   unannotated string is the attribute `kdl:prop-<key>`. Any other
//!   property is a `<kdl:prop name="…">` child after the arguments,
//!   with `kdl:value-type`, `kdl:type` for a value annotation and
//!   `kdl:key-type` for a key annotation. Properties are written in key
//!   order.
//! - Children follow as elements, in order. A children block's
//!   annotation is the `kdl:children-type` attribute.
//! - Several annotations in one slot (the fork extension) are joined
//!   with [`ANNOTATION_SEPARATOR`]. An annotation that contains the
//!   separator is refused, so a consumer that splits never misreads one.
//! - Floats are written as canonical JSON writes them; `-0`, `inf`,
//!   `-inf` and `nan` are text. Integers are exact decimal text at any
//!   magnitude.
//!
//! Known lossy edges (each has a test in `tests/fork_xml.rs`): the
//! argument/property split lives only in the `kdl` namespace; numbers
//! are text; escaped names are reversible only by this scheme; an empty
//! children block `{}` reads like no block; and a string holding a
//! character XML 1.0 cannot carry (`U+0000`–`U+0008`, `U+000B`,
//! `U+000C`, `U+000E`–`U+001F`, `U+FFFE`, `U+FFFF`) is refused.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Write as _};

use crate::{KdlDocument, KdlEntry, KdlError, KdlIdentifier, KdlNode, KdlValue};

/// The namespace the export's own elements and attributes live in.
pub const KDL_XML_NAMESPACE: &str = "urn:x-developing-today:kdl-xml:1";

/// Joins several annotations in one `kdl:type`-style attribute.
pub const ANNOTATION_SEPARATOR: char = ',';

/// Why a document could not be exported to XML.
#[derive(Debug)]
pub enum XmlExportError {
    /// The KDL text did not parse.
    Parse(KdlError),
    /// An annotation contains [`ANNOTATION_SEPARATOR`].
    AnnotationSeparator {
        /// Where, as a node path such as `/a[0]/b[2]`.
        path: String,
        /// The annotation as written.
        annotation: String,
    },
    /// A string holds a character XML 1.0 cannot represent.
    UnrepresentableChar {
        /// Where, as a node path.
        path: String,
        /// The character's code point.
        code_point: u32,
    },
    /// A node has the same property key twice.
    DuplicateProperty {
        /// Where, as a node path.
        path: String,
        /// The repeated key.
        key: String,
    },
}

impl Display for XmlExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(_) => write!(f, "the KDL did not parse"),
            Self::AnnotationSeparator { path, annotation } => write!(
                f,
                "{path}: annotation {annotation:?} contains the separator {ANNOTATION_SEPARATOR:?}"
            ),
            Self::UnrepresentableChar { path, code_point } => {
                write!(f, "{path}: U+{code_point:04X} cannot be written in XML 1.0")
            }
            Self::DuplicateProperty { path, key } => {
                write!(f, "{path}: property {key:?} appears more than once")
            }
        }
    }
}

impl std::error::Error for XmlExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Parse(e) => Some(e),
            _ => None,
        }
    }
}

impl From<KdlError> for XmlExportError {
    fn from(e: KdlError) -> Self {
        Self::Parse(e)
    }
}

/// Parses KDL 2.0 text and exports it as XML.
pub fn kdl_to_xml(src: &str) -> Result<String, XmlExportError> {
    KdlDocument::parse_v2(src)?.to_xml()
}

impl KdlDocument {
    /// This document as XML under the #5906 §4.1 convention, with the
    /// XML declaration and a trailing newline. Refuses, with no output,
    /// what the convention cannot carry.
    pub fn to_xml(&self) -> Result<String, XmlExportError> {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = write!(
            out,
            "<kdl:document xmlns:kdl=\"{KDL_XML_NAMESPACE}\" kdl:version=\"2\""
        );
        if self.nodes().is_empty() {
            out.push_str("/>\n");
            return Ok(out);
        }
        out.push('>');
        for (i, node) in self.nodes().iter().enumerate() {
            let path = format!("/{}[{i}]", node.name().value());
            write_node(&mut out, node, &path)?;
        }
        out.push_str("</kdl:document>\n");
        Ok(out)
    }
}

fn write_node(out: &mut String, n: &KdlNode, path: &str) -> Result<(), XmlExportError> {
    let tag = escape_xml_name(n.name().value());
    let _ = write!(out, "<{tag}");
    write_annotation_attr(out, "kdl:type", n.annotations(), path)?;
    write_annotation_attr(out, "kdl:children-type", n.children_annotations(), path)?;

    let mut args = Vec::new();
    let mut props: BTreeMap<&str, &KdlEntry> = BTreeMap::new();
    for e in n.entries() {
        match e.name() {
            None => args.push(e),
            Some(key) => {
                if props.insert(key.value(), e).is_some() {
                    return Err(XmlExportError::DuplicateProperty {
                        path: path.to_string(),
                        key: key.value().to_string(),
                    });
                }
            }
        }
    }
    let mut prop_elements = Vec::new();
    for (key, e) in &props {
        let plain = e.annotations().is_empty()
            && e.key_annotations().is_empty()
            && matches!(e.value(), KdlValue::String(_))
            && is_attr_key(key);
        match e.value() {
            KdlValue::String(s) if plain => {
                let _ = write!(out, " kdl:prop-{key}=\"");
                escape_text(out, s, true, path)?;
                out.push('"');
            }
            _ => prop_elements.push((*key, *e)),
        }
    }

    let children = n.children().map(|c| c.nodes()).unwrap_or(&[]);
    if args.is_empty() && prop_elements.is_empty() && children.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    for e in args {
        out.push_str("<kdl:arg");
        write_value(out, e, path)?;
        out.push_str("</kdl:arg>");
    }
    for (key, e) in prop_elements {
        out.push_str("<kdl:prop name=\"");
        escape_text(out, key, true, path)?;
        out.push('"');
        write_annotation_attr(out, "kdl:key-type", e.key_annotations(), path)?;
        write_value(out, e, path)?;
        out.push_str("</kdl:prop>");
    }
    for (i, child) in children.iter().enumerate() {
        let child_path = format!("{path}/{}[{i}]", child.name().value());
        write_node(out, child, &child_path)?;
    }
    let _ = write!(out, "</{tag}>");
    Ok(())
}

/// Writes ` kdl:value-type="…"`, the value annotation, `>` and the text.
fn write_value(out: &mut String, e: &KdlEntry, path: &str) -> Result<(), XmlExportError> {
    let (kind, text) = match e.value() {
        KdlValue::String(s) => ("string", s.clone()),
        KdlValue::Integer(i) => ("int", i.to_string()),
        KdlValue::Float(x) => ("float", format_float(*x)),
        KdlValue::Bool(b) => ("bool", b.to_string()),
        KdlValue::Null => ("null", String::new()),
    };
    let _ = write!(out, " kdl:value-type=\"{kind}\"");
    write_annotation_attr(out, "kdl:type", e.annotations(), path)?;
    out.push('>');
    escape_text(out, &text, false, path)
}

fn write_annotation_attr(
    out: &mut String,
    attr: &str,
    anns: &[KdlIdentifier],
    path: &str,
) -> Result<(), XmlExportError> {
    if anns.is_empty() {
        return Ok(());
    }
    let _ = write!(out, " {attr}=\"");
    for (i, a) in anns.iter().enumerate() {
        if a.value().contains(ANNOTATION_SEPARATOR) {
            return Err(XmlExportError::AnnotationSeparator {
                path: path.to_string(),
                annotation: a.value().to_string(),
            });
        }
        if i > 0 {
            out.push(ANNOTATION_SEPARATOR);
        }
        escape_text(out, a.value(), true, path)?;
    }
    out.push('"');
    Ok(())
}

/// Float text, matching the canonical JSON writer, with the four
/// values JSON cannot hold spelled out.
fn format_float(x: f64) -> String {
    if x.is_nan() {
        "nan".into()
    } else if x == f64::INFINITY {
        "inf".into()
    } else if x == f64::NEG_INFINITY {
        "-inf".into()
    } else if x == 0.0 && x.is_sign_negative() {
        "-0".into()
    } else {
        let s = format!("{x:?}");
        if s.contains(['.', 'e', 'E']) {
            s
        } else {
            format!("{s}.0")
        }
    }
}

fn is_xml_char(c: char) -> bool {
    matches!(c as u32,
        0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

/// Escapes text for an element body or a double-quoted attribute.
/// Carriage returns (and, in attributes, tabs and newlines) become
/// character references so an XML parser's normalisation keeps them.
fn escape_text(out: &mut String, s: &str, attr: bool, path: &str) -> Result<(), XmlExportError> {
    for c in s.chars() {
        if !is_xml_char(c) {
            return Err(XmlExportError::UnrepresentableChar {
                path: path.to_string(),
                code_point: c as u32,
            });
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            '\n' if attr => out.push_str("&#xA;"),
            '\t' if attr => out.push_str("&#x9;"),
            c => out.push(c),
        }
    }
    Ok(())
}

fn is_name_start(c: char) -> bool {
    matches!(c as u32,
        0x41..=0x5A | 0x5F | 0x61..=0x7A | 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x2FF
        | 0x370..=0x37D | 0x37F..=0x1FFF | 0x200C..=0x200D | 0x2070..=0x218F
        | 0x2C00..=0x2FEF | 0x3001..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFFD
        | 0x10000..=0xEFFFF)
}

fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c as u32, 0x2D | 0x2E | 0x30..=0x39 | 0xB7 | 0x300..=0x36F | 0x203F..=0x2040)
}

/// A property key that can follow `kdl:prop-` in an attribute name and
/// cannot be mistaken for an escape.
fn is_attr_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(is_name_char) && !key.contains("_x")
}

/// Escapes a KDL node name into an XML element name (no colon, so it is
/// also a namespace-safe local name). Each character that may not stand
/// where it is becomes `_xHHHH_` (or `_xHHHHHH_` past `U+FFFF`); a `_`
/// that is followed by `x` is escaped too, so every `_x` in the output
/// begins an escape. A name starting with `xml` in any case has its
/// first character escaped, since XML reserves those names, and the
/// empty name is `_x_`.
pub fn escape_xml_name(name: &str) -> String {
    if name.is_empty() {
        return "_x_".to_string();
    }
    let reserved = name.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("xml"));
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    let mut first = true;
    while let Some(c) = chars.next() {
        let allowed = if first {
            is_name_start(c) && !reserved
        } else {
            is_name_char(c)
        };
        let escape = !allowed || (c == '_' && chars.peek() == Some(&'x'));
        if escape {
            let cp = c as u32;
            if cp > 0xFFFF {
                let _ = write!(out, "_x{cp:06X}_");
            } else {
                let _ = write!(out, "_x{cp:04X}_");
            }
        } else {
            out.push(c);
        }
        first = false;
    }
    out
}

/// Reverses [`escape_xml_name`]. Returns `None` for text that this
/// scheme could not have produced.
pub fn unescape_xml_name(name: &str) -> Option<String> {
    if name == "_x_" {
        return Some(String::new());
    }
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 2..];
        let end = tail.find('_')?;
        let hex = &tail[..end];
        if !(hex.len() == 4 || hex.len() == 6) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_escape_and_reverse() {
        for name in [
            "node",
            "",
            "_x",
            "a_xb",
            "xmlish",
            "XMLx",
            "1st",
            "éé",
            "x\u{e9}",
            "with space",
            "a:b",
            "é",
            "-dash",
            "a.b-c",
            "\u{1F600}",
            "_",
            "x",
        ] {
            let esc = escape_xml_name(name);
            assert!(!esc.is_empty());
            let mut cs = esc.chars();
            assert!(is_name_start(cs.next().unwrap()), "{esc}");
            assert!(cs.all(is_name_char), "{esc}");
            assert!(!esc.to_ascii_lowercase().starts_with("xml"), "{esc}");
            assert_eq!(unescape_xml_name(&esc).as_deref(), Some(name), "{esc}");
        }
        assert_eq!(escape_xml_name("1st"), "_x0031_st");
        assert_eq!(escape_xml_name("a:b"), "a_x003A_b");
        assert_eq!(escape_xml_name("xmlish"), "_x0078_mlish");
        assert_eq!(unescape_xml_name("a_x12_b"), None);
    }

    #[test]
    fn floats_match_the_canonical_spelling() {
        assert_eq!(format_float(1.0), "1.0");
        assert_eq!(format_float(-0.0), "-0");
        assert_eq!(format_float(f64::NAN), "nan");
        assert_eq!(format_float(1e300), "1e300");
    }
}

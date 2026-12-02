//! The annotation payload convention and its triple decomposition
//! (#5753 decision record Q1.2–Q1.3, Q2). Fork addition (#5753
//! Packet B).
//!
//! The parser keeps an annotation as one opaque identifier. Structure
//! is a convention read here, by the converter, never by the grammar:
//!
//! ```text
//! payload  := path ( "#" segment )*
//! path     := name ( ":" name )*          ; namespace path
//! segment  := [ key ":" ] value           ; keyed or positional parameter
//! ```
//!
//! [`AnnotationPayload::parse`] never fails: every identifier has a
//! reading, empty path segments are kept, and the raw text is always
//! carried, so decomposition is additive and re-rendering is exact.
//!
//! [`annotation_triples`] turns the annotations on one part of a
//! statement into triples hanging off that statement's node; who mints
//! node identifiers is the caller's business (the #5907 record gives
//! statements minted IDs). [`declaration_triples`] gives the `kdlx`
//! declaration's document metadata, which emits no statement triples.

use crate::{KdlDocument, KdlIdentifier};

/// One parameter of a payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayloadParam {
    /// The key, for `key:value`; `None` for a positional parameter.
    pub key: Option<String>,
    /// The value text.
    pub value: String,
}

/// An annotation identifier read under the payload convention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationPayload {
    /// The identifier exactly as written.
    pub raw: String,
    /// The path: namespace segments, then the name last. Never empty;
    /// segments may be empty strings.
    pub path: Vec<String>,
    /// The parameters after each `#`, in order.
    pub params: Vec<PayloadParam>,
}

impl AnnotationPayload {
    /// Reads `raw` under the convention.
    pub fn parse(raw: &str) -> Self {
        let mut pieces = raw.split('#');
        let path = pieces
            .next()
            .unwrap_or_default()
            .split(':')
            .map(str::to_string)
            .collect();
        let params = pieces
            .map(|segment| match segment.split_once(':') {
                Some((key, value)) => PayloadParam {
                    key: Some(key.to_string()),
                    value: value.to_string(),
                },
                None => PayloadParam {
                    key: None,
                    value: segment.to_string(),
                },
            })
            .collect();
        AnnotationPayload {
            raw: raw.to_string(),
            path,
            params,
        }
    }

    /// The last path segment.
    pub fn name(&self) -> &str {
        self.path.last().map(String::as_str).unwrap_or_default()
    }

    /// The path segments before the name, outermost first.
    pub fn namespaces(&self) -> &[String] {
        &self.path[..self.path.len().saturating_sub(1)]
    }

    /// Writes the payload back from its path and parameters. Equal to
    /// [`raw`](Self::raw) for every input: the reading loses nothing.
    pub fn render(&self) -> String {
        let mut out = self.path.join(":");
        for p in &self.params {
            out.push('#');
            if let Some(key) = &p.key {
                out.push_str(key);
                out.push(':');
            }
            out.push_str(&p.value);
        }
        out
    }

    /// Whether the payload is a bare name, identical to a spec type
    /// hint.
    pub fn is_bare(&self) -> bool {
        self.path.len() == 1 && self.params.is_empty()
    }
}

impl KdlIdentifier {
    /// This identifier read as an annotation payload.
    pub fn payload(&self) -> AnnotationPayload {
        AnnotationPayload::parse(self.value())
    }
}

/// The object of a triple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TripleObject<N> {
    /// A node the caller identifies.
    Node(N),
    /// A text literal.
    Text(String),
    /// An integer literal (positions and versions).
    Int(i128),
}

/// One triple. Predicates are the Q1/Q2 vocabulary names; a keyed
/// parameter's predicate is `param:<key>`, derived from the data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Triple<N> {
    /// The subject node.
    pub subject: N,
    /// The predicate name.
    pub predicate: String,
    /// The object.
    pub object: TripleObject<N>,
}

fn triple<N>(subject: N, predicate: impl Into<String>, object: TripleObject<N>) -> Triple<N> {
    Triple {
        subject,
        predicate: predicate.into(),
        object,
    }
}

/// The triples for the annotations on one part of a statement, in
/// source order, hanging off `statement`. `mint` is called once per
/// annotation occurrence, and once per positional parameter when a
/// payload has more than one, for a fresh node.
///
/// For each occurrence `A` at position `i`: `(S, annotation, A)`,
/// `(A, position, i)`, `(A, name, <name>)`, one `(A, namespace, <seg>)`
/// per namespace segment outermost first, the parameters, and always
/// `(A, payload, <raw>)`. A single positional parameter is
/// `(A, param, <value>)`; with several, each is a node `P` with
/// `(A, param, P)`, `(P, param-position, j)` and `(P, value, <value>)`.
/// A keyed parameter is `(A, param:<key>, <value>)`.
pub fn annotation_triples<N: Clone>(
    statement: &N,
    annotations: &[KdlIdentifier],
    mut mint: impl FnMut() -> N,
) -> Vec<Triple<N>> {
    let mut out = Vec::new();
    for (i, ann) in annotations.iter().enumerate() {
        let p = ann.payload();
        let a = mint();
        out.push(triple(
            statement.clone(),
            "annotation",
            TripleObject::Node(a.clone()),
        ));
        out.push(triple(a.clone(), "position", TripleObject::Int(i as i128)));
        out.push(triple(
            a.clone(),
            "name",
            TripleObject::Text(p.name().to_string()),
        ));
        for ns in p.namespaces() {
            out.push(triple(
                a.clone(),
                "namespace",
                TripleObject::Text(ns.clone()),
            ));
        }
        let positional = p.params.iter().filter(|q| q.key.is_none()).count();
        let mut position = 0;
        for param in &p.params {
            match &param.key {
                Some(key) => out.push(triple(
                    a.clone(),
                    format!("param:{key}"),
                    TripleObject::Text(param.value.clone()),
                )),
                None if positional == 1 => out.push(triple(
                    a.clone(),
                    "param",
                    TripleObject::Text(param.value.clone()),
                )),
                None => {
                    let node = mint();
                    out.push(triple(a.clone(), "param", TripleObject::Node(node.clone())));
                    out.push(triple(
                        node.clone(),
                        "param-position",
                        TripleObject::Int(position),
                    ));
                    out.push(triple(
                        node,
                        "value",
                        TripleObject::Text(param.value.clone()),
                    ));
                    position += 1;
                }
            }
        }
        out.push(triple(a, "payload", TripleObject::Text(p.raw)));
    }
    out
}

/// The document metadata a `kdlx` declaration carries:
/// `(doc, kdlx-version, v)` (when the version is an integer) and one `(doc, extension, <token>)` per
/// token, in the declared order. Empty when the document declares
/// nothing.
pub fn declaration_triples<N: Clone>(doc_node: &N, doc: &KdlDocument) -> Vec<Triple<N>> {
    let Some(decl) = doc.kdlx_declaration() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(version) = decl.version {
        out.push(triple(
            doc_node.clone(),
            "kdlx-version",
            TripleObject::Int(version),
        ));
    }
    for token in decl.extensions {
        out.push(triple(
            doc_node.clone(),
            "extension",
            TripleObject::Text(token),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convention_reads_the_record_examples() {
        let p = AnnotationPayload::parse("object#book#author:BrianGriffin");
        assert_eq!(p.path, ["object"]);
        assert_eq!(p.name(), "object");
        assert_eq!(
            p.params,
            [
                PayloadParam {
                    key: None,
                    value: "book".into()
                },
                PayloadParam {
                    key: Some("author".into()),
                    value: "BrianGriffin".into()
                },
            ]
        );
        let p = AnnotationPayload::parse("document:object");
        assert_eq!(p.namespaces(), ["document"]);
        assert_eq!(p.name(), "object");
        let p = AnnotationPayload::parse("yes:yes:no:::bool");
        assert_eq!(p.path, ["yes", "yes", "no", "", "", "bool"]);
        assert!(AnnotationPayload::parse("u8").is_bare());
        let p = AnnotationPayload::parse("");
        assert_eq!(p.path, [""]);
        assert_eq!(p.name(), "");
        let p = AnnotationPayload::parse("a#k:v:w#");
        assert_eq!(
            p.params,
            [
                PayloadParam {
                    key: Some("k".into()),
                    value: "v:w".into()
                },
                PayloadParam {
                    key: None,
                    value: String::new()
                },
            ]
        );
    }
}

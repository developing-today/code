//! Pure app operations. File paths, network addresses as commands, and
//! authority to mutate a collection are deliberately absent from this API.

use std::borrow::Cow;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    MAX_HEADER, Objects, canonical, digest, file, inventory, link, property, query, validate,
};

/// A host may accept a batch only in an authorized collection.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Ordered writes. A `$0` reference names the first result.
    pub operations: Vec<Operation>,
}

/// An app proposal, serializable with the same wire format accepted by `id graph`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Create the same named node on any device with this namespace and name.
    Node {
        /// Identity domain chosen by the app. A namespace confers no authority.
        namespace: String,
        /// Stable local name within the namespace.
        name: String,
    },
    /// Supply UTF-8 content for the host to store.
    Document {
        /// Display name.
        label: String,
        /// Exact source bytes encoded as UTF-8.
        text: String,
        /// Portable file format.
        format: String,
    },
    /// Describe existing bytes without supplying them.
    Ref {
        /// Raw BLAKE3 content ID.
        hash: String,
        /// Expected number of bytes.
        size: u64,
        /// Display name.
        label: String,
        /// Inert source labels.
        #[serde(default)]
        sources: Vec<String>,
        /// Portable file format.
        format: String,
    },
    /// Connect two descriptors, including other links.
    Link {
        /// Source descriptor or prior result.
        from: String,
        /// Relationship type.
        relation: String,
        /// Target descriptor or prior result.
        to: String,
        /// Optional annotation, empty when absent.
        #[serde(default)]
        note: String,
        /// Canonicalize both orientations to one ID.
        #[serde(default)]
        undirected: bool,
    },
    /// Make an independently addressable assertion about a descriptor.
    Property {
        /// Descriptor or prior result being described.
        subject: String,
        /// Assertion name.
        key: String,
        /// String, safe integer or boolean.
        value: Value,
    },
}

const NODE_TYPE: &str = "id.graph.node.v1";

/// Produce a portable JSON document and its descriptor for a named node.
///
/// Other apps can read the document using existing file and graph-pack APIs.
/// Attach mutable facts as separate assertions or links to preserve the ID.
pub fn node(namespace: &str, name: &str) -> Result<(Value, Vec<u8>)> {
    for part in [namespace, name] {
        ensure!(
            (1..=256).contains(&part.len())
                && part.trim() == part
                && !part.chars().any(char::is_control),
            "expected trimmed node namespace and name of 1..256 bytes without controls"
        );
    }
    let bytes = canonical(&json!({"type":NODE_TYPE,"namespace":namespace,"name":name}))?;
    let descriptor = file(
        &super::cid(&bytes),
        bytes.len() as u64,
        name,
        &[format!("{NODE_TYPE}/{namespace}")],
        "json",
    )?;
    Ok((descriptor, bytes))
}

/// Recognize the full deterministic descriptor, even on a reference-only replica.
/// A source label alone cannot identify a node or prove ownership.
#[must_use]
pub fn node_namespace(obj: &Value) -> Option<&str> {
    let [source] = obj.get("sources")?.as_array()?.as_slice() else {
        return None;
    };
    let namespace = source
        .as_str()?
        .strip_prefix(NODE_TYPE)?
        .strip_prefix('/')?;
    let (descriptor, _) = node(namespace, obj.get("label")?.as_str()?).ok()?;
    (&descriptor == obj).then_some(namespace)
}

fn resolve<'a>(name: &'a str, results: &'a [String]) -> Result<&'a str> {
    if let Some(index) = name.strip_prefix('$') {
        let i: usize = index.parse().context("invalid result reference")?;
        ensure!(i.to_string() == index, "noncanonical result reference");
        return results
            .get(i)
            .map(String::as_str)
            .context("unknown prior operation");
    }
    digest(name)?;
    Ok(name)
}

impl Plan {
    /// Evaluate this plan against a caller-owned snapshot without effects.
    /// Every descriptor dependency must resolve before any result is returned.
    pub fn preview(&self, mut objects: Objects) -> Result<(Objects, Vec<String>)> {
        inventory(&objects)?;
        let (writes, ids) = self.build()?;
        objects.extend(writes);
        inventory(&objects)?;
        Ok((objects, ids))
    }

    /// Documents supplied by the app, never paths to read on its behalf.
    /// To stage all content including generated nodes, use [`Self::payloads`].
    pub fn documents(&self) -> impl Iterator<Item = &[u8]> {
        self.operations.iter().filter_map(|op| match op {
            Operation::Document { text, .. } => Some(text.as_bytes()),
            _ => None,
        })
    }

    /// Source payloads in operation order, including generated node documents.
    /// Call [`Self::build`] before staging to validate the complete proposal.
    pub fn payloads(&self) -> impl Iterator<Item = Result<Cow<'_, [u8]>>> {
        self.operations.iter().filter_map(|op| match op {
            Operation::Document { text, .. } => Some(Ok(Cow::Borrowed(text.as_bytes()))),
            Operation::Node { namespace, name } => {
                Some(node(namespace, name).map(|(_, bytes)| Cow::Owned(bytes)))
            }
            _ => None,
        })
    }

    /// Build the proposed descriptors in order. A reference such as `$0`
    /// names an earlier result. The host still checks the dependency closure
    /// before committing the batch.
    pub fn build(&self) -> Result<(Objects, Vec<String>)> {
        ensure!(self.operations.len() <= 1024, "too many graph operations");
        let mut writes = Objects::new();
        let mut ids = Vec::new();
        for operation in &self.operations {
            let object = match operation {
                Operation::Node { namespace, name } => node(namespace, name)?.0,
                Operation::Document {
                    label,
                    text,
                    format,
                } => {
                    ensure!(text.len() <= 1 << 20, "app document exceeds 1 MiB");
                    ensure!(
                        matches!(format.as_str(), "text" | "json"),
                        "expected text or json"
                    );
                    if format == "json" {
                        crate::json_unique::parse_json_without_duplicate_keys(text)?;
                    }
                    file(
                        &super::cid(text.as_bytes()),
                        text.len() as u64,
                        label,
                        &[],
                        format,
                    )?
                }
                Operation::Ref {
                    hash,
                    size,
                    label,
                    sources,
                    format,
                } => file(hash, *size, label, sources, format)?,
                Operation::Link {
                    from,
                    relation,
                    to,
                    note,
                    undirected,
                } => link(
                    resolve(from, &ids)?,
                    relation,
                    resolve(to, &ids)?,
                    note,
                    *undirected,
                )?,
                Operation::Property {
                    subject,
                    key,
                    value,
                } => property(resolve(subject, &ids)?, key, value.clone())?,
            };
            let id = validate(&object)?;
            writes.insert(id.clone(), object);
            ids.push(id);
        }
        Ok((writes, ids))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluation {
    #[serde(default)]
    objects: Objects,
    #[serde(default)]
    operations: Vec<Operation>,
    #[serde(default)]
    query: Option<Value>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    path: Option<super::path::PathQuery>,
}

/// Apply proposals to the supplied snapshot without I/O.
///
/// IDs in the input
/// must already form a valid closed inventory. Supply a structured `query`
/// or a MATCH `pattern` for rows, or `path` for a shortest route. Path endpoints
/// may name operations in this batch using the same `$0` reference syntax.
pub fn evaluate(input: &Value) -> Result<Value> {
    ensure!(
        input.is_object() && canonical(input)?.len() <= MAX_HEADER,
        "bad evaluation input"
    );
    ensure!(
        input.get("pattern").is_none()
            || (input["pattern"].is_string() && input.get("query").is_none()),
        "supply a MATCH pattern or a structured query"
    );
    ensure!(
        input.get("path").is_none()
            || (input["path"].is_object()
                && input.get("query").is_none()
                && input.get("pattern").is_none()),
        "supply only one graph query, pattern or path"
    );
    let Evaluation {
        objects,
        operations,
        query,
        pattern,
        path,
    } = Evaluation::deserialize(input)?;
    let query = match pattern {
        Some(pattern) => Some(super::syntax::parse(&pattern)?),
        None => query,
    };
    let (objects, ids) = Plan { operations }.preview(objects)?;
    let rows = query
        .as_ref()
        .map(|request| query::query(&objects, request))
        .transpose()?;
    let route = path
        .map(|mut request| -> Result<Value> {
            request.from = resolve(&request.from, &ids)?.to_owned();
            request.to = resolve(&request.to, &ids)?.to_owned();
            request.search(&objects)
        })
        .transpose()?;
    let mut result = json!({"objects":objects,"ids":ids});
    if let Some(path) = route {
        result["path"] = path;
    }
    if let Some(rows) = rows {
        result["rows"] = rows;
    }
    Ok(result)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::portable_graph::cid;

    #[test]
    fn test_named_node_document_and_descriptor() -> Result<()> {
        // Oracle: literal canonical JSON bytes, ordinary file constructor and
        // the host's payload stream must all describe the same object.
        let bytes = br#"{"name":"Ada","namespace":"lab","type":"id.graph.node.v1"}"#;
        let expected = file(
            &cid(bytes),
            bytes.len() as u64,
            "Ada",
            &["id.graph.node.v1/lab".into()],
            "json",
        )?;
        let (mut descriptor, payload) = node("lab", "Ada")?;
        assert_eq!(payload.as_slice(), bytes.as_slice());
        assert_eq!(descriptor, expected);
        assert_eq!(node_namespace(&descriptor), Some("lab"));
        assert_ne!(node("other", "Ada")?.0, descriptor);
        descriptor["hash"] = json!(cid(b"forged"));
        assert_eq!(node_namespace(&descriptor), None);
        let plan = Plan {
            operations: vec![
                Operation::Node {
                    namespace: "lab".into(),
                    name: "Ada".into(),
                },
                Operation::Document {
                    label: "note".into(),
                    text: "abc".into(),
                    format: "text".into(),
                },
            ],
        };
        let staged = plan.payloads().collect::<Result<Vec<_>>>()?;
        assert_eq!(staged.len(), 2);
        assert_eq!(staged[0].as_ref(), bytes.as_slice());
        assert_eq!(staged[1].as_ref(), b"abc");
        assert_eq!(
            plan.documents().collect::<Vec<_>>(),
            vec![b"abc".as_slice()]
        );
        for part in ["", " lab", "Ada ", "a\nb", "a\0b", &"é".repeat(129)] {
            assert!(node(part, "Ada").is_err());
            assert!(node("lab", part).is_err());
        }
        assert!(node("lab", &"é".repeat(128)).is_ok());
        Ok(())
    }

    #[test]
    fn test_cycles_through_links_and_annotations() -> Result<()> {
        // Oracle: two reciprocal friendships and two reciprocal links
        // between those friendships. Only Ada's direction has the annotated
        // rating. Replaying the same batch preserves both cycles and all IDs.
        let mut batch = json!({
            "operations":[
                {"op":"node","namespace":"lab","name":"Ada"},
                {"op":"node","namespace":"lab","name":"Bo"},
                {"op":"link","from":"$0","relation":"knows","to":"$1"},
                {"op":"link","from":"$1","relation":"knows","to":"$0"},
                {"op":"link","from":"$2","relation":"paired","to":"$3"},
                {"op":"link","from":"$3","relation":"paired","to":"$2"},
                {"op":"property","subject":"$2","key":"rating","value":3},
                {"op":"property","subject":"$6","key":"reviewed","value":true},
                {"op":"link","from":"$4","relation":"evidence","to":"$6"},
                {"op":"property","subject":"$0","key":"team","value":"lab"}
            ],
            "pattern":"MATCH (a)-[e:knows]->(b)-[f:knows]->(a), (e)-[g:paired]->(f)-[h:paired]->(e), (g)-[j:evidence]->(p) WHERE a.team='lab' AND e.rating=3 AND p.reviewed=true RETURN a,b,e,f,g,h,p"
        });
        let result = evaluate(&batch)?;
        let ids = &result["ids"];
        assert_eq!(ids[0], validate(&node("lab", "Ada")?.0)?);
        assert_eq!(
            result["rows"],
            json!([{"a":ids[0],"b":ids[1],"e":ids[2],"f":ids[3],
                    "g":ids[4],"h":ids[5],"p":ids[6]}])
        );
        batch["objects"] = result["objects"].clone();
        assert_eq!(evaluate(&batch)?, result);
        batch["query"] = super::super::syntax::parse(batch["pattern"].as_str().unwrap())?;
        assert!(evaluate(&batch).is_err());
        batch.as_object_mut().unwrap().remove("pattern");
        assert_eq!(evaluate(&batch)?, result);
        Ok(())
    }

    #[test]
    fn typed_plan_matches_wire_evaluation() -> Result<()> {
        // Oracle: typed app, JSON app and descriptor constructors agree on IDs.
        let plan = Plan {
            operations: vec![
                Operation::Document {
                    label: "note".into(),
                    text: "hello".into(),
                    format: "text".into(),
                },
                Operation::Property {
                    subject: "$0".into(),
                    key: "public".into(),
                    value: json!(false),
                },
            ],
        };
        let (objects, ids) = plan.preview(Objects::new())?;
        let file_id = validate(&file(&cid(b"hello"), 5, "note", &[], "text")?)?;
        let flag_id = validate(&property(&file_id, "public", json!(false))?)?;
        assert_eq!(ids, [file_id, flag_id]);
        let wire = serde_json::to_value(&plan)?;
        assert_eq!(evaluate(&wire)?, json!({"objects":objects,"ids":ids}));
        assert_eq!(plan.preview(objects.clone())?, (objects, ids));
        Ok(())
    }

    #[test]
    fn test_replay_and_backward_references() {
        // Oracle: replay identical app data, then inspect the assertion subject.
        let mut plan = json!({"operations":[
            {"op":"ref","hash":cid(b"abc"),"size":3,"format":"text","label":"sample"},
            {"op":"link","from":"$0","relation":"same","to":"$0"},
            {"op":"property","subject":"$1","key":"reviewed","value":true}
        ]});
        let result = evaluate(&plan).unwrap();
        assert_eq!(evaluate(&plan).unwrap(), result);
        let last = result["ids"][2].as_str().unwrap();
        assert_eq!(result["objects"][last]["subject"], result["ids"][1]);
        plan["operations"][1]["to"] = json!("$2");
        assert!(evaluate(&plan).is_err());
        assert!(evaluate(&json!({"operations":[],"store":"/"})).is_err());
    }
}

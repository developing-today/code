//! Pure app operations. File paths, network addresses as commands, and
//! authority to mutate a collection are deliberately absent from this API.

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
    /// Call build before staging these bytes to validate the complete plan.
    pub fn documents(&self) -> impl Iterator<Item = &[u8]> {
        self.operations.iter().filter_map(|op| match op {
            Operation::Document { text, .. } => Some(text.as_bytes()),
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
}

/// Apply proposals to the supplied snapshot without I/O. IDs in the input
/// must already form a valid closed inventory. The optional query sees
/// the new state and is evaluated only after the whole batch succeeds.
pub fn evaluate(input: &Value) -> Result<Value> {
    ensure!(
        input.is_object() && canonical(input)?.len() <= MAX_HEADER,
        "bad evaluation input"
    );
    let Evaluation {
        objects,
        operations,
        query,
    } = Evaluation::deserialize(input)?;
    let (objects, ids) = Plan { operations }.preview(objects)?;
    let rows = query
        .as_ref()
        .map(|request| query::query(&objects, request))
        .transpose()?;
    let mut result = json!({"objects":objects,"ids":ids});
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

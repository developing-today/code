//! Pure app operations. File paths, network addresses as commands, and
//! authority to mutate a collection are deliberately absent from this API.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    MAX_HEADER, Objects, canonical, digest, file, inventory, link, property, query, validate,
};

/// A host may accept a batch only in an authorized collection.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    operations: Vec<Operation>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Document {
        label: String,
        text: String,
        format: String,
    },
    Ref {
        hash: String,
        size: u64,
        label: String,
        #[serde(default)]
        sources: Vec<String>,
        format: String,
    },
    Link {
        from: String,
        relation: String,
        to: String,
        #[serde(default)]
        note: String,
        #[serde(default)]
        undirected: bool,
    },
    Property {
        subject: String,
        key: String,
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
        mut objects,
        operations,
        query,
    } = Evaluation::deserialize(input)?;
    inventory(&objects)?;
    let (writes, ids) = Plan { operations }.build()?;
    objects.extend(writes);
    inventory(&objects)?;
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

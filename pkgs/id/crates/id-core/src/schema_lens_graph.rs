//! Choosing and chaining schema lens plans between schema versions
//! (#22021, #23177).
//!
//! A [`SchemaPlan`](crate::schema_lens::SchemaPlan) maps one record
//! shape to another. Real schemas move through many versions, and a
//! reader on version 5 may meet a record written at version 2. A
//! [`LensGraph`] holds one declared plan per pair of schema ids and finds
//! the shortest chain of plans between any two of them, using each plan
//! forward or, since every step is reversible, backward:
//!
//! - **Deterministic paths.** [`LensGraph::path`] is a breadth-first
//!   search that visits neighbours in a fixed order, so every reader that
//!   holds the same plans picks the same chain. A chain is at most
//!   [`MAX_HOPS`] plans long.
//! - **One plan per pair.** A second, different plan for a pair already
//!   joined, in either direction, is refused as a conflict, so the graph
//!   never holds two answers for one translation. The same plan again is
//!   accepted and changes nothing.
//! - **Content-addressed plans.** [`plan_blob`] encodes a plan as its v1
//!   wire bytes named by its `plan_hash`, so any store or peer can serve
//!   it; [`plan_from_blob`] refuses bytes whose decoded plan does not
//!   hash to the name it was asked for.
//!
//! Pure and I/O-free.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::Value;

use crate::id_shape::ContentId;
use crate::schema_lens::{PlanWireError, SchemaPlan, SchemaPlanError};

/// The longest chain of plans a translation follows.
pub const MAX_HOPS: usize = 16;

/// Why a plan could not join the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    /// A plan must join two different schemas.
    SameSchema,
    /// The pair is already joined by a different plan.
    Conflict,
}

/// Why a record could not be translated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateError {
    /// No chain of at most [`MAX_HOPS`] plans joins the two schemas.
    NoPath,
    /// The plan at this position in the chain refused the record.
    Hop {
        /// The hop's position, from 0.
        index: usize,
        /// Why.
        error: SchemaPlanError,
    },
}

/// Why a plan blob was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlobError {
    /// The bytes are not a valid v1 plan.
    Wire(PlanWireError),
    /// The plan does not hash to the name it was fetched under.
    WrongName,
}

/// One step of a chain: a plan and the way to run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hop<'a> {
    /// The plan.
    pub plan: &'a SchemaPlan,
    /// Whether to run its inverse (the plan was declared the other way).
    pub reverse: bool,
}

/// Declared plans between schema versions.
#[derive(Debug, Clone, Default)]
pub struct LensGraph {
    /// Plans by `(from, to)` in their declared direction.
    plans: BTreeMap<(String, String), SchemaPlan>,
    /// Neighbours of each schema, in either direction.
    neighbours: BTreeMap<String, BTreeSet<String>>,
}

impl LensGraph {
    /// No plans.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many plans the graph holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.plans.len()
    }

    /// Whether the graph holds no plan.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.plans.is_empty()
    }

    /// Declares `plan` as the translation from `from` to `to`.
    ///
    /// # Errors
    ///
    /// [`GraphError::SameSchema`], or [`GraphError::Conflict`] when the
    /// pair is joined by a different plan in either direction.
    pub fn insert(
        &mut self,
        from: &ContentId,
        to: &ContentId,
        plan: SchemaPlan,
    ) -> Result<(), GraphError> {
        let (from, to) = (from.to_string(), to.to_string());
        if from == to {
            return Err(GraphError::SameSchema);
        }
        if self.plans.contains_key(&(to.clone(), from.clone())) {
            return Err(GraphError::Conflict);
        }
        if let Some(held) = self.plans.get(&(from.clone(), to.clone())) {
            return if *held == plan {
                Ok(())
            } else {
                Err(GraphError::Conflict)
            };
        }
        self.neighbours
            .entry(from.clone())
            .or_default()
            .insert(to.clone());
        self.neighbours
            .entry(to.clone())
            .or_default()
            .insert(from.clone());
        self.plans.insert((from, to), plan);
        Ok(())
    }

    /// The shortest chain from `from` to `to`, empty when they are the
    /// same schema, or `None` when no chain of at most [`MAX_HOPS`] plans
    /// joins them.
    #[must_use]
    pub fn path(&self, from: &ContentId, to: &ContentId) -> Option<Vec<Hop<'_>>> {
        let (start, goal) = (from.to_string(), to.to_string());
        if start == goal {
            return Some(Vec::new());
        }
        let mut came_from: BTreeMap<&str, &str> = BTreeMap::new();
        let mut depth: BTreeMap<&str, usize> = BTreeMap::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        let (start_key, _) = self.neighbours.get_key_value(&start)?;
        depth.insert(start_key, 0);
        queue.push_back(start_key);
        while let Some(node) = queue.pop_front() {
            let reached = depth.get(node).copied().unwrap_or(0);
            if reached >= MAX_HOPS {
                continue;
            }
            for next in self.neighbours.get(node).into_iter().flatten() {
                if depth.contains_key(next.as_str()) {
                    continue;
                }
                depth.insert(next, reached + 1);
                came_from.insert(next, node);
                if *next == goal {
                    return Some(self.hops(&came_from, start_key, next));
                }
                queue.push_back(next);
            }
        }
        None
    }

    fn hops<'a>(
        &'a self,
        came_from: &BTreeMap<&str, &str>,
        start: &str,
        goal: &str,
    ) -> Vec<Hop<'a>> {
        let mut nodes = vec![goal];
        let mut node = goal;
        while node != start {
            let Some(previous) = came_from.get(node) else {
                break;
            };
            nodes.push(previous);
            node = previous;
        }
        nodes.reverse();
        nodes
            .windows(2)
            .filter_map(|pair| {
                let [a, b] = pair else {
                    return None;
                };
                let (a, b) = ((*a).to_owned(), (*b).to_owned());
                if let Some(plan) = self.plans.get(&(a.clone(), b.clone())) {
                    Some(Hop {
                        plan,
                        reverse: false,
                    })
                } else {
                    self.plans.get(&(b, a)).map(|plan| Hop {
                        plan,
                        reverse: true,
                    })
                }
            })
            .collect()
    }

    /// Translates `record` from schema `from` to schema `to` along the
    /// shortest chain.
    ///
    /// # Errors
    ///
    /// [`TranslateError::NoPath`], or the first hop that refused.
    pub fn translate(
        &self,
        from: &ContentId,
        to: &ContentId,
        record: &Value,
    ) -> Result<Value, TranslateError> {
        let hops = self.path(from, to).ok_or(TranslateError::NoPath)?;
        let mut value = record.clone();
        for (index, hop) in hops.iter().enumerate() {
            let step = if hop.reverse {
                hop.plan.reverse(&value)
            } else {
                hop.plan.project(&value)
            };
            value = step.map_err(|error| TranslateError::Hop { index, error })?;
        }
        Ok(value)
    }
}

/// A plan as a content-addressed blob: its `plan_hash` and its v1 wire
/// bytes.
///
/// # Errors
///
/// The plan's [`PlanWireError`] when it cannot be encoded.
pub fn plan_blob(plan: &SchemaPlan) -> Result<([u8; 32], Vec<u8>), PlanWireError> {
    Ok((plan.plan_hash(), plan.to_json()?))
}

/// Decodes a plan blob fetched under `name`.
///
/// # Errors
///
/// [`BlobError::Wire`] for bytes that are not a v1 plan, and
/// [`BlobError::WrongName`] when the plan hashes to another name.
pub fn plan_from_blob(name: &[u8; 32], bytes: &[u8]) -> Result<SchemaPlan, BlobError> {
    let plan = SchemaPlan::from_json(bytes).map_err(BlobError::Wire)?;
    if plan.plan_hash() != *name {
        return Err(BlobError::WrongName);
    }
    Ok(plan)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::id_shape::HashProfile;
    use crate::schema_lens::{AddLens, RenameError, RenameLens, SchemaStep, SchemaStepError};

    fn schema(n: u32) -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, format!("v{n}").as_bytes()).unwrap()
    }

    fn rename(from: &str, to: &str) -> SchemaPlan {
        SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new(from, to).unwrap())]).unwrap()
    }

    /// v1 -name-> v2 -title-> v3, and v4 declared back to v3.
    fn graph() -> LensGraph {
        let mut graph = LensGraph::new();
        graph
            .insert(&schema(1), &schema(2), rename("name", "label"))
            .unwrap();
        graph
            .insert(&schema(2), &schema(3), rename("label", "title"))
            .unwrap();
        graph
            .insert(
                &schema(4),
                &schema(3),
                SchemaPlan::new(vec![SchemaStep::Remove(
                    crate::schema_lens::RemoveLens::new("tags", json!([])).unwrap(),
                )])
                .unwrap(),
            )
            .unwrap();
        graph
    }

    #[test]
    fn a_record_travels_a_chain_forward_and_against_a_declared_direction() {
        let graph = graph();
        let v1 = json!({"name":"Ada","n":1});
        let v3 = graph.translate(&schema(1), &schema(3), &v1).unwrap();
        assert_eq!(v3, json!({"title":"Ada","n":1}));
        // v3 -> v4 runs the v4 -> v3 plan backward, restoring its default.
        let v4 = graph.translate(&schema(1), &schema(4), &v1).unwrap();
        assert_eq!(v4, json!({"title":"Ada","n":1,"tags":[]}));
        assert_eq!(graph.translate(&schema(4), &schema(1), &v4), Ok(v1.clone()));
        assert_eq!(graph.translate(&schema(2), &schema(2), &v1), Ok(v1));
        let hops = graph.path(&schema(3), &schema(1)).unwrap();
        assert_eq!(hops.len(), 2);
        assert!(hops.iter().all(|hop| hop.reverse));
    }

    #[test]
    fn missing_paths_and_refusing_hops_are_named() {
        let graph = graph();
        assert_eq!(
            graph.translate(&schema(1), &schema(9), &json!({})),
            Err(TranslateError::NoPath)
        );
        assert_eq!(
            graph.translate(&schema(1), &schema(3), &json!({"label":"x"})),
            Err(TranslateError::Hop {
                index: 0,
                error: SchemaPlanError::Step {
                    index: 0,
                    reason: SchemaStepError::Rename(RenameError::MissingSource),
                },
            })
        );
    }

    #[test]
    fn a_pair_holds_one_plan_in_either_direction() {
        let mut graph = graph();
        assert_eq!(graph.len(), 3);
        assert_eq!(
            graph.insert(&schema(1), &schema(2), rename("name", "label")),
            Ok(())
        );
        assert_eq!(graph.len(), 3);
        assert_eq!(
            graph.insert(&schema(1), &schema(2), rename("name", "other")),
            Err(GraphError::Conflict)
        );
        assert_eq!(
            graph.insert(&schema(2), &schema(1), rename("label", "name")),
            Err(GraphError::Conflict)
        );
        assert_eq!(
            graph.insert(&schema(5), &schema(5), rename("a", "b")),
            Err(GraphError::SameSchema)
        );
    }

    #[test]
    fn the_shortest_chain_wins_and_is_the_same_for_every_reader() {
        let mut graph = graph();
        // A direct v1 -> v3 shortcut beats the two-hop chain.
        graph
            .insert(&schema(1), &schema(3), rename("name", "title"))
            .unwrap();
        assert_eq!(graph.path(&schema(1), &schema(3)).unwrap().len(), 1);
        let mut other = LensGraph::new();
        // Same plans, inserted in another order.
        other
            .insert(&schema(1), &schema(3), rename("name", "title"))
            .unwrap();
        other
            .insert(&schema(2), &schema(3), rename("label", "title"))
            .unwrap();
        other
            .insert(&schema(1), &schema(2), rename("name", "label"))
            .unwrap();
        let one: Vec<_> = graph
            .path(&schema(2), &schema(1))
            .unwrap()
            .iter()
            .map(|hop| (hop.plan.plan_hash(), hop.reverse))
            .collect();
        let two: Vec<_> = other
            .path(&schema(2), &schema(1))
            .unwrap()
            .iter()
            .map(|hop| (hop.plan.plan_hash(), hop.reverse))
            .collect();
        assert_eq!(one, two);
    }

    #[test]
    fn chains_longer_than_the_hop_limit_are_not_followed() {
        let mut graph = LensGraph::new();
        let last = u32::try_from(MAX_HOPS).unwrap();
        for n in 0..=last {
            let plan = SchemaPlan::new(vec![SchemaStep::Add(
                AddLens::new(&format!("f{n}"), json!(n)).unwrap(),
            )])
            .unwrap();
            graph.insert(&schema(n), &schema(n + 1), plan).unwrap();
        }
        assert_eq!(
            graph.path(&schema(0), &schema(last)).unwrap().len(),
            MAX_HOPS
        );
        assert!(graph.path(&schema(0), &schema(last + 1)).is_none());
    }

    #[test]
    fn a_plan_blob_is_named_by_its_hash_and_checked_on_the_way_in() {
        let plan = rename("name", "title");
        let (name, bytes) = plan_blob(&plan).unwrap();
        assert_eq!(plan_from_blob(&name, &bytes), Ok(plan));
        let other = rename("name", "label").plan_hash();
        assert_eq!(plan_from_blob(&other, &bytes), Err(BlobError::WrongName));
        assert!(matches!(
            plan_from_blob(&name, b"{}"),
            Err(BlobError::Wire(_))
        ));
    }
}

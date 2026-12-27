//! Precision at a requested depth, derived from the evidence in an eval report.

use std::collections::BTreeMap;

use atlas_core::eval::EvalReport;
use atlas_core::types::round6;
use serde_json::{Value, json};

/// The base report retains up to 1000 ranked IDs per query.
pub const MAX_DEPTH: usize = 1000;

#[derive(Default)]
struct Counts {
    total: usize,
    scored: usize,
    hits: usize,
}

impl Counts {
    fn add(&mut self, hits: Option<usize>) {
        self.total += 1;
        if let Some(hits) = hits {
            self.scored += 1;
            self.hits += hits;
        }
    }

    fn summary(&self, depth: usize) -> Value {
        // Each scored query contributes the same number of positions, even
        // when its ranking is short. This is the macro average of P@depth.
        let mean =
            (self.scored > 0).then(|| round6(self.hits as f64 / self.scored as f64 / depth as f64));
        json!({"queries_total": self.total, "queries_scored": self.scored, "precision": mean})
    }
}

pub fn report(base: &EvalReport, depth: usize) -> Value {
    let mut signals = Vec::new();
    for signal in &base.signals {
        let mut overall = Counts::default();
        let mut classes = BTreeMap::<&str, Counts>::new();
        let mut per_query = Vec::new();
        for query in &signal.per_query {
            let hits = query
                .top1000
                .iter()
                .take(depth)
                .filter(|doc| query.grades.get(*doc).copied().unwrap_or(0) > 0)
                .count();
            let scored_hits = (query.relevant > 0).then_some(hits);
            overall.add(scored_hits);
            classes.entry(&query.class).or_default().add(scored_hits);
            per_query.push(json!({
                "query": query.query, "class": query.class, "hits": hits,
                "precision": scored_hits.map(|n| round6(n as f64 / depth as f64))
            }));
        }
        let per_class: BTreeMap<_, _> = classes
            .iter()
            .map(|(class, counts)| (*class, counts.summary(depth)))
            .collect();
        signals.push(json!({
            "signal": signal.signal, "overall": overall.summary(depth),
            "per_class": per_class, "per_query": per_query
        }));
    }
    json!({"format": "atlas-eval-precision/v1", "split": base.split, "k": depth, "signals": signals})
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::eval::{EvalData, Split, evaluate};

    #[test]
    fn precision_distinguishes_unjudged_queries_from_missing_rankings() {
        // Hand-count oracle: the one answerable query has zero hits. The
        // query with no known relevant doc has no score and no denominator.
        let input = json!({
            "format": "atlas-eval/v1",
            "queries": [
                {"id": "empty-run", "class": "a", "split": "dev"},
                {"id": "no-positive", "class": "b", "split": "dev"}
            ],
            "qrels": [{"query": "empty-run", "doc": "gold", "grade": 2}],
            "runs": [{"signal": "x", "results": {"no-positive": ["unjudged"]}}]
        });
        let data = EvalData::from_json(&input.to_string()).unwrap();
        let output = report(&evaluate(&data, Split::Dev).unwrap(), 5);
        let signal = &output["signals"][0];
        assert_eq!(
            signal["overall"],
            json!({"queries_total":2,"queries_scored":1,"precision":0.0})
        );
        assert_eq!(
            signal["per_class"]["b"],
            json!({"queries_total":1,"queries_scored":0,"precision":null})
        );
        assert_eq!(signal["per_query"][0]["precision"], 0.0);
        assert!(signal["per_query"][1]["precision"].is_null());
    }
}

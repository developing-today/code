//! Bounded line comparisons and explicit three-way resolution. Endings
//! are part of the line. A conflict refers to a span of the exact base.
use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use id_core::portable_graph::{cid, file, validate};

#[derive(Clone, Debug, Serialize, PartialEq)]
struct Edit {
    start: usize,
    end: usize,
    text: String,
}

fn lines(text: &str) -> Result<Vec<&str>> {
    let lines: Vec<_> = text.split_inclusive('\n').take(4097).collect();
    ensure!(lines.len() <= 4096, "revision exceeds 4096 lines");
    Ok(lines)
}

fn edits(base: &[&str], side: &[&str]) -> Result<Vec<Edit>> {
    // Each axis was bounded before allocating the LCS table.
    let mut prefix = 0;
    let (mut n, mut m) = (base.len(), side.len());
    while prefix < n && prefix < m && base[prefix] == side[prefix] {
        prefix += 1;
    }
    while n > prefix && m > prefix && base[n - 1] == side[m - 1] {
        n -= 1;
        m -= 1;
    }
    let (base, side) = (&base[prefix..n], &side[prefix..m]);
    let (n, m) = (base.len(), side.len());
    ensure!(
        (n + 1) * (m + 1) <= 4_000_000,
        "comparison exceeds bounded line matrix"
    );
    let mut lengths = vec![vec![0_u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lengths[i][j] = if base[i] == side[j] {
                1 + lengths[i + 1][j + 1]
            } else {
                lengths[i + 1][j].max(lengths[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut changes = Vec::new();
    while i < n || j < m {
        if i < n && j < m && base[i] == side[j] {
            i += 1;
            j += 1;
            continue;
        }
        let start = i;
        let mut text = String::new();
        while i < n || j < m {
            if i < n && j < m && base[i] == side[j] {
                break;
            }
            if j == m || (i < n && lengths[i + 1][j] >= lengths[i][j + 1]) {
                i += 1;
            } else {
                text.push_str(side[j]);
                j += 1;
            }
        }
        changes.push(Edit {
            start: prefix + start,
            end: prefix + i,
            text,
        });
    }
    Ok(changes)
}

pub(super) fn compare(left: &str, right: &str) -> Result<(Value, f64)> {
    let base = lines(left)?;
    let side = lines(right)?;
    let changes = edits(&base, &side)?;
    // Each retained line occurs once on both sides. Count only the
    // unmatched lines, with the same arithmetic order as Explorer's
    // compareRevisions, including the two-empty-files case.
    let removed: usize = changes.iter().map(|e| e.end - e.start).sum();
    let shared = base.len() - removed;
    let total = base.len() + side.len();
    let cost = u16::try_from(total - 2 * shared)?;
    let similarity = 1.0 - f64::from(cost) / f64::from(u16::try_from(total.max(1))?);
    let hunks = changes
        .iter()
        .map(|e| {
            json!({
                "start":e.start, "end":e.end,
                "before":base[e.start..e.end].concat(), "after":e.text
            })
        })
        .collect::<Vec<_>>();
    Ok((Value::Array(hunks), similarity))
}

#[derive(Serialize)]
struct Span<'a> {
    schema: &'static str,
    base: &'a str,
    left: &'a str,
    right: &'a str,
    start: usize,
    end: usize,
}

#[derive(Debug, Serialize)]
struct Conflict {
    conflict: String,
    start: usize,
    end: usize,
    base: String,
    left: String,
    right: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    conflict: String,
    choice: String,
    text: Option<String>,
}

#[derive(Debug)]
pub(super) struct Merge {
    pub(super) report: Value,
    // One unchanged / cleanly merged string before each conflict, plus a tail.
    pieces: Vec<String>,
    conflicts: Vec<Conflict>,
}

fn apply(base: &[&str], start: usize, end: usize, edits: &[&Edit]) -> String {
    let mut text = String::new();
    let mut cursor = start;
    for edit in edits {
        text.extend(base[cursor..edit.start].iter().copied());
        text.push_str(&edit.text);
        cursor = edit.end;
    }
    text.extend(base[cursor..end].iter().copied());
    text
}

pub(super) fn merge(ids: [&str; 3], contents: [&str; 3]) -> Result<Merge> {
    let [base_id, left_id, right_id] = ids;
    let base = lines(contents[0])?;
    let left = edits(&base, &lines(contents[1])?)?;
    let right = edits(&base, &lines(contents[2])?)?;
    let mut changes: Vec<_> = left
        .iter()
        .map(|e| (0, e))
        .chain(right.iter().map(|e| (1, e)))
        .collect();
    changes.sort_by_key(|(_, e)| (e.start, e.end));
    let (mut cursor, mut i) = (0, 0);
    let mut text = String::new();
    let mut pieces = Vec::new();
    let mut conflicts = Vec::new();
    while i < changes.len() {
        let start = changes[i].1.start;
        let mut end = changes[i].1.end;
        text.extend(base[cursor..start].iter().copied());
        let mut group = [Vec::new(), Vec::new()];
        while i < changes.len() {
            let (side, edit) = changes[i];
            if edit.start != start && edit.start >= end {
                break;
            }
            group[side].push(edit);
            end = end.max(edit.end);
            i += 1;
        }
        let a = apply(&base, start, end, &group[0]);
        let b = apply(&base, start, end, &group[1]);
        let original = base[start..end].concat();
        if a == b || b == original {
            text.push_str(&a);
        } else if a == original {
            text.push_str(&b);
        } else {
            let span = Span {
                schema: "id.fork.conflict/v1",
                base: base_id,
                left: left_id,
                right: right_id,
                start,
                end,
            };
            // The web resolver uses graphRecord over this exact field order.
            let bytes = serde_json::to_vec(&span)?;
            let conflict = validate(&file(
                &cid(&bytes),
                bytes.len() as u64,
                span.schema,
                &[],
                "record",
            )?)?;
            conflicts.push(Conflict {
                conflict,
                start,
                end,
                base: original,
                left: a,
                right: b,
            });
            pieces.push(std::mem::take(&mut text));
        }
        cursor = end;
    }
    text.extend(base[cursor..].iter().copied());
    pieces.push(text);
    let report = json!({
        "base":{"id":base_id, "text":contents[0]},
        "left":{"id":left_id, "edits":left},
        "right":{"id":right_id, "edits":right},
        "conflicts":conflicts,
    });
    Ok(Merge {
        report,
        pieces,
        conflicts,
    })
}

impl Merge {
    pub(super) fn resolve(&self, value: Value) -> Result<String> {
        let rows = value.as_array().context("expected resolution array")?;
        ensure!(
            rows.len() <= 4096
                && rows
                    .iter()
                    .all(|row| row.get("text").is_none() || row["text"].is_string()),
            "invalid resolution data"
        );
        let answers: Vec<Resolution> = serde_json::from_value(value)?;
        ensure!(
            answers.len() == self.conflicts.len(),
            "resolve every conflict exactly once"
        );
        let mut by_id = BTreeMap::new();
        for answer in answers {
            ensure!(
                by_id.insert(answer.conflict.clone(), answer).is_none(),
                "duplicate resolution"
            );
        }
        let mut text = String::new();
        for (i, conflict) in self.conflicts.iter().enumerate() {
            text.push_str(&self.pieces[i]);
            let answer = by_id
                .remove(&conflict.conflict)
                .context("unresolved conflict")?;
            let replacement = match (answer.choice.as_str(), &answer.text) {
                ("left", None) => &conflict.left,
                ("right", None) => &conflict.right,
                ("base", None) => &conflict.base,
                ("edit", Some(s)) => s,
                _ => bail!("choose left, right, base, or edit with explicit text"),
            };
            text.push_str(replacement);
        }
        text.push_str(self.pieces.last().context("missing merge tail")?);
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: exhaustive insertion/deletion distance on short sequences,
    /// independent of the production LCS table and edit grouping.
    #[test]
    fn test_fork_similarity_matches_minimum_edit_cost() -> Result<()> {
        fn distance(a: &[&str], b: &[&str]) -> usize {
            match (a.split_first(), b.split_first()) {
                (Some((x, xs)), Some((y, ys))) if x == y => distance(xs, ys),
                (Some((_, xs)), Some((_, ys))) => 1 + distance(xs, b).min(distance(a, ys)),
                _ => a.len() + b.len(),
            }
        }

        let mut cases: Vec<Vec<&str>> = vec![Vec::new()];
        for len in 0..4 {
            let mut next = Vec::new();
            for prefix in cases.iter().filter(|p| p.len() == len) {
                for line in ["X\n", "X\r\n"] {
                    let mut rows = prefix.clone();
                    rows.push(line);
                    next.push(rows);
                }
            }
            cases.extend(next);
        }
        cases.push(vec!["X"]);
        cases.push(vec!["X\n", "\n", "X"]);
        for a in &cases {
            for b in &cases {
                let cost = u16::try_from(distance(a, b))?;
                let total = u16::try_from(a.len() + b.len())?;
                let expected = 1.0 - f64::from(cost) / f64::from(total.max(1));
                let (_, actual) = compare(&a.concat(), &b.concat())?;
                assert_eq!(actual.to_bits(), expected.to_bits(), "{a:?} vs {b:?}");
            }
        }
        Ok(())
    }

    /// Oracle: comparison must refuse inputs beyond either line bound.
    #[test]
    fn test_fork_similarity_respects_line_limits() {
        assert!(compare(&"x\n".repeat(4097), "").is_err());
        assert!(compare(&"x\n".repeat(2000), &"y\n".repeat(2000)).is_err());
    }

    #[test]
    fn test_fork_disjoint_edits_keep_exact_endings() -> Result<()> {
        let m = merge(
            ["base", "left", "right"],
            ["a\r\nb\nc", "A\r\nb\nc", "a\r\nb\nC"],
        )?;
        assert_eq!(m.resolve(json!([]))?, "A\r\nb\nC");
        let m = merge(["a", "b", "c"], ["", "one", "two"])?;
        assert!(m.resolve(json!([])).is_err());
        let conflict = &m.report["conflicts"][0]["conflict"];
        let answer = json!({"choice":"edit","conflict":conflict,"text":"both"});
        assert_eq!(m.resolve(json!([answer]))?, "both");
        assert!(m.resolve(json!([answer, answer])).is_err());
        assert!(
            m.resolve(json!([{"choice":"left","conflict":"wrong"}]))
                .is_err()
        );
        Ok(())
    }
}

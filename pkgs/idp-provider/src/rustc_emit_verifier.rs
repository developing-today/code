//! rustc `--emit` multi-artifact and dep-info build-graph
//! verifier (issue #25378).
//!
//! Oracles: a dep-info file (the Makefile-style `.d` rustc
//! writes with `--emit dep-info`) names, for each target
//! artifact, every source file the compilation read. A
//! build graph is sound only when every `--emit` kind the
//! command requested has its artifact in the dep-info, every
//! prerequisite the dep-info lists actually exists, and no
//! artifact is produced by two different compilations
//! (which would make incremental rebuilds order-dependent).

use std::collections::BTreeMap;

/// The verifier rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmitRule {
    /// An `--emit` kind was requested but no dep-info
    /// target produces its artifact extension.
    MissingArtifact,
    /// A dep-info prerequisite is absent from the file set
    /// the build claims to have.
    MissingPrerequisite,
    /// Two dep-info targets name the same artifact.
    DuplicateArtifact,
    /// A dep-info line could not be parsed at all.
    MalformedDepInfo,
}

/// The artifact file extension each `--emit` kind yields.
pub fn artifact_extension(emit_kind: &str) -> Option<&'static str> {
    match emit_kind {
        "asm" => Some(".s"),
        "llvm-bc" => Some(".bc"),
        "llvm-ir" => Some(".ll"),
        "obj" => Some(".o"),
        "metadata" => Some(".rmeta"),
        "link" => Some(".rlib"),
        "dep-info" => Some(".d"),
        "mir" => Some(".mir"),
        _ => None,
    }
}

/// One parsed dep-info rule: an artifact and the sources it
/// was built from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepInfoTarget {
    pub artifact: String,
    pub prerequisites: Vec<String>,
}

/// Parse dep-info text. Lines may be continued with a
/// trailing backslash; `#` lines are comments. The phony
/// per-prerequisite rules rustc appends (`src/lib.rs:` with
/// no prerequisites) parse as targets with empty lists and
/// are ignored by the verifier's duplicate check only when
/// their artifact also appears as a real target.
pub fn parse_dep_info(text: &str) -> Result<Vec<DepInfoTarget>, String> {
    let mut logical = String::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        if let Some(stripped) = line.strip_suffix('\\') {
            logical.push_str(stripped);
            logical.push(' ');
        } else {
            logical.push_str(line);
            logical.push('\n');
        }
    }
    let mut out = Vec::new();
    for (idx, line) in logical.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (target, rest) = line
            .split_once(':')
            .ok_or_else(|| format!("line {}: dep-info rule without ':'", idx + 1))?;
        let target = target.trim();
        if target.is_empty() {
            return Err(format!("line {}: empty dep-info target", idx + 1));
        }
        out.push(DepInfoTarget {
            artifact: target.to_string(),
            prerequisites: rest.split_whitespace().map(|s| s.to_string()).collect(),
        });
    }
    Ok(out)
}

/// One verifier finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmitFinding {
    pub rule: EmitRule,
    pub detail: String,
}

fn finding(rule: EmitRule, detail: String) -> EmitFinding {
    EmitFinding { rule, detail }
}

/// Verify one compilation's build graph: the `--emit` kinds
/// requested, the artifact path stem they share (for
/// example `target/debug/libfoo`), its dep-info text, and
/// the set of files that exist.
pub fn verify_build_graph(
    emit_kinds: &[&str],
    artifact_stem: &str,
    dep_info_text: &str,
    existing_files: &[&str],
) -> Vec<EmitFinding> {
    let mut out = Vec::new();
    let targets = match parse_dep_info(dep_info_text) {
        Ok(t) => t,
        Err(e) => {
            out.push(finding(EmitRule::MalformedDepInfo, e));
            return out;
        }
    };
    // Duplicate artifacts across real (non-phony) targets.
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for t in &targets {
        if !t.prerequisites.is_empty() {
            *counts.entry(t.artifact.as_str()).or_default() += 1;
        }
    }
    for (artifact, n) in &counts {
        if *n > 1 {
            out.push(finding(
                EmitRule::DuplicateArtifact,
                format!("artifact {artifact} is produced by {n} dep-info targets"),
            ));
        }
    }
    let produced: Vec<&str> = targets.iter().map(|t| t.artifact.as_str()).collect();
    for kind in emit_kinds {
        match artifact_extension(kind) {
            Some(ext) => {
                let expected = format!("{artifact_stem}{ext}");
                if !produced.iter().any(|p| *p == expected) {
                    out.push(finding(
                        EmitRule::MissingArtifact,
                        format!(
                            "--emit {kind} requested but dep-info produces no {expected}"
                        ),
                    ));
                }
            }
            None => {
                out.push(finding(
                    EmitRule::MalformedDepInfo,
                    format!("unknown --emit kind {kind:?}"),
                ));
            }
        }
    }
    for t in &targets {
        for pre in &t.prerequisites {
            if !existing_files.iter().any(|f| f == pre) {
                out.push(finding(
                    EmitRule::MissingPrerequisite,
                    format!(
                        "artifact {} depends on {pre}, which is not in the file set",
                        t.artifact
                    ),
                ));
            }
        }
    }
    out
}

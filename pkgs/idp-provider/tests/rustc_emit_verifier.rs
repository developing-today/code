use idp_provider::rustc_emit_verifier::{EmitRule, parse_dep_info, verify_build_graph};

fn rules(findings: &[idp_provider::rustc_emit_verifier::EmitFinding]) -> Vec<EmitRule> {
    findings.iter().map(|f| f.rule).collect()
}

const DEP_INFO: &str = "\
target/debug/libfoo.rmeta: src/lib.rs src/parse.rs
target/debug/libfoo.d: src/lib.rs src/parse.rs
src/lib.rs:
src/parse.rs:
";
const FILES: &[&str] = &["src/lib.rs", "src/parse.rs"];

#[test]
fn sound_graph_is_quiet() {
    let findings = verify_build_graph(
        &["metadata", "dep-info"],
        "target/debug/libfoo",
        DEP_INFO,
        FILES,
    );
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn requested_emit_without_artifact_is_flagged() {
    let findings = verify_build_graph(
        &["metadata", "llvm-ir"],
        "target/debug/libfoo",
        DEP_INFO,
        FILES,
    );
    assert_eq!(rules(&findings), vec![EmitRule::MissingArtifact]);
}

#[test]
fn missing_prerequisite_is_flagged() {
    let findings = verify_build_graph(
        &["metadata"],
        "target/debug/libfoo",
        DEP_INFO,
        &["src/lib.rs"],
    );
    // src/parse.rs is a prerequisite of both real targets.
    assert_eq!(
        rules(&findings),
        vec![EmitRule::MissingPrerequisite, EmitRule::MissingPrerequisite]
    );
}

#[test]
fn duplicate_artifact_is_flagged() {
    let dup = "out.rmeta: a.rs\nout.rmeta: b.rs\n";
    let findings = verify_build_graph(&["metadata"], "out", dup, &["a.rs", "b.rs"]);
    assert_eq!(rules(&findings), vec![EmitRule::DuplicateArtifact]);
}

#[test]
fn malformed_dep_info_is_flagged_not_panicked() {
    let findings = verify_build_graph(&["metadata"], "out", "no colon here", &[]);
    assert_eq!(rules(&findings), vec![EmitRule::MalformedDepInfo]);
    let findings = verify_build_graph(&["bogus-kind"], "out", DEP_INFO, FILES);
    assert!(rules(&findings).contains(&EmitRule::MalformedDepInfo));
}

#[test]
fn continuations_and_phony_rules_parse() {
    let text = "out.rmeta: src/a.rs \\\n  src/b.rs\nsrc/a.rs:\n";
    let targets = parse_dep_info(text).expect("parses");
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].prerequisites, vec!["src/a.rs", "src/b.rs"]);
    assert!(targets[1].prerequisites.is_empty());
    assert!(parse_dep_info(": orphan").is_err());
}

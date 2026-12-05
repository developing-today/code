//! KDL ⇄ YAML through the canonical JSON (#5906 §4.2): round trips,
//! the Norway problem, and a test for each refusal. Fork addition
//! (#5753 Packet B).

#![cfg(feature = "yaml")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use kdl::{
    KdlDocument, YamlError, canonical_json_to_yaml, kdl_to_canonical_json, kdl_to_yaml,
    yaml_to_canonical_json, yaml_to_kdl,
};

/// KDL → YAML → KDL keeps the canonical JSON, and the YAML is stable.
fn assert_round_trip(src: &str, what: &str) -> String {
    let json = kdl_to_canonical_json(src).unwrap_or_else(|e| panic!("{what}: {e}"));
    let yaml = kdl_to_yaml(src).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(yaml.ends_with('\n'), "{what}");
    let back = yaml_to_canonical_json(&yaml).unwrap_or_else(|e| panic!("{what}: {e}\n{yaml}"));
    assert_eq!(back, json, "{what}\n{yaml}");
    assert_eq!(canonical_json_to_yaml(&json).unwrap(), yaml, "{what}");
    let kdl = yaml_to_kdl(&yaml).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(kdl_to_canonical_json(&kdl).unwrap(), json, "{what}");
    let doc = KdlDocument::from_yaml(&yaml).unwrap();
    assert_eq!(doc.to_yaml().unwrap(), yaml, "{what}");
    yaml
}

#[test]
fn worked_example() {
    let yaml = assert_round_trip(
        "(t)pkg \"a b\" 2 1.5 #null key=no {\n  child\n}\n",
        "example",
    );
    assert_eq!(
        yaml,
        "kdl: 2\n\
         nodes:\n\
         \x20 - args:\n\
         \x20     - \"a b\"\n\
         \x20     - 2\n\
         \x20     - 1.5\n\
         \x20     - null\n\
         \x20   children:\n\
         \x20     - name: child\n\
         \x20   name: pkg\n\
         \x20   props:\n\
         \x20     key: \"no\"\n\
         \x20   type: t\n"
    );
}

#[test]
fn empty_document() {
    assert_eq!(assert_round_trip("", "empty"), "kdl: 2\nnodes: []\n");
}

#[test]
fn corpus_documents_round_trip() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/canonical/round_trip");
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "kdl"))
        .collect();
    paths.sort();
    assert!(paths.len() >= 10);
    for path in paths {
        let src = fs::read_to_string(&path).unwrap();
        assert_round_trip(&src, &path.display().to_string());
    }
}

#[test]
fn in_tree_kdl_files_round_trip() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    for rel in [
        "pkgs/roc/out-in.kdl",
        "pkgs/roc/platform.kdl",
        "pkgs/identity/config.kdl",
        "pkgs/identity/configuration/embed/config.kdl",
    ] {
        if let Ok(src) = fs::read_to_string(root.join(rel)) {
            assert_round_trip(&src, rel);
        }
    }
}

// Lossy edge 3 and the Norway problem: strings any YAML reader could
// take for a boolean, null or number stay strings.
#[test]
fn risky_strings_stay_strings() {
    let yaml = assert_round_trip(
        "n no yes on off y n NO Off \"true\" \"null\" \"~\" \"\" \"1.0\" \"0x1F\" \"1_000\" \
         \"12:30\" \".inf\" \"-\" \"a: b\" \"#c\" \"- d\" \"line\\nbreak\" \"\\u{85}\\u{2028}\"\n",
        "norway",
    );
    for quoted in [
        "- \"no\"",
        "- \"yes\"",
        "- \"on\"",
        "- \"off\"",
        "- \"y\"",
        "- \"n\"",
        "- \"NO\"",
        "- \"true\"",
        "- \"null\"",
        "- \"~\"",
        "- \"\"",
        "- \"1.0\"",
        "- \"12:30\"",
    ] {
        assert!(yaml.contains(quoted), "{quoted} in\n{yaml}");
    }
}

#[test]
fn numbers_keep_their_wrappers() {
    let yaml = assert_round_trip(
        "n 170141183460469231731687303715884105727 -0.0 #inf #-inf #nan 1e300 0.1\n",
        "numbers",
    );
    assert!(yaml.contains("$int"), "{yaml}");
    assert!(yaml.contains("$float"), "{yaml}");
}

#[test]
fn hand_written_yaml_is_read() {
    let flow =
        "{kdl: 2, nodes: [{name: a, args: [1, 2.5, x, 'single', \"double\", ~, .inf, 0x10]}]}\n";
    assert_eq!(
        yaml_to_canonical_json(flow).unwrap(),
        kdl_to_canonical_json("a 1 2.5 x single double #null #inf 16\n").unwrap()
    );
    let block =
        "# a comment\nkdl: 2\nnodes:\n- name: b\n  props:\n    k: !!str 12\n    j: !!int 7\n";
    assert_eq!(
        yaml_to_canonical_json(block).unwrap(),
        kdl_to_canonical_json("b k=\"12\" j=7\n").unwrap()
    );
}

// Lossy edge 2: !!binary becomes a (base64)-annotated string.
#[test]
fn binary_tag_becomes_base64_annotation() {
    let yaml = "kdl: 2\nnodes:\n- name: blob\n  args:\n  - !!binary |\n    aGVs\n    bG8=\n";
    assert_eq!(
        yaml_to_canonical_json(yaml).unwrap(),
        kdl_to_canonical_json("blob (base64)\"aGVsbG8=\"\n").unwrap()
    );
}

/// A YAML input and the refusal it must get.
type Refusal = (&'static str, fn(&YamlError) -> bool);

#[test]
fn refusals() {
    let cases: &[Refusal] = &[
        // Lossy edge 1: anchors, aliases and merge keys are refused.
        ("kdl: 2\nnodes: &n []\n", |e| matches!(e, YamlError::Anchor)),
        ("kdl: 2\nx: &a 1\nnodes: []\ny: *a\n", |e| {
            matches!(e, YamlError::Anchor | YamlError::Alias)
        }),
        ("kdl: 2\nnodes: []\n<<: {a: 1}\n", |e| {
            matches!(e, YamlError::MergeKey)
        }),
        // Lossy edge 2: tags outside the core schema are refused.
        ("kdl: 2\nnodes: !foo []\n", |e| {
            matches!(e, YamlError::Tag(_))
        }),
        (
            "kdl: 2\nnodes:\n- name: n\n  args: [!!timestamp 2001-12-14]\n",
            |e| matches!(e, YamlError::Tag(_)),
        ),
        ("kdl: !!str 2\nnodes: []\n", |e| {
            matches!(e, YamlError::Canonical(_))
        }),
        ("kdl: !!int x\nnodes: []\n", |e| {
            matches!(e, YamlError::Tag(_))
        }),
        // Lossy edge 4: one document only.
        ("kdl: 2\nnodes: []\n---\nkdl: 2\nnodes: []\n", |e| {
            matches!(e, YamlError::MultipleDocuments)
        }),
        ("", |e| matches!(e, YamlError::Empty)),
        ("? [a]\n: 1\n", |e| matches!(e, YamlError::ComplexKey)),
        ("kdl: 2\nkdl: 2\nnodes: []\n", |e| {
            matches!(e, YamlError::DuplicateKey(_))
        }),
        ("kdl: 2\nnodes: [{name: n, args: [1e999]}]\n", |e| {
            matches!(e, YamlError::Number(_))
        }),
        ("kdl: [\n", |e| matches!(e, YamlError::Syntax(_))),
        ("kdl: 2\nnodes: []\nextra: 1\n", |e| {
            matches!(e, YamlError::Canonical(_))
        }),
    ];
    for (src, ok) in cases {
        match yaml_to_canonical_json(src) {
            Ok(json) => panic!("{src:?} was accepted as {json}"),
            Err(e) => assert!(ok(&e), "{src:?} refused as {e:?}"),
        }
    }
}

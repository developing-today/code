//! Canonical JSON conversion tests (#5753 Packet B, contract #5906).
//!
//! Three fixture classes under `tests/canonical/` (#5906 §6):
//!
//! - `round_trip/*.kdl` must reach a fixed point:
//!   `canon(parse(toKdl(canon(d)))) == canon(d)`. A sibling `.json`
//!   is the golden canonical form, byte for byte.
//! - `normalise/<name>.kdl` must canonicalize to the same bytes as
//!   `normalise/<name>.expected.kdl`: the Tier B changes, and only
//!   those.
//! - `reject/<error>__<name>.{kdl,json}` must be refused with the
//!   named error.
//!
//! Then the in-tree KDL files, and property tests over generated
//! documents (#5906 §6.4).

use std::fs;
use std::path::{Path, PathBuf};

use kdl::{
    CanonicalError, KdlDocument, KdlEntry, KdlIdentifier, KdlNode, KdlValue, canonical_json_to_kdl,
    canonicalize_json, kdl_to_canonical_json,
};

fn corpus(dir: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/canonical")
        .join(dir)
}

fn files(dir: &str, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(corpus(dir))
        .expect("corpus directory")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect();
    out.sort();
    out
}

/// The fixed-point oracle for one canonical document. Returns the KDL
/// text it rendered, for callers that check more.
fn assert_fixed_point(json: &str, what: &str) -> String {
    let kdl = canonical_json_to_kdl(json)
        .unwrap_or_else(|e| panic!("{what}: canonical JSON did not render as KDL: {e}"));
    let again = kdl_to_canonical_json(&kdl).unwrap_or_else(|e| {
        panic!("{what}: rendered KDL did not convert back: {e}\n--- rendered KDL ---\n{kdl}")
    });
    assert_eq!(
        again, json,
        "{what}: JSON -> KDL -> JSON is not byte-identical\n--- rendered KDL ---\n{kdl}"
    );
    assert_eq!(
        canonicalize_json(json).expect("canonicalize"),
        json,
        "{what}: canonical JSON is not idempotent"
    );
    assert!(json.ends_with("}\n") && !json[..json.len() - 1].contains('\n'));
    kdl
}

#[test]
fn round_trip_fixtures_reach_a_fixed_point() {
    let fixtures = files("round_trip", "kdl");
    assert!(fixtures.len() >= 10, "the round-trip corpus went missing");
    for path in fixtures {
        let what = path.display().to_string();
        let src = fs::read_to_string(&path).expect("fixture");
        let json =
            kdl_to_canonical_json(&src).unwrap_or_else(|e| panic!("{what}: did not convert: {e}"));
        let golden = path.with_extension("json");
        if golden.exists() {
            assert_eq!(
                json,
                fs::read_to_string(&golden).expect("golden"),
                "{what}: canonical bytes differ from the golden file"
            );
        }
        assert_fixed_point(&json, &what);
    }
}

#[test]
fn normalise_fixtures_change_only_tier_b() {
    let fixtures: Vec<PathBuf> = files("normalise", "kdl")
        .into_iter()
        .filter(|p| !p.to_string_lossy().ends_with(".expected.kdl"))
        .collect();
    assert!(fixtures.len() >= 4, "the normalise corpus went missing");
    for path in fixtures {
        let what = path.display().to_string();
        let expected = path.with_extension("expected.kdl");
        let got = kdl_to_canonical_json(&fs::read_to_string(&path).expect("fixture"))
            .unwrap_or_else(|e| panic!("{what}: did not convert: {e}"));
        let want = kdl_to_canonical_json(&fs::read_to_string(&expected).expect("expected"))
            .unwrap_or_else(|e| panic!("{what}: expected form did not convert: {e}"));
        assert_eq!(got, want, "{what}: normalised differently than expected");
        assert_fixed_point(&got, &what);
    }
}

fn error_kind(e: &CanonicalError) -> &'static str {
    match e {
        CanonicalError::Parse(_) => "parse",
        CanonicalError::Json { .. } => "json",
        CanonicalError::Shape { .. } => "shape",
        CanonicalError::UnsupportedVersion(_) => "unsupported_version",
        CanonicalError::DuplicateProperty { .. } => "duplicate_property",
        CanonicalError::AnnotatedEmptyChildren { .. } => "annotated_empty_children",
        CanonicalError::MalformedDeclaration { .. } => "malformed_declaration",
    }
}

#[test]
fn reject_fixtures_are_refused_with_the_named_error() {
    let mut fixtures = files("reject", "kdl");
    fixtures.extend(files("reject", "json"));
    assert!(fixtures.len() >= 15, "the reject corpus went missing");
    for path in fixtures {
        let what = path.display().to_string();
        let stem = path
            .file_stem()
            .expect("stem")
            .to_string_lossy()
            .to_string();
        let want = stem.split("__").next().expect("error prefix");
        let src = fs::read_to_string(&path).expect("fixture");
        let result = if path.extension().is_some_and(|e| e == "kdl") {
            kdl_to_canonical_json(&src)
        } else {
            canonical_json_to_kdl(&src)
        };
        match result {
            Ok(out) => panic!("{what}: should be refused, produced:\n{out}"),
            Err(e) => assert_eq!(
                error_kind(&e),
                want,
                "{what}: refused for another reason: {e}"
            ),
        }
    }
}

#[test]
fn the_contract_examples_hold() {
    // §3.4.2: multiple annotations use the plural key; one uses the
    // singular, whichever spelling was read.
    let json = canonicalize_json(
        r#"{"nodes":[{"name":"a","types":["x"]},{"name":"b","type":"y","args":[{"types":["p","q"],"value":1}]}],"kdl":2}"#,
    )
    .unwrap();
    assert_eq!(
        json,
        concat!(
            r#"{"$kdlx":{"extensions":["multi-annotation"],"version":1},"kdl":2,"nodes":["#,
            r#"{"name":"a","type":"x"},{"args":[{"types":["p","q"],"value":1}],"name":"b","type":"y"}]}"#,
            "\n"
        )
    );
    // §3.4.1: the prop-key annotation sits in the "propTypes" sidecar.
    let json = kdl_to_canonical_json("person (contributor)name=\"Foo McBar\" {\n}\n").unwrap();
    assert_eq!(
        json,
        concat!(
            r#"{"$kdlx":{"extensions":["prop-key-annotation"],"version":1},"kdl":2,"nodes":["#,
            r#"{"name":"person","propTypes":{"name":"contributor"},"props":{"name":"Foo McBar"}}]}"#,
            "\n"
        )
    );
    // A declared document carries its declaration as "$kdlx", not as
    // a node, and gets it back on the way out.
    let declared =
        "kdlx version=1 extensions=\"children-annotation\"\nadventures (predicate){\n    x\n}\n";
    let json = kdl_to_canonical_json(declared).unwrap();
    assert_eq!(
        json,
        concat!(
            r#"{"$kdlx":{"extensions":["children-annotation"],"version":1},"kdl":2,"nodes":["#,
            r#"{"children":[{"name":"x"}],"childrenType":"predicate","name":"adventures"}]}"#,
            "\n"
        )
    );
    let kdl = assert_fixed_point(&json, "declared document");
    assert!(kdl.starts_with("kdlx "), "declaration must lead:\n{kdl}");
}

#[test]
fn top_level_order_is_data() {
    // The anti-oracle: a converter that sorted nodes would pass every
    // fixed-point check and fail this.
    assert_ne!(
        kdl_to_canonical_json("a\nb\n").unwrap(),
        kdl_to_canonical_json("b\na\n").unwrap()
    );
}

#[test]
fn hash_anchor_ignores_tier_b_edits() {
    let a = kdl_to_canonical_json("node 1 key=\"v\" {\n    child\n}\n").unwrap();
    let b = kdl_to_canonical_json("// note\nnode key=v 1 { child; }").unwrap();
    assert_eq!(a, b);
}

#[test]
fn in_tree_kdl_files_round_trip() {
    // #5906 §6.1 names the in-tree files as the real corpus. Files that
    // are not KDL 2.0 (limit.kdl predates it) are reported, not hidden.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let mut converted = 0;
    for rel in [
        "pkgs/mappy/migrations/limit.kdl",
        "pkgs/roc/out-in.kdl",
        "pkgs/roc/platform.kdl",
        "pkgs/identity/config.kdl",
        "pkgs/identity/configuration/embed/config.kdl",
    ] {
        let Ok(src) = fs::read_to_string(root.join(rel)) else {
            eprintln!("{rel}: not present in this checkout");
            continue;
        };
        match kdl_to_canonical_json(&src) {
            Ok(json) => {
                assert_fixed_point(&json, rel);
                converted += 1;
            }
            Err(CanonicalError::Parse(_)) => eprintln!("{rel}: not KDL 2.0 text, skipped"),
            Err(e) => panic!("{rel}: parsed but was refused: {e}"),
        }
    }
    eprintln!("in-tree KDL files converted: {converted}");
}

// ---------------------------------------------------------------------
// Property tests (#5906 §6.4) over generated documents. A small seeded
// xorshift generator keeps the crate free of new dependencies and the
// runs reproducible.
// ---------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

const NAMES: &[&str] = &[
    "node",
    "a",
    "b",
    "with space",
    "1.0v2",
    "-dash",
    "quote\"d",
    "back\\slash",
    "😀",
    "𝄞x",
    "true",
    "null",
    "inf",
    "#hash",
    "paren(",
    "eq=",
    "tab\tname",
    "nl\nname",
    "",
    "$int",
    "kdl",
    "nodes",
    "type",
    "value",
];

const ANNOTATIONS: &[&str] = &[
    "u8",
    "subject",
    "predicate#NotVeryWell",
    "object#book#author:BrianGriffin",
    "with space",
    "(paren)",
    "",
    "date",
    "😀",
];

fn gen_value(r: &mut Rng) -> KdlValue {
    match r.below(12) {
        0 => KdlValue::Null,
        1 => KdlValue::Bool(r.below(2) == 0),
        2 => KdlValue::Integer(*r.pick(&[
            0,
            1,
            -1,
            (1 << 53) - 1,
            1 << 53,
            -(1 << 53),
            i128::MAX,
            i128::MIN,
            i128::MIN + 1,
        ])),
        3 => KdlValue::Integer(r.next() as i64 as i128),
        4 => KdlValue::Float(*r.pick(&[
            0.0,
            -0.0,
            1.0,
            0.1,
            1e-320,
            f64::MAX,
            f64::MIN_POSITIVE,
            1e16,
            -2.5,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ])),
        5 => {
            let x = f64::from_bits(r.next());
            KdlValue::Float(if x.is_finite() { x } else { 3.25 })
        }
        6 => KdlValue::String(r.pick(NAMES).to_string()),
        7 => KdlValue::String(
            r.pick(&[
                "\u{0}", "\u{1}x", "\u{85}", "\u{2028}", "\u{feff}", "\r\n", "\"\"\"", "#",
            ])
            .to_string(),
        ),
        _ => KdlValue::String(format!("s{}", r.below(1000))),
    }
}

fn gen_annotations(r: &mut Rng) -> Vec<KdlIdentifier> {
    let n = match r.below(6) {
        0 | 1 | 2 => 0,
        3 | 4 => 1,
        _ => 2 + r.below(2),
    };
    (0..n)
        .map(|_| KdlIdentifier::from(*r.pick(ANNOTATIONS)))
        .collect()
}

fn gen_node(r: &mut Rng, depth: u32) -> KdlNode {
    let mut node = KdlNode::new(*r.pick(NAMES));
    node.set_annotations(gen_annotations(r));
    for _ in 0..r.below(4) {
        let mut e = KdlEntry::new(gen_value(r));
        e.set_annotations(gen_annotations(r));
        node.entries_mut().push(e);
    }
    let mut keys: Vec<String> = Vec::new();
    for _ in 0..r.below(4) {
        let key = r.pick(NAMES).to_string();
        if keys.contains(&key) {
            continue;
        }
        keys.push(key.clone());
        let mut e = KdlEntry::new_prop(key.as_str(), gen_value(r));
        e.set_annotations(gen_annotations(r));
        e.set_key_annotations(gen_annotations(r));
        node.entries_mut().push(e);
    }
    if depth < 3 && r.below(3) == 0 {
        let mut children = KdlDocument::new();
        for _ in 0..1 + r.below(3) {
            children.nodes_mut().push(gen_node(r, depth + 1));
        }
        node.set_children(children);
        node.set_children_annotations(gen_annotations(r));
    }
    node
}

fn gen_document(r: &mut Rng) -> KdlDocument {
    let mut doc = KdlDocument::new();
    for _ in 0..r.below(5) {
        let node = gen_node(r, 0);
        if doc.nodes().is_empty() && node.name().value() == "kdlx" {
            continue;
        }
        doc.nodes_mut().push(node);
    }
    doc
}

/// The Tier A content of a document, for semantic comparison: names,
/// annotations, typed values (floats by bit pattern), argument and
/// child order, properties sorted by key. A leading `kdlx`
/// declaration is metadata and is skipped.
#[derive(Debug, PartialEq)]
enum Fact {
    Node(String, Vec<String>),
    Arg(String, Vec<String>),
    Prop(String, Vec<String>, String, Vec<String>),
    Children(Vec<String>),
    End,
}

fn value_fact(v: &KdlValue) -> String {
    match v {
        KdlValue::Float(x) => format!(
            "float:{:016x}",
            if x.is_nan() {
                f64::NAN.to_bits()
            } else {
                x.to_bits()
            }
        ),
        other => format!("{other:?}"),
    }
}

fn names(anns: &[KdlIdentifier]) -> Vec<String> {
    anns.iter().map(|a| a.value().to_string()).collect()
}

fn facts(nodes: &[KdlNode], top: bool, out: &mut Vec<Fact>) {
    let skip = top && nodes.first().is_some_and(|n| n.name().value() == "kdlx");
    for n in &nodes[usize::from(skip)..] {
        out.push(Fact::Node(
            n.name().value().to_string(),
            names(n.annotations()),
        ));
        let mut props = Vec::new();
        for e in n.entries() {
            match e.name() {
                None => out.push(Fact::Arg(value_fact(e.value()), names(e.annotations()))),
                Some(k) => props.push(Fact::Prop(
                    k.value().to_string(),
                    names(e.key_annotations()),
                    value_fact(e.value()),
                    names(e.annotations()),
                )),
            }
        }
        props.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        out.extend(props);
        if let Some(c) = n.children().filter(|c| !c.nodes().is_empty()) {
            out.push(Fact::Children(names(n.children_annotations())));
            facts(c.nodes(), false, out);
        }
        out.push(Fact::End);
    }
}

fn tier_a(doc: &KdlDocument) -> Vec<Fact> {
    let mut out = Vec::new();
    facts(doc.nodes(), true, &mut out);
    out
}

#[test]
fn generated_documents_round_trip() {
    let mut r = Rng(0x5906_5753_0001);
    for case in 0..1500 {
        let doc = gen_document(&mut r);
        let what = format!("generated case {case}");
        let json = doc
            .to_canonical_json()
            .unwrap_or_else(|e| panic!("{what}: refused: {e}\n{doc:?}"));
        // I1 fixed point, idempotence, canonical bytes.
        let kdl = assert_fixed_point(&json, &what);
        // I2 semantic round trip through JSON and through KDL text:
        // nothing lost, nothing gained, order kept.
        let from_json = KdlDocument::from_canonical_json(&json).expect("reads back");
        assert_eq!(
            tier_a(&from_json),
            tier_a(&doc),
            "{what}: JSON lost Tier A facts\n{json}"
        );
        let from_kdl = KdlDocument::parse_v2(&kdl).expect("rendered KDL parses");
        assert_eq!(
            tier_a(&from_kdl),
            tier_a(&doc),
            "{what}: KDL text lost Tier A facts\n{kdl}"
        );
        // I11: an extended document is marked, and its KDL rendering
        // declares every extension it uses.
        if !doc.lint_kdlx().is_empty() {
            assert!(
                json.contains("\"$kdlx\""),
                "{what}: extension use without the marker\n{json}"
            );
        }
        assert!(
            from_kdl.lint_kdlx().is_empty(),
            "{what}: rendered KDL lints\n{kdl}"
        );
    }
}

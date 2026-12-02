//! The #5906 §4.1 XML export: well-formed output, a faithful reading
//! of every representable document, and a test for each known lossy
//! edge. Fork addition (#5753 Packet B).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use kdl::{
    ANNOTATION_SEPARATOR, KDL_XML_NAMESPACE, KdlDocument, KdlEntry, KdlIdentifier, KdlNode,
    KdlValue, XmlExportError, kdl_to_xml, unescape_xml_name,
};

/// One Tier A fact, so a KDL document and its XML export can be
/// compared without either side's spelling.
#[derive(Debug, PartialEq)]
enum Fact {
    Node {
        name: String,
        types: String,
        children_type: String,
    },
    Arg {
        kind: String,
        text: String,
        types: String,
    },
    Prop {
        key: String,
        key_types: String,
        kind: String,
        text: String,
        types: String,
    },
    End,
}

fn join(anns: &[KdlIdentifier]) -> String {
    anns.iter()
        .map(|a| a.value())
        .collect::<Vec<_>>()
        .join(&ANNOTATION_SEPARATOR.to_string())
}

fn float_text(x: f64) -> String {
    if x.is_nan() {
        "nan".into()
    } else if x == f64::INFINITY {
        "inf".into()
    } else if x == f64::NEG_INFINITY {
        "-inf".into()
    } else if x == 0.0 && x.is_sign_negative() {
        "-0".into()
    } else {
        let s = format!("{x:?}");
        if s.contains(['.', 'e', 'E']) {
            s
        } else {
            format!("{s}.0")
        }
    }
}

fn value_fact(v: &KdlValue) -> (String, String) {
    match v {
        KdlValue::String(s) => ("string".into(), s.clone()),
        KdlValue::Integer(i) => ("int".into(), i.to_string()),
        KdlValue::Float(x) => ("float".into(), float_text(*x)),
        KdlValue::Bool(b) => ("bool".into(), b.to_string()),
        KdlValue::Null => ("null".into(), String::new()),
    }
}

fn kdl_facts(nodes: &[KdlNode], out: &mut Vec<Fact>) {
    for n in nodes {
        out.push(Fact::Node {
            name: n.name().value().to_string(),
            types: join(n.annotations()),
            children_type: join(n.children_annotations()),
        });
        let mut props: Vec<&KdlEntry> = Vec::new();
        for e in n.entries() {
            if e.name().is_none() {
                let (kind, text) = value_fact(e.value());
                out.push(Fact::Arg {
                    kind,
                    text,
                    types: join(e.annotations()),
                });
            } else {
                props.push(e);
            }
        }
        props.sort_by(|a, b| a.name().unwrap().value().cmp(b.name().unwrap().value()));
        for e in props {
            let (kind, text) = value_fact(e.value());
            out.push(Fact::Prop {
                key: e.name().unwrap().value().to_string(),
                key_types: join(e.key_annotations()),
                kind,
                text,
                types: join(e.annotations()),
            });
        }
        kdl_facts(n.children().map(|c| c.nodes()).unwrap_or(&[]), out);
        out.push(Fact::End);
    }
}

fn kdl_attr<'a>(el: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    el.attribute((KDL_XML_NAMESPACE, name)).unwrap_or("")
}

fn xml_facts(parent: roxmltree::Node<'_, '_>, out: &mut Vec<Fact>) {
    for el in parent.children().filter(|c| c.is_element()) {
        element_facts(el, out);
    }
}

fn element_facts(el: roxmltree::Node<'_, '_>, out: &mut Vec<Fact>) {
    assert_ne!(el.tag_name().namespace(), Some(KDL_XML_NAMESPACE));
    out.push(Fact::Node {
        name: unescape_xml_name(el.tag_name().name()).expect("escaped name reverses"),
        types: kdl_attr(el, "type").to_string(),
        children_type: kdl_attr(el, "children-type").to_string(),
    });
    let mut props = Vec::new();
    for a in el.attributes() {
        if a.namespace() == Some(KDL_XML_NAMESPACE)
            && let Some(key) = a.name().strip_prefix("prop-")
        {
            props.push((
                key.to_string(),
                Fact::Prop {
                    key: key.to_string(),
                    key_types: String::new(),
                    kind: "string".into(),
                    text: a.value().to_string(),
                    types: String::new(),
                },
            ));
        }
    }
    let mut children = Vec::new();
    for c in el.children().filter(|c| c.is_element()) {
        let in_kdl = c.tag_name().namespace() == Some(KDL_XML_NAMESPACE);
        match (in_kdl, c.tag_name().name()) {
            (true, "arg") => out.push(Fact::Arg {
                kind: kdl_attr(c, "value-type").to_string(),
                text: c.text().unwrap_or("").to_string(),
                types: kdl_attr(c, "type").to_string(),
            }),
            (true, "prop") => {
                let key = c.attribute("name").unwrap().to_string();
                props.push((
                    key.clone(),
                    Fact::Prop {
                        key,
                        key_types: kdl_attr(c, "key-type").to_string(),
                        kind: kdl_attr(c, "value-type").to_string(),
                        text: c.text().unwrap_or("").to_string(),
                        types: kdl_attr(c, "type").to_string(),
                    },
                ));
            }
            (true, other) => panic!("unexpected kdl:{other}"),
            (false, _) => children.push(c),
        }
    }
    props.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(props.into_iter().map(|(_, f)| f));
    for c in children {
        element_facts(c, out);
    }
    out.push(Fact::End);
}

/// Exports `src`, checks the XML is well-formed with the document
/// element in the `kdl` namespace, and that it carries exactly the
/// document's Tier A facts.
fn assert_faithful(src: &str, what: &str) -> String {
    let doc = KdlDocument::parse_v2(src).unwrap_or_else(|e| panic!("{what}: {e}"));
    let xml = doc.to_xml().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(xml.ends_with('\n'), "{what}");
    let parsed = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("{what}: {e}\n{xml}"));
    let root = parsed.root_element();
    assert_eq!(root.tag_name().name(), "document", "{what}");
    assert_eq!(
        root.tag_name().namespace(),
        Some(KDL_XML_NAMESPACE),
        "{what}"
    );
    assert_eq!(kdl_attr(root, "version"), "2", "{what}");
    let mut want = Vec::new();
    kdl_facts(doc.nodes(), &mut want);
    let mut got = Vec::new();
    xml_facts(root, &mut got);
    assert_eq!(got, want, "{what}\n{xml}");
    assert_eq!(
        kdl_to_xml(src).unwrap(),
        xml,
        "{what}: export is deterministic"
    );
    xml
}

#[test]
fn worked_example() {
    let xml = kdl_to_xml("(t)pkg \"a&b\" 2 name=\"x\" n=(u8)7 {\n  \"1st\"\n}\n").unwrap();
    assert_eq!(
        xml,
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <kdl:document xmlns:kdl=\"{KDL_XML_NAMESPACE}\" kdl:version=\"2\">\
             <pkg kdl:type=\"t\" kdl:prop-name=\"x\">\
             <kdl:arg kdl:value-type=\"string\">a&amp;b</kdl:arg>\
             <kdl:arg kdl:value-type=\"int\">2</kdl:arg>\
             <kdl:prop name=\"n\" kdl:value-type=\"int\" kdl:type=\"u8\">7</kdl:prop>\
             <_x0031_st/></pkg></kdl:document>\n"
        )
    );
    assert_faithful(
        "(t)pkg \"a&b\" 2 name=\"x\" n=(u8)7 {\n  \"1st\"\n}\n",
        "worked example",
    );
}

#[test]
fn empty_document() {
    assert_eq!(
        kdl_to_xml("").unwrap(),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <kdl:document xmlns:kdl=\"{KDL_XML_NAMESPACE}\" kdl:version=\"2\"/>\n"
        )
    );
}

#[test]
fn corpus_documents_export_faithfully() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/canonical/round_trip");
    let mut exported = 0;
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "kdl"))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let src = fs::read_to_string(&path).unwrap();
        if name == "strings.kdl" {
            // Holds U+0000 and U+0001, which XML 1.0 cannot carry.
            assert!(matches!(
                kdl_to_xml(&src),
                Err(XmlExportError::UnrepresentableChar { .. })
            ));
            continue;
        }
        assert_faithful(&src, &name);
        exported += 1;
    }
    assert!(exported >= 8, "only {exported} corpus files exported");
}

#[test]
fn in_tree_kdl_files_export_faithfully() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    for rel in [
        "pkgs/roc/out-in.kdl",
        "pkgs/roc/platform.kdl",
        "pkgs/identity/config.kdl",
        "pkgs/identity/configuration/embed/config.kdl",
    ] {
        let Ok(src) = fs::read_to_string(root.join(rel)) else {
            eprintln!("{rel}: not present in this checkout");
            continue;
        };
        assert_faithful(&src, rel);
    }
}

#[test]
fn strings_keep_every_xml_character() {
    assert_faithful(
        "n \"tab\\there\" \"cr\\rlf\\n\" \"<&>\\\"'\" \"line\\u{2028}sep\" \"😀\" k=\"a\\tb\\r\\nc\\\"d<\"\n",
        "strings",
    );
}

// Known lossy edge 1: the argument/property split lives only in the
// `kdl` namespace, so a reader that ignores it sees plain elements.
#[test]
fn lossy_edge_arguments_and_properties_are_namespace_convention() {
    let xml = assert_faithful("n 1 (t)p=2 q=\"s\"\n", "edge 1");
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let n = doc.root_element().first_element_child().unwrap();
    let local: Vec<&str> = n
        .children()
        .filter(|c| c.is_element())
        .map(|c| c.tag_name().name())
        .collect();
    assert_eq!(local, ["arg", "prop"]);
    assert_eq!(n.attribute((KDL_XML_NAMESPACE, "prop-q")), Some("s"));
}

// Known lossy edge 2: integers past i64 and exact floats are text.
#[test]
fn lossy_edge_large_numbers_are_exact_text() {
    let xml = assert_faithful(
        "n 170141183460469231731687303715884105727 -170141183460469231731687303715884105728 0.1\n",
        "edge 2",
    );
    assert!(xml.contains(">170141183460469231731687303715884105727<"));
    assert!(xml.contains(">-170141183460469231731687303715884105728<"));
    assert!(xml.contains(">0.1<"));
}

// Known lossy edge 3: -0, inf, -inf and nan are text.
#[test]
fn lossy_edge_special_floats_are_text() {
    let xml = assert_faithful("n -0.0 #inf #-inf #nan\n", "edge 3");
    for t in [">-0<", ">inf<", ">-inf<", ">nan<"] {
        assert!(xml.contains(t), "{t} in {xml}");
    }
}

// Known lossy edge 4: names that are not XML names are escaped, and
// only this scheme reverses them.
#[test]
fn lossy_edge_names_are_escaped() {
    let xml = assert_faithful(
        "\"1st\"\n\"a:b\"\nxmlish\n\"\"\n\"with space\"\n_x\n\"é\"\n\"😀\"\n",
        "edge 4",
    );
    for tag in [
        "<_x0031_st",
        "<_x0078_mlish",
        "<_x_",
        "<with_x0020_space",
        "<_x005F_x",
    ] {
        assert!(xml.contains(tag), "{tag} in {xml}");
    }
    // The node with a property whose key is not an XML name falls back
    // to the element form.
    let xml = assert_faithful("n \"a b\"=1 \"_x\"=\"v\" (t)\"k\"=\"v\"\n", "edge 4 props");
    assert!(xml.contains("<kdl:prop name=\"_x\" kdl:value-type=\"string\">v</kdl:prop>"));
}

// Known lossy edge 5: several annotations are joined with the
// separator, and an annotation holding the separator is refused.
#[test]
fn lossy_edge_annotation_lists_join_or_refuse() {
    let xml = assert_faithful(
        "kdlx version=1 extensions=\"multi-annotation prop-key-annotation children-annotation\"\n\
         (a)(b)n (c)(d)\"x\" (k1)(k2)p=1 (e)(f){\n  c\n}\n",
        "edge 5",
    );
    assert!(xml.contains("kdl:type=\"a,b\""));
    assert!(xml.contains("kdl:children-type=\"e,f\""));
    assert!(xml.contains("kdl:key-type=\"k1,k2\""));
    for src in ["(\"a,b\")n\n", "n (\"x,y\")1\n"] {
        assert!(
            matches!(
                kdl_to_xml(src),
                Err(XmlExportError::AnnotationSeparator { .. })
            ),
            "{src}"
        );
    }
}

// Known lossy edge: an empty children block reads like no block.
#[test]
fn lossy_edge_empty_children_block_is_lost() {
    assert_eq!(kdl_to_xml("n {}\n").unwrap(), kdl_to_xml("n\n").unwrap());
}

#[test]
fn refusals() {
    assert!(matches!(
        kdl_to_xml("n \"\\u{1}\"\n"),
        Err(XmlExportError::UnrepresentableChar { code_point: 1, .. })
    ));
    assert!(matches!(
        kdl_to_xml("n \"\\u{FFFE}\"\n"),
        Err(XmlExportError::UnrepresentableChar { .. })
    ));
    assert!(matches!(
        kdl_to_xml("n a=1 a=2\n"),
        Err(XmlExportError::DuplicateProperty { .. })
    ));
    assert!(matches!(kdl_to_xml("n \""), Err(XmlExportError::Parse(_))));
}

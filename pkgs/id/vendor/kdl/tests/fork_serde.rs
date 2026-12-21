//! Serde shape tests for annotation lists (#5753, Packet B).

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, PartialEq)]
struct Root {
    item: Item,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Item {
    #[serde(rename = "@annotations")]
    annotations: Vec<String>,
    #[serde(rename = "@children-annotations")]
    children_annotations: Vec<String>,
    #[serde(rename = "#0#type")]
    value_annotations: Vec<String>,
    #[serde(rename = "#@label#type")]
    property_value_annotations: Vec<String>,
    #[serde(rename = "#@label")]
    label: String,
    child: bool,
}

/// The serializable mirror of [`Item`]: same reserved field names, plus
/// the `#0` argument the entry annotations attach to. Field order puts
/// each entry before the annotation field that targets it.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct SerializableItem {
    #[serde(rename = "@annotations")]
    annotations: Vec<String>,
    #[serde(rename = "@children-annotations")]
    children_annotations: Vec<String>,
    #[serde(rename = "#0")]
    value: i64,
    #[serde(rename = "#0#type")]
    value_annotations: Vec<String>,
    #[serde(rename = "#@label")]
    label: String,
    #[serde(rename = "#@label#type")]
    property_value_annotations: Vec<String>,
    child: bool,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct SerializableRoot {
    item: SerializableItem,
}

#[test]
fn annotation_lists_are_arrays_and_reserved_fields_round_trip() {
    let input = r#"
        (root-a)(root-b)item (arg-a)(arg-b)42 label=(value-a)(value-b)"text" (children-a)(children-b) {
            child
        }
    "#;

    let actual: Root = kdl::de::from_str(input).expect("annotated KDL should deserialize");
    assert_eq!(
        actual,
        Root {
            item: Item {
                annotations: vec!["root-a".into(), "root-b".into()],
                children_annotations: vec!["children-a".into(), "children-b".into()],
                value_annotations: vec!["arg-a".into(), "arg-b".into()],
                property_value_annotations: vec!["value-a".into(), "value-b".into()],
                label: "text".into(),
                child: true,
            },
        }
    );
}

#[test]
fn single_annotations_still_deserialize_as_one_element_arrays() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Annotated {
        #[serde(rename = "@annotations")]
        annotations: Vec<String>,
        #[serde(rename = "#0#type")]
        value_annotations: Vec<String>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Root {
        root: Annotated,
    }

    let actual: Root = kdl::de::from_str("(node)root (value)1").unwrap();
    assert_eq!(actual.root.annotations, ["node"]);
    assert_eq!(actual.root.value_annotations, ["value"]);
}

#[test]
fn serializing_reserved_fields_emits_annotations() {
    let root = SerializableRoot {
        item: SerializableItem {
            annotations: vec!["root-a".into(), "root-b".into()],
            children_annotations: vec!["children-a".into(), "children-b".into()],
            value: 42,
            value_annotations: vec!["arg-a".into(), "arg-b".into()],
            label: "text".into(),
            property_value_annotations: vec!["value-a".into(), "value-b".into()],
            child: true,
        },
    };

    let rendered = kdl::se::to_string(&root).expect("annotated struct should serialize");
    for fragment in [
        "(root-a)(root-b)item",
        "(arg-a)(arg-b)42",
        // The serializer renders a string that is a valid bare
        // identifier without quotes.
        "label=(value-a)(value-b)text",
        "(children-a)(children-b)",
        "child",
    ] {
        assert!(
            rendered.contains(fragment),
            "rendered document should contain {fragment:?}:\n{rendered}"
        );
    }
}

#[test]
fn annotation_round_trip_is_a_fixed_point() {
    let input = r#"
        (root-a)(root-b)item (arg-a)(arg-b)42 label=(value-a)(value-b)"text" (children-a)(children-b) {
            child
        }
    "#;

    let first: SerializableRoot =
        kdl::de::from_str(input).expect("annotated KDL should deserialize");
    let rendered = kdl::se::to_string(&first).expect("annotated struct should serialize");
    let second: SerializableRoot =
        kdl::de::from_str(&rendered).expect("rendered KDL should deserialize again");
    assert_eq!(first, second);
}

#[test]
fn triple_shaped_document_survives_a_serde_round_trip() {
    // The #17134 acceptance shape: a node whose annotations read as a
    // subject/predicate pair, carrying one annotated argument.
    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Triple {
        #[serde(rename = "@annotations")]
        annotations: Vec<String>,
        #[serde(rename = "#0")]
        object: String,
        #[serde(rename = "#0#type")]
        object_annotations: Vec<String>,
    }
    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Doc {
        triple: Triple,
    }

    // The issue's literal example spells the second annotation
    // `predicate#knows`; a `#` cannot appear in a bare identifier in
    // the v2 grammar this fork parses, so the same shape is exercised
    // here with plain identifiers.
    let input = "(subject)(predicate)triple (person)(agent)alice";
    let first: Doc = kdl::de::from_str(input).expect("triple should deserialize");
    assert_eq!(first.triple.annotations, ["subject", "predicate"]);
    assert_eq!(first.triple.object_annotations, ["person", "agent"]);

    let rendered = kdl::se::to_string(&first).expect("triple should serialize");
    let second: Doc = kdl::de::from_str(&rendered).expect("rendered triple should parse");
    assert_eq!(first, second);
}

#[test]
fn entry_annotations_may_be_declared_before_their_entry() {
    // Annotation fields serialize in declaration order; one that names an
    // entry serialized later in the same struct is applied once the entry
    // exists, not dropped.
    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct OutOfOrder {
        #[serde(rename = "#0#type")]
        value_annotations: Vec<String>,
        #[serde(rename = "#0")]
        value: i64,
    }
    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Root {
        node: OutOfOrder,
    }

    let root = Root {
        node: OutOfOrder {
            value_annotations: vec!["early".into()],
            value: 7,
        },
    };
    let rendered = kdl::se::to_string(&root).expect("out-of-order fields should serialize");
    let back: Root = kdl::de::from_str(&rendered).expect("rendered KDL should parse");
    assert_eq!(back, root);
}

#[test]
fn entry_annotations_for_a_missing_entry_are_an_error() {
    #[derive(Debug, Serialize)]
    struct Dangling {
        #[serde(rename = "#0#type")]
        value_annotations: Vec<String>,
    }
    #[derive(Debug, Serialize)]
    struct Root {
        node: Dangling,
    }

    let root = Root {
        node: Dangling {
            value_annotations: vec!["orphan".into()],
        },
    };
    let err = kdl::se::to_string(&root).expect_err("dangling entry annotations must error");
    assert!(
        err.to_string().contains("#0#type"),
        "error should name the field: {err}"
    );
}

#[test]
fn property_key_annotations_are_not_created_as_serde_map_keys() {
    #[derive(Debug, Deserialize, PartialEq)]
    struct Props {
        value: String,
    }
    #[derive(Debug, Deserialize, PartialEq)]
    struct Root {
        root: Props,
    }

    let actual: Root = kdl::de::from_str("root (key-annotation)value=ok").unwrap();
    assert_eq!(actual.root, Props { value: "ok".into() });
}

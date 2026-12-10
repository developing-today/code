//! The annotation payload convention and its triples (#5753 decision
//! record Q1–Q2). Fork addition (#5753 Packet B).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kdl::{
    AnnotationPayload, KdlDocument, KdlIdentifier, Triple, TripleObject, annotation_triples,
    declaration_triples,
};

fn t(s: u32, p: &str, o: TripleObject<u32>) -> Triple<u32> {
    Triple {
        subject: s,
        predicate: p.to_string(),
        object: o,
    }
}

fn text(s: &str) -> TripleObject<u32> {
    TripleObject::Text(s.to_string())
}

fn counter(start: u32) -> impl FnMut() -> u32 {
    let mut next = start;
    move || {
        next += 1;
        next
    }
}

#[test]
fn the_record_worked_example() {
    // `(subject)character "Brian"` with `(predicate#NotVeryWell)"writesBooks"`.
    let doc = KdlDocument::parse_v2(
        "(subject)character \"Brian\" (\"predicate#NotVeryWell\")\"writesBooks\"\n",
    )
    .unwrap();
    let entry = &doc.nodes()[0].entries()[1];
    let got = annotation_triples(&1, entry.annotations(), counter(1));
    assert_eq!(
        got,
        [
            t(1, "annotation", TripleObject::Node(2)),
            t(2, "position", TripleObject::Int(0)),
            t(2, "name", text("predicate")),
            t(2, "param", text("NotVeryWell")),
            t(2, "payload", text("predicate#NotVeryWell")),
        ]
    );
}

#[test]
fn namespaces_keyed_and_several_positional_parameters() {
    let anns = [
        KdlIdentifier::from("document:object"),
        KdlIdentifier::from("object#book#paper#author:BrianGriffin"),
    ];
    let got = annotation_triples(&1, &anns, counter(1));
    assert_eq!(
        got,
        [
            t(1, "annotation", TripleObject::Node(2)),
            t(2, "position", TripleObject::Int(0)),
            t(2, "name", text("object")),
            t(2, "namespace", text("document")),
            t(2, "payload", text("document:object")),
            t(1, "annotation", TripleObject::Node(3)),
            t(3, "position", TripleObject::Int(1)),
            t(3, "name", text("object")),
            t(3, "param", TripleObject::Node(4)),
            t(4, "param-position", TripleObject::Int(0)),
            t(4, "value", text("book")),
            t(3, "param", TripleObject::Node(5)),
            t(5, "param-position", TripleObject::Int(1)),
            t(5, "value", text("paper")),
            t(3, "param:author", text("BrianGriffin")),
            t(3, "payload", text("object#book#paper#author:BrianGriffin")),
        ]
    );
}

#[test]
fn a_bare_name_is_a_type_hint() {
    let got = annotation_triples(&1, &[KdlIdentifier::from("u8")], counter(1));
    assert_eq!(
        got,
        [
            t(1, "annotation", TripleObject::Node(2)),
            t(2, "position", TripleObject::Int(0)),
            t(2, "name", text("u8")),
            t(2, "payload", text("u8")),
        ]
    );
    assert!(annotation_triples(&1, &[], counter(1)).is_empty());
}

#[test]
fn the_reading_is_lossless() {
    // Every string renders back exactly, including separators in odd
    // places, empty pieces and non-ASCII text.
    let alphabet = ['a', 'b', ':', '#', 'é', ' '];
    let mut seed: u64 = 0x5753_0b0b;
    for _ in 0..5000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let len = (seed % 9) as usize;
        let s: String = (0..len)
            .map(|i| alphabet[((seed >> (i * 3)) % alphabet.len() as u64) as usize])
            .collect();
        let p = AnnotationPayload::parse(&s);
        assert_eq!(p.render(), s);
        assert!(!p.path.is_empty());
        assert_eq!(p.params.len(), s.matches('#').count());
    }
}

#[test]
fn the_declaration_is_document_metadata() {
    let doc = KdlDocument::parse_v2(
        "kdlx version=1 extensions=\"multi-annotation children-annotation\"\n(a)(b)n\n",
    )
    .unwrap();
    assert_eq!(
        declaration_triples(&0u32, &doc),
        [
            t(0, "kdlx-version", TripleObject::Int(1)),
            t(0, "extension", text("multi-annotation")),
            t(0, "extension", text("children-annotation")),
        ]
    );
    let plain = KdlDocument::parse_v2("n\n").unwrap();
    assert!(declaration_triples(&0u32, &plain).is_empty());
}

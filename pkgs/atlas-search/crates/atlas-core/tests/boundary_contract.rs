//! Contract tests for `atlas_core::boundary`.

use atlas_core::boundary::{split_by_boundaries, ClassificationSegment};
use atlas_core::filters::Sensitivity;

#[test]
fn split_by_boundaries_tiles_source_exactly() {
    let source = "public intro | private body";
    let segments = [
        ClassificationSegment::certain(0, 15, Sensitivity::Public),
        ClassificationSegment::certain(15, source.len(), Sensitivity::Private),
    ];
    let chunks = split_by_boundaries(source, &segments);
    assert!(!chunks.is_empty());

    let reconstructed: String = chunks.iter().map(|c| c.text(source)).collect();
    assert_eq!(reconstructed, source);
    assert_eq!(chunks.first().unwrap().start, 0);
    assert_eq!(chunks.last().unwrap().end, source.len());
}

#[test]
fn uncertain_segment_is_marked_uncertain() {
    let source = "ambiguous token line";
    let seg = ClassificationSegment::uncertain(0, source.len(), Sensitivity::Public);
    assert!(!seg.certain);

    let chunks = split_by_boundaries(source, &[seg]);
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].uncertain);
    assert_eq!(chunks[0].text(source), source);
}

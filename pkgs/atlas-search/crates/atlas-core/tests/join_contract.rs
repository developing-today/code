//! Contract tests for `atlas_core::join`.

use atlas_core::join::{Paragraph, Span, SpanOccurrence, SpanTable};

#[test]
fn paragraph_bounds_and_span_table_insertion() {
    let p = Paragraph::new(4, 14);
    assert_eq!(p.len(), 10);
    assert!(!p.is_empty());

    let empty = Paragraph::new(5, 5);
    assert!(empty.is_empty());

    let whole = Paragraph::whole(b"hello world");
    assert_eq!(whole.len(), 11);

    let mut table = SpanTable::new();
    table.add_span(Span::live(1, b"hello".to_vec()));
    table.add_span(Span::tombstoned(2, b"gone".to_vec()));
    table.add_occurrence(SpanOccurrence::new(1, 10, 0, 5));
}

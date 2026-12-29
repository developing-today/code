//! `BlockList` oracle: `BlockLookupFailure` operator labels.
//!
//! Refs #10192

use id_core::block_list::BlockLookupFailure;

#[test]
fn failure_variants_expose_expected_operator_labels() {
    assert_eq!(BlockLookupFailure::Corrupt.as_str(), "corrupt block row");
    assert_eq!(
        BlockLookupFailure::Storage.as_str(),
        "block storage read failed"
    );
    assert_eq!(
        BlockLookupFailure::Unavailable.as_str(),
        "block list unavailable"
    );
}

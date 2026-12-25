#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{ByteRange, IdUriV2};

#[test]
fn valid_canonical_byte_ranges_strip_suffix_from_segments() {
    let zero = IdUriV2::parse("id://node.example/bytes/0-0").unwrap();
    assert_eq!(zero.segments, [] as [std::string::String; 0]);
    assert_eq!(zero.byte_range, Some(ByteRange { start: 0, end: 0 }));
    assert_eq!(zero.to_string(), "id://node.example/bytes/0-0");

    let max = format!("id://node.example/blob/x/bytes/0-{}", u64::MAX);
    let parsed_max = IdUriV2::parse(&max).unwrap();
    assert_eq!(parsed_max.segments, vec!["blob", "x"]);
    assert_eq!(
        parsed_max.byte_range,
        Some(ByteRange {
            start: 0,
            end: u64::MAX
        })
    );
    assert_eq!(parsed_max.to_string(), max);
}

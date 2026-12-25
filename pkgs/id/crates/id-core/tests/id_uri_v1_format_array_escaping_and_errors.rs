#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::id_uri_format::format_array;
use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn format_array_escapes_namespace_and_slots_and_roundtrips() {
    let addr = ArrayAddress::new(vec![None, Some(Vec::new()), Some(b"a/b%c".to_vec())]);
    let formatted = format_array("r_1", "space/one", &addr).unwrap();
    assert_eq!(formatted, "id://r_1/space%2Fone/v1/array/~/b./b.a%2Fb%25c");
    let reparsed = parse(&formatted).unwrap();
    assert_eq!(reparsed.format(), formatted);
}

#[test]
fn format_array_rejects_bad_alias_and_empty_or_dot_namespaces() {
    let empty = ArrayAddress::empty();
    assert_eq!(
        format_array("BadAlias", "ns", &empty),
        Err(UriParseError::InvalidResolverAlias)
    );
    assert_eq!(
        format_array("local", "", &empty),
        Err(UriParseError::EmptyNamespace)
    );
    assert_eq!(
        format_array("local", ".", &empty),
        Err(UriParseError::DotSegmentNamespace)
    );
    assert_eq!(
        format_array("local", "..", &empty),
        Err(UriParseError::DotSegmentNamespace)
    );
}

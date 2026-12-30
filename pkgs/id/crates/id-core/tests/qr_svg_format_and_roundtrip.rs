#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{EcLevel, QUIET_ZONE, decode_svg, encode_with_ec, svg, svg_with_ec};

#[test]
fn svg_format_and_decode_svg_roundtrip_across_ec_levels() {
    for sample in ["hello", "1234567890", "UTF-8 ✓ payload"] {
        let default_svg = svg(sample).unwrap();
        assert!(default_svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(default_svg.contains("shape-rendering=\"crispEdges\""));
        assert!(default_svg.contains(&format!("translate({QUIET_ZONE} {QUIET_ZONE})")));
        assert!(default_svg.ends_with("</svg>"));
        assert_eq!(decode_svg(&default_svg).unwrap(), sample);

        for ec in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
            let m = encode_with_ec(sample, ec).unwrap();
            let rendered = svg_with_ec(sample, ec).unwrap();
            assert_eq!(rendered, m.to_svg());
            let total = m.size + 2 * QUIET_ZONE;
            assert!(rendered.contains(&format!("viewBox=\"0 0 {total} {total}\"")));
            assert_eq!(decode_svg(&rendered).unwrap(), sample);
        }
    }
}

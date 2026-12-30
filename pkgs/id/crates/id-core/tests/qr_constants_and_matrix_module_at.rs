#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{D1_MAX_VERSION, D1_PORTABLE_PREFIX, QUIET_ZONE, encode};

#[test]
fn qr_constants_match_contract() {
    assert_eq!(QUIET_ZONE, 4);
    assert_eq!(D1_PORTABLE_PREFIX, "id://any/graph/v2/");
    assert_eq!(D1_MAX_VERSION, 10);
}

#[test]
fn module_at_matches_grid_and_returns_false_out_of_bounds() {
    let m = encode("bounds-check").unwrap();
    assert_eq!(m.size, 17 + 4 * usize::from(m.version));
    assert_eq!(m.modules.len(), m.size * m.size);

    for y in 0..m.size {
        for x in 0..m.size {
            assert_eq!(m.module_at(x, y), m.modules[y * m.size + x]);
        }
    }
    assert!(!m.module_at(m.size, 0));
    assert!(!m.module_at(0, m.size));
    assert!(!m.module_at(usize::MAX, usize::MAX));
}

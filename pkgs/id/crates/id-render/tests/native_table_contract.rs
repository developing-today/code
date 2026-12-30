#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::native_table::{
    CONTROL_ROWS, PLATFORMS, ROLE_ROWS, control_row, is_platform, role_row, spacing_rendering,
    variant_control,
};

#[test]
fn native_table_platforms_and_control_rows_are_consistent() {
    assert_eq!(PLATFORMS, &["mac", "windows", "gnome"]);
    for &p in PLATFORMS {
        assert!(is_platform(p));
    }
    assert!(!is_platform("web"));
    assert!(!is_platform("gui"));

    for row in CONTROL_ROWS {
        let found = control_row(row.kind).unwrap();
        for &p in PLATFORMS {
            assert!(!found.control_on(p).is_empty());
        }
    }
    assert!(control_row("nonexistent-kind").is_none());
    assert!(variant_control("nonexistent-kind", None, "mac").is_none());
}

#[test]
fn native_table_role_rows_and_spacing_rendering_behave_predictably() {
    assert!(!ROLE_ROWS.is_empty());
    for row in ROLE_ROWS {
        let found = role_row(row.property, row.token).unwrap();
        assert_eq!(found.mac, row.mac);
        assert_eq!(found.windows, row.windows);
        assert_eq!(found.gnome, row.gnome);
    }
    assert!(spacing_rendering("unknown-prop", "md", "mac").is_none());
}

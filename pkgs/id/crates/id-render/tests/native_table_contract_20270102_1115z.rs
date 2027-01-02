//! Contract tests for `id_render::native_table` cross-platform OS control mappings (Refs #5852).

use std::collections::BTreeSet;

use id_render::native_table::{
    CONTROL_ROWS, PLATFORMS, ROLE_ROWS, control_row, is_platform, platform_default_count, role_row,
    roles_for_property, spacing_rendering, supports_kind, variant_control,
};

#[test]
fn platforms_and_control_rows_cover_mac_windows_gnome_without_duplicates() {
    assert_eq!(PLATFORMS, &["mac", "windows", "gnome"]);
    for platform in PLATFORMS {
        assert!(is_platform(platform));
    }
    for non_native in ["web", "android", "ios", "tui", ""] {
        assert!(!is_platform(non_native));
    }

    let mut seen_kinds = BTreeSet::new();
    for row in CONTROL_ROWS {
        assert!(
            seen_kinds.insert(row.kind),
            "duplicate native control kind: {}",
            row.kind
        );
        assert_eq!(control_row(row.kind), Some(row));
        assert!(supports_kind(row.kind));
        assert_eq!(row.control_on("mac"), row.mac);
        assert_eq!(row.control_on("windows"), row.windows);
        assert_eq!(row.control_on("gnome"), row.gnome);
        // Unknown platform falls back to mac control per ControlRow::control_on.
        assert_eq!(row.control_on("other"), row.mac);
        for platform in PLATFORMS {
            assert!(!row.control_on(platform).is_empty());
        }
    }
    assert_eq!(control_row("unknown-native-kind"), None);
    assert!(!supports_kind("unknown-native-kind"));
}

#[test]
fn variant_control_resolves_field_preference_and_split_across_all_native_platforms() {
    for kind in ["field", "preference", "split"] {
        assert!(supports_kind(kind));
    }

    for field_kind in ["text", "password", "number", "date", "file"] {
        assert_eq!(
            variant_control("field", Some(field_kind), "mac"),
            Some("text field")
        );
        assert_eq!(
            variant_control("field", Some(field_kind), "windows"),
            Some("TextBox")
        );
        assert_eq!(
            variant_control("field", Some(field_kind), "gnome"),
            Some("GtkEntry")
        );
    }

    assert_eq!(
        variant_control("field", Some("checkbox"), "mac"),
        Some("checkbox")
    );
    assert_eq!(
        variant_control("preference", Some("toggle"), "windows"),
        Some("CheckBox")
    );
    assert_eq!(
        variant_control("preference", Some("toggle"), "gnome"),
        Some("GtkCheckButton")
    );

    assert_eq!(
        variant_control("field", Some("choice"), "mac"),
        Some("pop-up button")
    );
    assert_eq!(
        variant_control("preference", Some("choice"), "windows"),
        Some("ComboBox")
    );
    assert_eq!(
        variant_control("preference", Some("choice"), "gnome"),
        Some("GtkDropDown")
    );

    assert_eq!(
        variant_control("preference", Some("number"), "mac"),
        Some("number field")
    );
    assert_eq!(
        variant_control("preference", Some("number"), "windows"),
        Some("NumberBox")
    );
    assert_eq!(
        variant_control("preference", Some("number"), "gnome"),
        Some("GtkSpinButton")
    );

    assert_eq!(variant_control("split", None, "mac"), Some("HStack"));
    assert_eq!(
        variant_control("split", Some("h"), "windows"),
        Some("horizontal StackPanel")
    );
    assert_eq!(
        variant_control("split", Some("v"), "gnome"),
        Some("vertical GtkBox")
    );
    assert_eq!(variant_control("split", Some("diagonal"), "mac"), None);
    assert_eq!(variant_control("button", Some("primary"), "mac"), None);
}

#[test]
fn role_rows_and_platform_default_markers_match_decision_5852() {
    let mut seen = BTreeSet::new();
    for row in ROLE_ROWS {
        assert!(
            seen.insert((row.property, row.token)),
            "duplicate native role row ({}, {})",
            row.property,
            row.token
        );
        assert_eq!(role_row(row.property, row.token), Some(row));
        for platform in PLATFORMS {
            let rendering = row.rendering_on(platform);
            assert_eq!(row.is_platform_default_on(platform), rendering.is_none());
            if let Some(label) = rendering {
                assert!(!label.is_empty());
            }
        }
    }

    // All three corner tokens are explicit platform-default on every native platform.
    let corners: Vec<_> = roles_for_property("corner").collect();
    assert_eq!(corners.len(), 3);
    for corner in corners {
        for platform in PLATFORMS {
            assert!(corner.is_platform_default_on(platform));
        }
    }

    // Density is platform-default on GNOME, mapped on macOS and Windows.
    let densities: Vec<_> = roles_for_property("density").collect();
    assert_eq!(densities.len(), 2);
    for density in densities {
        assert!(density.is_platform_default_on("gnome"));
        assert!(!density.is_platform_default_on("mac"));
        assert!(!density.is_platform_default_on("windows"));
    }

    // Platform-default counts: mac = 4 (border-focus + 3 corners),
    // windows = 5 (+ destructive emphasis), gnome = 6 (+ 2 density roles).
    assert_eq!(platform_default_count("mac"), 4);
    assert_eq!(platform_default_count("windows"), 5);
    assert_eq!(platform_default_count("gnome"), 6);
}

#[test]
fn spacing_rendering_formats_platform_units_and_rejects_out_of_range_tokens() {
    for n in 0..=8u8 {
        let token = format!("space-{n}");
        assert_eq!(
            spacing_rendering("pad", &token, "mac").as_deref(),
            Some(format!("space-{n} in points").as_str())
        );
        assert_eq!(
            spacing_rendering("gap", &token, "windows").as_deref(),
            Some(format!("space-{n} in effective pixels (4-unit grid)").as_str())
        );
        assert_eq!(
            spacing_rendering("pad", &token, "gnome").as_deref(),
            Some(format!("space-{n} in pixels (libadwaita spacing scale)").as_str())
        );
        assert_eq!(spacing_rendering("tone", &token, "mac"), None);
    }
    for bad in ["space-9", "space-100", "space--1", "space-", "pad-2"] {
        assert_eq!(spacing_rendering("pad", bad, "mac"), None);
        assert_eq!(spacing_rendering("gap", bad, "windows"), None);
        assert_eq!(spacing_rendering("pad", bad, "gnome"), None);
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::TypedLocator;
use id_core::vfs_location::{default_display_path, derive_filename, derive_host};

#[test]
fn derive_host_and_default_display_path_cover_all_three_locator_kinds() {
    let laptop = TypedLocator::parse_tagged("laptop/mbp-1/Users/drew/notes.md").unwrap();
    assert_eq!(derive_host(&laptop), "mbp-1");
    assert_eq!(
        default_display_path(&laptop).as_deref(),
        Some("/Users/drew/notes.md")
    );

    let r2 = TypedLocator::parse_tagged("r2/acct-1/photos/2026/img.png").unwrap();
    assert_eq!(derive_host(&r2), "r2:acct-1/photos");
    assert_eq!(
        default_display_path(&r2).as_deref(),
        Some("/2026/img.png")
    );

    let drive =
        TypedLocator::parse_tagged("drive/acct-2/file-99/https://drive.example/file-99").unwrap();
    assert_eq!(derive_host(&drive), "drive:acct-2");
    assert_eq!(default_display_path(&drive), None);
}

#[test]
fn derive_filename_handles_plain_archive_root_and_trailing_slash_paths() {
    assert_eq!(derive_filename("/a/b/photo.jpg").as_deref(), Some("photo.jpg"));
    assert_eq!(
        derive_filename("/backup/2026.tar!/nested/clip.mp4").as_deref(),
        Some("clip.mp4")
    );
    assert_eq!(
        derive_filename("/a.tar!/b.tar!/leaf.txt").as_deref(),
        Some("leaf.txt")
    );
    assert_eq!(derive_filename("/dir/"), None);
    assert_eq!(derive_filename("/"), None);
    assert_eq!(derive_filename("/a.tar!/dir/"), None);
}

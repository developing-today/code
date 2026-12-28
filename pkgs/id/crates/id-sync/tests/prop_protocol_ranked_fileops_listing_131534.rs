//! Property-based tests spanning `protocol::ranked` and `fileops`
//! (`id-sync`, Wave 2).

use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn ranked_find_window_bounds_and_count_mode(
        rows in 0_u32..=MAX_FIND_ROWS,
        excess in 1_u32..1024,
        query in "[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(rows).rows(), rows);
        prop_assert_eq!(FindWindow::Last(rows).rows(), rows);

        let ok_first = RankedFind::new(&query, true, Some(FindWindow::First(rows)), &[]);
        prop_assert!(ok_first.is_ok());
        let ok_last = RankedFind::new(&query, false, Some(FindWindow::Last(rows)), &[]);
        prop_assert!(ok_last.is_ok());

        let count_find = RankedFind::new(&query, true, Some(FindWindow::Count), &[])
            .map_err(failed("count window constructs"))?;
        let (total, matches) = count_find.finish();
        prop_assert_eq!(total, 0);
        prop_assert!(matches.is_empty());

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new(&query, true, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new(&query, true, Some(FindWindow::Last(over)), &[]).is_err());
    }

    #[test]
    fn fileops_validate_name_and_archive_timestamp_invariants(
        stem in "[a-zA-Z0-9_-]{1,20}",
        ext in "[a-z0-9]{1,6}",
        ts in 0_u64..10_000_000_000,
    ) {
        let clean_name = format!("{stem}.{ext}");
        prop_assert!(FileOps::validate_name(&clean_name).is_ok());
        prop_assert_eq!(archive_tag_timestamp(&clean_name), None);

        let suffix_archive = format!("{clean_name}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&suffix_archive), Some(ts));
        prop_assert!(
            matches!(
                FileOps::validate_name(&suffix_archive),
                Err(FileOpError::ReservedArchiveName(ref name)) if name == &suffix_archive
            ),
            "expected ReservedArchiveName"
        );

        let dir_archive = format!(".archive/{ts}/{clean_name}");
        prop_assert_eq!(archive_tag_timestamp(&dir_archive), Some(ts));
        prop_assert!(
            matches!(
                FileOps::validate_name(&dir_archive),
                Err(FileOpError::ReservedArchiveName(ref name)) if name == &dir_archive
            ),
            "expected ReservedArchiveName"
        );

        prop_assert!(matches!(FileOps::validate_name("   "), Err(FileOpError::EmptyName)), "expected EmptyName");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("/{clean_name}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{stem}/../{ext}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("C:{clean_name}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err");
    }
}

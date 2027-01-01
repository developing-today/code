//! Property-based tests for `id_sync::registry_query` public value types.

use id_sync::registry_query::{ListFreshness, RowFreshness, StaleList, Standing};
use proptest::prelude::*;

proptest! {
    #[test]
    fn stale_list_display_reports_seq_age_and_bound(
        registry_key in any::<[u8; 32]>(),
        seq in any::<u64>(),
        published_at in any::<u64>(),
        copy_age in any::<u64>(),
        bound in any::<u64>(),
    ) {
        let list = ListFreshness {
            registry_key,
            seq,
            published_at,
            copy_age,
        };
        let stale = StaleList { list, bound };
        let rendered = stale.to_string();

        prop_assert!(rendered.contains(&format!("seq {seq}")));
        prop_assert!(rendered.contains(&format!("published at {published_at}")));
        prop_assert!(rendered.contains(&format!("{copy_age}s old")));
        prop_assert!(rendered.contains(&format!("{bound}s announcement lifetime")));
    }

    #[test]
    fn row_and_list_freshness_preserve_equality_and_clone(
        seq in any::<u64>(),
        issued_at in any::<u64>(),
        age in any::<u64>(),
        registry_key in any::<[u8; 32]>(),
    ) {
        let row = RowFreshness { seq, issued_at, age };
        prop_assert_eq!(row, row.clone());

        let list = ListFreshness {
            registry_key,
            seq,
            published_at: issued_at,
            copy_age: age,
        };
        prop_assert_eq!(list, list.clone());
    }

    #[test]
    fn standing_variants_are_distinct_and_reflexive(
        seq in any::<u64>(),
        ts in any::<u64>(),
        registry_seq in any::<u64>(),
        reason in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let listed = Standing::Listed {
            seq,
            included_at: ts,
            registry_seq,
        };
        let delisted = Standing::Delisted {
            removed_at: ts,
            reason,
            registry_seq,
        };
        let silent = Standing::Silent;

        prop_assert_eq!(listed.clone(), listed);
        prop_assert_eq!(delisted.clone(), delisted);
        prop_assert_eq!(silent.clone(), silent);
        prop_assert_ne!(listed.clone(), delisted.clone());
        prop_assert_ne!(listed, silent.clone());
        prop_assert_ne!(delisted, silent);
    }
}

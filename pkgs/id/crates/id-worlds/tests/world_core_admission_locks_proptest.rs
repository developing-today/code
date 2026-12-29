#![allow(missing_docs)]

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{Authority, LockTest, WorldCore, WorldLimits, WorldLockInfo};
use proptest::prelude::*;

fn subject_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,31}"
}

fn tag_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}"
}

proptest! {
    #[test]
    fn fresh_world_core_has_empty_tags_for_any_subject(
        world_id in "[a-z][a-z0-9-]{0,24}",
        subject in subject_name(),
    ) {
        let core = WorldCore::new(world_id, WorldLimits::default());
        prop_assert!(core.is_ok());
        if let Ok(core) = core {
            prop_assert!(core.tags_of(&subject).is_empty());
        }
    }

    #[test]
    fn verb_all_roundtrips_through_name_and_from_name(idx in 0_usize..5_usize) {
        let verb = Verb::ALL[idx];
        let name = verb.name();
        prop_assert!(!name.is_empty());
        prop_assert_eq!(Verb::from_name(name), Some(verb));
    }

    #[test]
    fn world_lock_info_and_lock_test_preserve_equality_and_debug(
        verb_idx in 0_usize..5_usize,
        tag in tag_name(),
        version in 1_u64..=10_000_u64,
        locked in any::<bool>(),
        admitted in any::<bool>(),
        negate in any::<bool>(),
    ) {
        let verb = Verb::ALL[verb_idx];
        let base_expr = LockExpr::Tag(tag);
        let expr = if negate {
            LockExpr::Not(Box::new(base_expr))
        } else {
            base_expr
        };
        let info = WorldLockInfo {
            verb,
            lock: expr.clone(),
            version,
        };
        prop_assert_eq!(info.clone(), info.clone());
        prop_assert_eq!(info.version, version);
        let info_dbg = format!("{info:?}");
        prop_assert!(!info_dbg.is_empty(), "empty lock info debug");

        let test_res = LockTest {
            locked,
            admitted,
            deciding: locked.then_some(expr),
        };
        prop_assert_eq!(test_res.clone(), test_res.clone());
        prop_assert_eq!(test_res.locked, locked);
        prop_assert_eq!(test_res.admitted, admitted);
        let test_res_dbg = format!("{test_res:?}");
        prop_assert!(!test_res_dbg.is_empty(), "empty lock test debug");

        let signed = Authority::Signed("aa".repeat(32));
        prop_assert_ne!(Authority::Admin, signed);
    }
}

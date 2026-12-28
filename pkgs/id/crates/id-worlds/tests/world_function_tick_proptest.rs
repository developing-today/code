//! Property-based integration tests for `id_worlds::world_function_tick` (Refs #20785).

#![cfg(feature = "sandbox-exec")]
#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::sandbox::SandboxLimits;
use id_worlds::world_function_host::FunctionHost;
use id_worlds::world_function_tick::{
    BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver, FunctionTickDriverCheckpoint,
    FunctionTickDriverCheckpointError, OutcomeRow, TickIntent,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

proptest! {
    #[test]
    fn driver_bind_unbind_resume_and_record_lifecycle(
        user in ident_strategy(),
        name in ident_strategy(),
        other_user in ident_strategy(),
    ) {
        prop_assume!(user != other_user);
        prop_assert_eq!(DEFAULT_STRIKE_LIMIT, 3);

        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        prop_assert_eq!(driver.record(&user, &name), None);
        prop_assert!(!driver.resume(&user, &name));
        prop_assert!(!driver.unbind(&user, &name));

        driver.bind(&user, &name);
        prop_assert_eq!(driver.record(&user, &name), Some(BindingRecord::default()));
        // Re-binding is idempotent.
        driver.bind(&user, &name);
        prop_assert_eq!(driver.record(&user, &name), Some(BindingRecord::default()));

        prop_assert!(driver.resume(&user, &name));
        prop_assert!(!driver.resume(&other_user, &name));

        prop_assert!(driver.unbind(&user, &name));
        prop_assert!(!driver.unbind(&user, &name));
        prop_assert_eq!(driver.record(&user, &name), None);
    }

    #[test]
    fn step_rotation_order_and_unpublished_invariants(
        raw_bindings in prop::collection::vec((ident_strategy(), ident_strategy()), 1..8),
        tick in any::<u64>(),
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        let unique: BTreeSet<(String, String)> = raw_bindings.into_iter().collect();
        for (user, name) in &unique {
            driver.bind(user, name);
        }

        let mut seen_views: Vec<(String, String)> = Vec::new();
        let log = driver.step(tick, |user, name| {
            seen_views.push((user.to_owned(), name.to_owned()));
            Vec::new()
        });

        prop_assert_eq!(log.tick, tick);
        prop_assert_eq!(log.bindings.len(), unique.len());
        prop_assert_eq!(seen_views.len(), unique.len());

        let mut expected_order: Vec<(String, String)> = unique.into_iter().collect();
        let rot = usize::try_from(tick % (expected_order.len() as u64)).unwrap_or(0);
        expected_order.rotate_left(rot);

        let actual_order: Vec<(String, String)> = log
            .bindings
            .iter()
            .map(|b| (b.user.clone(), b.name.clone()))
            .collect();
        prop_assert_eq!(&actual_order, &expected_order);
        prop_assert_eq!(&seen_views, &expected_order);

        for entry in &log.bindings {
            prop_assert_eq!(&entry.row, &OutcomeRow::NotPublished);
            prop_assert_eq!(&entry.intent, &TickIntent::Default);
            prop_assert_eq!(entry.strikes, 0);
            prop_assert!(!entry.suspended);
        }
    }

    #[test]
    fn checkpoint_json_roundtrip_and_validation_errors(
        user in ident_strategy(),
        name in ident_strategy(),
        limit in 0u32..12,
        tick in 0u64..1000,
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        driver.set_strike_limit(limit);
        driver.bind(&user, &name);

        let cp = driver.checkpoint();
        let encoded = match serde_json::to_vec(&cp) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode checkpoint: {err}"))),
        };
        let decoded: FunctionTickDriverCheckpoint = match serde_json::from_slice(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode checkpoint: {err}"))),
        };
        prop_assert_eq!(decoded.clone(), cp);

        // `set_strike_limit(0)` clamps to 1, so restoring always succeeds.
        let mut restored = match FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            decoded,
            |_hash| None,
        ) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("restore checkpoint: {err}"))),
        };
        prop_assert_eq!(restored.record(&user, &name), driver.record(&user, &name));
        prop_assert_eq!(
            restored.step(tick, |_, _| Vec::new()),
            driver.step(tick, |_, _| Vec::new())
        );

        // Mutate JSON strike_limit to 0 -> must fail with ZeroStrikeLimit.
        let mut val: serde_json::Value = match serde_json::from_slice(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse json value: {err}"))),
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("strike_limit".to_owned(), serde_json::Value::from(0));
        }
        let zero_cp: FunctionTickDriverCheckpoint = match serde_json::from_value(val) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode zero_cp: {err}"))),
        };
        let zero_err = FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            zero_cp,
            |_hash| None,
        )
        .err();
        prop_assert!(matches!(
            zero_err,
            Some(FunctionTickDriverCheckpointError::ZeroStrikeLimit)
        ));

        // Duplicate binding entry in JSON -> must fail with DuplicateBinding.
        let mut dup_val: serde_json::Value = match serde_json::from_slice(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse dup json: {err}"))),
        };
        if let Some(arr) = dup_val
            .as_object_mut()
            .and_then(|o| o.get_mut("bindings"))
            .and_then(|b| b.as_array_mut())
            && let Some(first) = arr.first().cloned()
        {
            arr.push(first);
        }
        let dup_cp: FunctionTickDriverCheckpoint = match serde_json::from_value(dup_val) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("decode dup_cp: {err}"))),
        };
        let dup_err = FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            dup_cp,
            |_hash| None,
        )
        .err();
        let is_dup = matches!(
            dup_err,
            Some(FunctionTickDriverCheckpointError::DuplicateBinding {
                user: ref u,
                name: ref n,
            }) if u == &user && n == &name
        );
        prop_assert!(
            is_dup,
            "expected DuplicateBinding for {user}/{name}, got {dup_err:?}"
        );
    }
}

#![cfg(feature = "sandbox-exec")]
//! Property-based audit tests for `id_worlds::world_function_tick` (Run 20261227-233505).

use std::collections::BTreeSet;

use id_worlds::sandbox::SandboxLimits;
use id_worlds::world_function_host::FunctionHost;
use id_worlds::world_function_tick::{
    BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver, FunctionTickDriverCheckpoint,
    FunctionTickDriverCheckpointError, OutcomeRow, TickIntent,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

fn arb_binding_pairs() -> impl Strategy<Value = Vec<(String, String)>> {
    prop::collection::vec((arb_ident(), arb_ident()), 1..8)
}

fn new_driver() -> FunctionTickDriver {
    FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn binding_record_json_round_trip(strikes in any::<u32>(), suspended in any::<bool>()) {
        let record = BindingRecord { strikes, suspended };
        let encoded = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: BindingRecord = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn bind_unbind_and_resume_preserve_set_and_default_records(
        pairs in arb_binding_pairs(),
        missing_user in arb_ident(),
        missing_name in arb_ident(),
    ) {
        let mut driver = new_driver();
        let mut unique = BTreeSet::new();
        for (user, name) in &pairs {
            driver.bind(user, name);
            // Re-binding an already bound key must remain idempotent.
            driver.bind(user, name);
            unique.insert((user.clone(), name.clone()));
        }

        for (user, name) in &unique {
            prop_assert_eq!(driver.record(user, name), Some(BindingRecord::default()));
            prop_assert!(driver.resume(user, name));
            prop_assert_eq!(driver.record(user, name), Some(BindingRecord::default()));
        }

        if !unique.contains(&(missing_user.clone(), missing_name.clone())) {
            prop_assert_eq!(driver.record(&missing_user, &missing_name), None);
            prop_assert!(!driver.resume(&missing_user, &missing_name));
            prop_assert!(!driver.unbind(&missing_user, &missing_name));
        }

        for (user, name) in &unique {
            prop_assert!(driver.unbind(user, name));
            prop_assert!(!driver.unbind(user, name));
            prop_assert_eq!(driver.record(user, name), None);
        }
    }

    #[test]
    fn step_follows_sorted_rotation_order_and_unpublished_never_strikes(
        pairs in arb_binding_pairs(),
        tick in any::<u64>(),
    ) {
        let mut driver = new_driver();
        let mut unique = BTreeSet::new();
        for (user, name) in &pairs {
            driver.bind(user, name);
            unique.insert((user.clone(), name.clone()));
        }

        let mut expected_order: Vec<(String, String)> = unique.into_iter().collect();
        let start = u64::try_from(expected_order.len())
            .ok()
            .filter(|len| *len > 0)
            .and_then(|len| usize::try_from(tick % len).ok())
            .unwrap_or(0);
        expected_order.rotate_left(start);

        let mut asked = Vec::new();
        let log = driver.step(tick, |user, name| {
            asked.push((user.to_owned(), name.to_owned()));
            Vec::new()
        });

        prop_assert_eq!(log.tick, tick);
        prop_assert_eq!(&asked, &expected_order);
        let observed_order: Vec<(String, String)> = log
            .bindings
            .iter()
            .map(|entry| (entry.user.clone(), entry.name.clone()))
            .collect();
        prop_assert_eq!(&observed_order, &expected_order);

        for entry in &log.bindings {
            prop_assert_eq!(&entry.row, &OutcomeRow::NotPublished);
            prop_assert_eq!(&entry.intent, &TickIntent::Default);
            prop_assert_eq!(entry.fuel, 0);
            prop_assert_eq!(entry.strikes, 0);
            prop_assert!(!entry.suspended);
            prop_assert_eq!(
                driver.record(&entry.user, &entry.name),
                Some(BindingRecord::default())
            );
        }
    }

    #[test]
    fn checkpoint_round_trip_and_zero_strike_limit_clamping(
        pairs in arb_binding_pairs(),
        raw_limit in any::<u32>(),
    ) {
        prop_assert_eq!(DEFAULT_STRIKE_LIMIT, 3);
        let mut driver = new_driver();
        driver.set_strike_limit(raw_limit);
        for (user, name) in &pairs {
            driver.bind(user, name);
        }

        let checkpoint = driver.checkpoint();
        let json_value = serde_json::to_value(&checkpoint)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let expected_limit = u64::from(raw_limit.max(1));
        prop_assert_eq!(
            json_value.get("strike_limit").and_then(serde_json::Value::as_u64),
            Some(expected_limit)
        );

        let encoded = serde_json::to_string(&checkpoint)
            .map_err(|err| TestCaseError::fail(format!("serialize checkpoint failed: {err}")))?;
        let decoded: FunctionTickDriverCheckpoint = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize checkpoint failed: {err}")))?;
        let restored = FunctionTickDriver::from_checkpoint(SandboxLimits::default(), decoded, |_| None)
            .map_err(|err| TestCaseError::fail(format!("restore failed: {err}")))?;
        prop_assert_eq!(restored.checkpoint(), checkpoint);

        // Tampering strike_limit to 0 must be rejected by from_checkpoint.
        let mut zero_limit_json = json_value;
        if let Some(obj) = zero_limit_json.as_object_mut() {
            obj.insert("strike_limit".to_owned(), serde_json::Value::from(0_u64));
        }
        let zero_cp: FunctionTickDriverCheckpoint = serde_json::from_value(zero_limit_json)
            .map_err(|err| TestCaseError::fail(format!("decode zero-limit checkpoint failed: {err}")))?;
        let zero_res = FunctionTickDriver::from_checkpoint(SandboxLimits::default(), zero_cp, |_| None);
        prop_assert!(matches!(
            zero_res,
            Err(FunctionTickDriverCheckpointError::ZeroStrikeLimit)
        ));
    }

    #[test]
    fn checkpoint_rejects_duplicate_bindings(user in arb_ident(), name in arb_ident()) {
        let mut driver = new_driver();
        driver.bind(&user, &name);
        let mut json_value = serde_json::to_value(driver.checkpoint())
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(arr) = json_value
            .get_mut("bindings")
            .and_then(serde_json::Value::as_array_mut)
            && let Some(first) = arr.first().cloned()
        {
            arr.push(first);
        }
        let dup_cp: FunctionTickDriverCheckpoint = serde_json::from_value(json_value)
            .map_err(|err| TestCaseError::fail(format!("decode dup checkpoint failed: {err}")))?;
        let dup_res = FunctionTickDriver::from_checkpoint(SandboxLimits::default(), dup_cp, |_| None);
        let is_expected_dup = matches!(
            dup_res,
            Err(FunctionTickDriverCheckpointError::DuplicateBinding {
                user: err_user,
                name: err_name,
            }) if err_user == user && err_name == name
        );
        prop_assert!(is_expected_dup);
    }
}

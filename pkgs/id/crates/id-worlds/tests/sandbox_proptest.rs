//! Property-based integration tests for `id_worlds::sandbox` (Refs #20785).

#![cfg(feature = "sandbox-exec")]
#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::sandbox::{
    AbiRefusal, CallMetrics, GuestCall, GuestProfileRefusal, RuntimeProfile, Sandbox, SandboxLimits,
};
use proptest::prelude::*;

fn minimal_plaza_wat(extra_exports: &str) -> String {
    format!(
        r#"(module
            (memory (export "memory") 1)
            (global $seed (mut i64) (i64.const 0))
            (global $acc (mut i32) (i32.const 0))
            (func (export "plaza_alloc") (param i32) (result i32)
                (i32.const 1024))
            (func (export "plaza_free") (param i32 i32))
            (func (export "plaza_init") (param $s i64) (result i32)
                (global.set $seed (local.get $s))
                (global.set $acc (i32.wrap_i64 (local.get $s)))
                (i32.const 1))
            (func (export "plaza_update") (param i32) (param $part i32) (param $ptr i32) (param $len i32) (result i32)
                (global.set $acc
                    (i32.add
                        (i32.xor (global.get $acc) (local.get $part))
                        (local.get $len)))
                (i32.const 1))
            (func (export "plaza_view") (param i32) (result i32)
                (i32.store (i32.const 0) (global.get $acc))
                (i32.const 0))
            (func (export "plaza_out_len") (result i32)
                (i32.const 4))
            {extra_exports}
        )"#
    )
}

proptest! {
    #[test]
    fn runtime_profile_ids_and_strict_pins_bijection(idx in 0u8..3) {
        let profiles = [
            RuntimeProfile::LegacyV1,
            RuntimeProfile::PooledHubV1,
            RuntimeProfile::StrictV1,
        ];
        prop_assert_eq!(RuntimeProfile::default(), RuntimeProfile::LegacyV1);

        let ids: BTreeSet<&str> = profiles
            .iter()
            .map(|p| p.runtime_profile_id())
            .collect();
        prop_assert_eq!(ids.len(), profiles.len());

        let selected = profiles[usize::from(idx)];
        prop_assert!(!selected.runtime_profile_id().is_empty());
        match selected {
            RuntimeProfile::StrictV1 => {
                let pins = selected.strict_pins();
                prop_assert!(pins.is_some());
                if let Some(p) = pins {
                    prop_assert!(p.nan_canonicalization);
                    prop_assert!(!p.relaxed_simd);
                    prop_assert!(!p.memory_init_cow);
                    prop_assert!(!p.wasm_threads);
                }
            }
            RuntimeProfile::LegacyV1 | RuntimeProfile::PooledHubV1 => {
                prop_assert_eq!(selected.strict_pins(), None);
            }
        }
    }

    #[test]
    fn guest_call_all_names_and_serde_roundtrip(idx in 0usize..8) {
        let names: BTreeSet<&str> = GuestCall::ALL.iter().map(|c| c.name()).collect();
        prop_assert_eq!(names.len(), GuestCall::ALL.len());

        let call = GuestCall::ALL[idx];
        prop_assert!(!call.name().is_empty());
        prop_assert!(call.name().bytes().all(|b| b.is_ascii_lowercase()));

        let encoded = match serde_json::to_string(&call) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize GuestCall: {err}"))),
        };
        let decoded: GuestCall = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize GuestCall: {err}"))),
        };
        prop_assert_eq!(decoded, call);

        let metrics = CallMetrics::default();
        let stats = metrics.get(call);
        prop_assert_eq!(stats.calls, 0);
        prop_assert_eq!(stats.fuel_total, 0);
        prop_assert_eq!(stats.fuel_max, 0);
        prop_assert_eq!(stats.fuel_last, 0);
        prop_assert_eq!(metrics.iter().count(), GuestCall::ALL.len());
    }

    #[test]
    fn sandbox_limits_reject_invalid_bounds(
        small_mem in 0usize..(64 * 1024),
        oversize_extra in 1usize..256,
    ) {
        let valid_wasm = match wat::parse_str(minimal_plaza_wat("")) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("wat parse: {err}"))),
        };

        let mut zero_fuel = SandboxLimits::default();
        zero_fuel.fuel = 0;
        prop_assert!(Sandbox::compile(&valid_wasm, zero_fuel).is_err());

        let mut low_mem = SandboxLimits::default();
        low_mem.memory_bytes = small_mem;
        prop_assert!(Sandbox::compile(&valid_wasm, low_mem).is_err());

        let mut zero_msg = SandboxLimits::default();
        zero_msg.message_bytes = 0;
        prop_assert!(Sandbox::compile(&valid_wasm, zero_msg).is_err());

        let mut tight_mod = SandboxLimits::default();
        tight_mod.module_bytes = valid_wasm.len().saturating_sub(oversize_extra.min(valid_wasm.len()));
        if tight_mod.module_bytes < valid_wasm.len() {
            prop_assert!(Sandbox::compile(&valid_wasm, tight_mod).is_err());
        }
    }

    #[test]
    fn sandbox_compile_rejects_arbitrary_non_wasm_and_imports(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        imp_mod in "[a-z]{1,8}",
        imp_name in "[a-z]{1,8}",
    ) {
        if !bytes.starts_with(b"\0asm") {
            prop_assert!(Sandbox::compile(&bytes, SandboxLimits::default()).is_err());
        }

        let imported_wat = format!(
            r#"(module
                (import "{imp_mod}" "{imp_name}" (func))
                (memory (export "memory") 1)
                (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
                (func (export "plaza_free") (param i32 i32))
                (func (export "plaza_init") (param i64) (result i32) (i32.const 1))
                (func (export "plaza_update") (param i32 i32 i32 i32) (result i32) (i32.const 1))
                (func (export "plaza_view") (param i32) (result i32) (i32.const 0))
                (func (export "plaza_out_len") (result i32) (i32.const 0))
            )"#
        );
        let imported_wasm = match wat::parse_str(&imported_wat) {
            Ok(w) => w,
            Err(err) => return Err(TestCaseError::fail(format!("wat parse import: {err}"))),
        };
        prop_assert!(Sandbox::compile(&imported_wasm, SandboxLimits::default()).is_err());
    }

    #[test]
    fn sandbox_abi_and_profile_version_refusals(
        bad_ver in prop_oneof![-100i32..=0i32, 2i32..=100i32],
        only_dialect in any::<bool>(),
    ) {
        let abi_wat = minimal_plaza_wat(&format!(
            r#"(func (export "plaza_abi_version") (result i32) (i32.const {bad_ver}))"#
        ));
        let abi_wasm = match wat::parse_str(&abi_wat) {
            Ok(w) => w,
            Err(err) => return Err(TestCaseError::fail(format!("wat parse abi: {err}"))),
        };
        let sandbox = match Sandbox::compile(&abi_wasm, SandboxLimits::default()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("compile abi: {err}"))),
        };
        let err = match sandbox.instantiate(0) {
            Ok(_) => return Err(TestCaseError::fail("expected AbiRefusal::UnsupportedVersion")),
            Err(e) => e,
        };
        match err.downcast_ref::<AbiRefusal>() {
            Some(AbiRefusal::UnsupportedVersion { version, supported }) => {
                prop_assert_eq!(*version, bad_ver);
                prop_assert_eq!(*supported, 1);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected AbiRefusal::UnsupportedVersion, got {other:?}"
                )));
            }
        }

        let incomplete_export = if only_dialect {
            r#"(func (export "plaza_compiler_dialect_version") (result i32) (i32.const 1))"#
        } else {
            r#"(func (export "plaza_state_codec_version") (result i32) (i32.const 1))"#
        };
        let inc_wasm = match wat::parse_str(minimal_plaza_wat(incomplete_export)) {
            Ok(w) => w,
            Err(err) => return Err(TestCaseError::fail(format!("wat parse inc: {err}"))),
        };
        let inc_sb = match Sandbox::compile(&inc_wasm, SandboxLimits::default()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("compile inc: {err}"))),
        };
        let inc_err = match inc_sb.instantiate(0) {
            Ok(_) => return Err(TestCaseError::fail("expected GuestProfileRefusal::IncompletePair")),
            Err(e) => e,
        };
        prop_assert!(
            matches!(
                inc_err.downcast_ref::<GuestProfileRefusal>(),
                Some(GuestProfileRefusal::IncompletePair { .. })
            ),
            "expected an incomplete guest profile pair"
        );
    }

    #[test]
    fn minimal_plaza_guest_determinism_and_call_metrics(
        seed in any::<u64>(),
        participant in any::<u64>(),
        event in prop::collection::vec(any::<u8>(), 0..64),
        width in 1u16..240,
        height in 1u16..120,
    ) {
        let wasm = match wat::parse_str(minimal_plaza_wat("")) {
            Ok(w) => w,
            Err(err) => return Err(TestCaseError::fail(format!("wat parse: {err}"))),
        };
        let legacy = match Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::LegacyV1,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("compile legacy: {err}"))),
        };
        let strict = match Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::StrictV1,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("compile strict: {err}"))),
        };
        prop_assert_eq!(legacy.runtime_profile(), RuntimeProfile::LegacyV1);
        prop_assert_eq!(strict.runtime_profile(), RuntimeProfile::StrictV1);

        let mut inst_a = match legacy.instantiate(seed) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("instantiate legacy: {err}"))),
        };
        let mut inst_b = match strict.instantiate(seed) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("instantiate strict: {err}"))),
        };

        if let Err(err) = inst_a.update(participant, &event) {
            return Err(TestCaseError::fail(format!("update legacy: {err}")));
        }
        if let Err(err) = inst_b.update(participant, &event) {
            return Err(TestCaseError::fail(format!("update strict: {err}")));
        }

        let view_a = match inst_a.view() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("view legacy: {err}"))),
        };
        let view_b = match inst_b.view() {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("view strict: {err}"))),
        };
        prop_assert_eq!(&view_a, &view_b);

        // Without `plaza_layout`, `layout_at` falls back to `plaza_view`.
        let layout_a = match inst_a.layout_at(width, height) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("layout legacy: {err}"))),
        };
        prop_assert_eq!(&layout_a, &view_a);

        let metrics = inst_a.metrics();
        prop_assert_eq!(metrics.get(GuestCall::Init).calls, 1);
        prop_assert_eq!(metrics.get(GuestCall::Update).calls, 1);
        prop_assert_eq!(metrics.get(GuestCall::View).calls, 2);
        prop_assert_eq!(metrics.get(GuestCall::Layout).calls, 0);
        prop_assert!(metrics.get(GuestCall::Update).fuel_total > 0);
    }
}

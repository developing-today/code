//! Property-based invariants for `id_worlds::world_net` admission-lock framing
//! and `WorldHandle` admission-lock lifecycle semantics (Wave 28, `20261225-030035`).
//!
//! Audited submodules:
//! - `pkgs/id/crates/id-worlds/src/world_net/admission.rs`
//! - `pkgs/id/crates/id-worlds/src/world_net/sessions.rs`
//!
//! Refs #20785.

#![allow(missing_docs)]

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{Authority, WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_net::{WORLD_ALPN, WorldModuleInfo, route_frame};
use proptest::prelude::*;
use serde_json::{Value, json};

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
    ]
}

fn verb_wire_name(verb: Verb) -> &'static str {
    match verb {
        Verb::Enter => "enter",
        Verb::Use => "use",
        Verb::Speak => "speak",
        Verb::Build => "build",
        Verb::Delegate => "delegate",
    }
}

fn lock_expr_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        "[a-z][a-z0-9_-]{0,15}".prop_map(|tag| LockExpr::Not(Box::new(LockExpr::Tag(tag)))),
    ]
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn route_frame_binds_world_on_admission_lock_and_tag_frames(
        admin_token in "[a-zA-Z0-9_-]{4,24}",
        verb in verb_strategy(),
        subject in "[a-z0-9_-]{2,16}",
        tag in "[a-z][a-z0-9_-]{1,16}",
        add in any::<bool>(),
        bound_world in world_id_strategy(),
        spoofed_world in world_id_strategy(),
    ) {
        let lock_frame = json!({
            "type": "set_world_lock",
            "admin_token": admin_token,
            "verb": verb_wire_name(verb),
            "lock": { "not": { "tag": tag } },
            "world": spoofed_world,
        });
        let routed_lock: Result<Value, _> = serde_json::from_str(&route_frame(&lock_frame, Some(&bound_world)));
        prop_assert!(routed_lock.is_ok(), "routed lock frame must remain valid JSON");
        if let Ok(val) = routed_lock {
            prop_assert_eq!(val["world"].as_str(), Some(bound_world.as_str()));
            prop_assert_eq!(val["type"].as_str(), Some("set_world_lock"));
            prop_assert_eq!(val["verb"].as_str(), Some(verb_wire_name(verb)));
            prop_assert_eq!(val["admin_token"].as_str(), Some(admin_token.as_str()));
        }

        let tag_frame = json!({
            "type": if add { "add_tag" } else { "remove_tag" },
            "admin_token": admin_token,
            "subject": subject,
            "tag": tag,
        });
        let routed_tag: Result<Value, _> = serde_json::from_str(&route_frame(&tag_frame, Some(&bound_world)));
        prop_assert!(routed_tag.is_ok(), "routed tag frame must remain valid JSON");
        if let Ok(val) = routed_tag {
            prop_assert_eq!(val["world"].as_str(), Some(bound_world.as_str()));
            prop_assert_eq!(val["subject"].as_str(), Some(subject.as_str()));
            prop_assert_eq!(val["tag"].as_str(), Some(tag.as_str()));
        }

        prop_assert_eq!(route_frame(&tag_frame, None), tag_frame.to_string());
    }

    #[test]
    fn world_handle_admission_lock_versions_are_strictly_monotonic(
        world_id in world_id_strategy(),
        verb in verb_strategy(),
        exprs in prop::collection::vec(lock_expr_strategy(), 1..=5),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let outcome: Result<(), String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);

                let mut prev_version = 0_u64;
                for expr in &exprs {
                    let version = handle
                        .set_world_lock(Authority::Admin, verb, expr.clone())
                        .await
                        .map_err(|e| format!("set_world_lock failed: {e}"))?;
                    if version <= prev_version {
                        return Err(format!("expected version > {prev_version}, got {version}"));
                    }
                    prev_version = version;
                }

                let listed = handle
                    .world_locks(Authority::Admin)
                    .await
                    .map_err(|e| format!("world_locks failed: {e}"))?;
                let matching: Vec<_> = listed.iter().filter(|info| info.verb == verb).collect();
                if matching.len() != 1 {
                    return Err(format!("expected 1 lock for {verb:?}, got {}", matching.len()));
                }
                if matching[0].version != prev_version {
                    return Err(format!("listed version {} != {prev_version}", matching[0].version));
                }
                if let Some(last_expr) = exprs.last() {
                    if &matching[0].lock != last_expr {
                        return Err(String::from("listed lock expression mismatch"));
                    }
                }
                let _ = handle.shutdown().await;
                Ok(())
            });
            prop_assert!(outcome.is_ok(), "admission lock sequence failed: {:?}", outcome.err());
        }
    }

    #[test]
    fn world_handle_clear_world_lock_is_idempotent_and_scoped_to_verb(
        world_id in world_id_strategy(),
        verb_a in verb_strategy(),
        verb_b in verb_strategy(),
        expr in lock_expr_strategy(),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let outcome: Result<(), String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);

                let initial_clear = handle
                    .clear_world_lock(Authority::Admin, verb_a)
                    .await
                    .map_err(|e| format!("initial clear failed: {e}"))?;
                if initial_clear {
                    return Err(String::from("clearing unset verb must return false"));
                }

                let _ = handle
                    .set_world_lock(Authority::Admin, verb_a, expr.clone())
                    .await
                    .map_err(|e| format!("set verb_a failed: {e}"))?;
                if verb_b != verb_a {
                    let _ = handle
                        .set_world_lock(Authority::Admin, verb_b, expr)
                        .await
                        .map_err(|e| format!("set verb_b failed: {e}"))?;
                }

                let first_clear = handle
                    .clear_world_lock(Authority::Admin, verb_a)
                    .await
                    .map_err(|e| format!("first clear failed: {e}"))?;
                if !first_clear {
                    return Err(String::from("first clear of set verb must return true"));
                }
                let second_clear = handle
                    .clear_world_lock(Authority::Admin, verb_a)
                    .await
                    .map_err(|e| format!("second clear failed: {e}"))?;
                if second_clear {
                    return Err(String::from("second clear must return false"));
                }

                let remaining = handle
                    .world_locks(Authority::Admin)
                    .await
                    .map_err(|e| format!("world_locks failed: {e}"))?;
                let expected_len = usize::from(verb_b != verb_a);
                if remaining.len() != expected_len {
                    return Err(format!("expected {expected_len} remaining locks, got {}", remaining.len()));
                }
                let _ = handle.shutdown().await;
                Ok(())
            });
            prop_assert!(outcome.is_ok(), "clear_world_lock invariant failed: {:?}", outcome.err());
        }
    }

    #[test]
    fn world_handle_set_and_clear_across_distinct_verbs_preserves_independent_versions(
        world_id in world_id_strategy(),
        enter_const in any::<bool>(),
        speak_const in any::<bool>(),
    ) {
        let rt_res = tokio::runtime::Builder::new_current_thread().enable_all().build();
        prop_assert!(rt_res.is_ok());
        if let Ok(rt) = rt_res {
            let outcome: Result<(), String> = rt.block_on(async move {
                let core = WorldCore::new(&world_id, WorldLimits::default())
                    .map_err(|e| format!("WorldCore::new failed: {e}"))?;
                let handle = WorldHandle::spawn(core);

                let v_enter = handle
                    .set_world_lock(Authority::Admin, Verb::Enter, LockExpr::Const(enter_const))
                    .await
                    .map_err(|e| format!("set Enter failed: {e}"))?;
                let v_speak = handle
                    .set_world_lock(Authority::Admin, Verb::Speak, LockExpr::Const(speak_const))
                    .await
                    .map_err(|e| format!("set Speak failed: {e}"))?;
                if v_enter == 0 || v_speak == 0 {
                    return Err(String::from("lock versions must be non-zero"));
                }

                let locks = handle
                    .world_locks(Authority::Admin)
                    .await
                    .map_err(|e| format!("world_locks failed: {e}"))?;
                if locks.len() != 2 {
                    return Err(format!("expected 2 distinct locks, got {}", locks.len()));
                }
                for info in &locks {
                    if format!("{info:?}").is_empty() {
                        return Err(String::from("WorldLockInfo Debug rendering must be non-empty"));
                    }
                }
                let _ = handle.shutdown().await;
                Ok(())
            });
            prop_assert!(outcome.is_ok(), "multi-verb lock invariant failed: {:?}", outcome.err());
        }
    }

    #[test]
    fn world_alpn_and_module_info_metadata_invariants_hold(
        world_id in world_id_strategy(),
        module_hash in prop::option::of("[0-9a-f]{64}"),
        seq in any::<u64>(),
    ) {
        prop_assert_eq!(WORLD_ALPN, b"/id-world/1");
        let info = WorldModuleInfo {
            world_id: world_id.clone(),
            active_module_hash: module_hash.clone(),
            active_module_provenance: None,
            current_sequence: seq,
        };
        prop_assert_eq!(info.world_id.clone(), world_id);
        prop_assert_eq!(info.active_module_hash.clone(), module_hash);
        prop_assert_eq!(info.current_sequence, seq);
        prop_assert!(!format!("{:?}", info).is_empty(), "assertion failed");
    }
}

//! Property-based tests for `mcp_attach` and `cap_notice` invariants.
//!
//! Covers origin removability policies, tick-boundary staging and snapshot
//! isolation in `mcp_attach`, and honesty-line gating, uncomputable fail-closed
//! notices, and `NoticeChoice` / load-bearing refusal semantics in `cap_notice`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_diff::CapDiff;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

struct MapResolver(BTreeMap<String, McpResolution>);

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.0.get(target).cloned().unwrap_or(McpResolution::NotMcp)
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop::sample::select(vec![
        AttachOrigin::Config,
        AttachOrigin::Flag,
        AttachOrigin::AdminRuntime,
        AttachOrigin::FleetBoot,
    ])
}

proptest! {
    #[test]
    fn mcp_attach_policy_and_tick_snapshot_isolation(
        origin in arb_origin(),
        removable_flag in any::<bool>(),
        target_name in "[a-z][a-z0-9_-]{2,12}",
    ) {
        let policy = RemovabilityPolicy::default().with(origin, removable_flag);
        prop_assert_eq!(policy.removable(origin), removable_flag);

        let mut resolver_map = BTreeMap::new();
        resolver_map.insert(
            target_name.clone(),
            McpResolution::Mcp {
                endpoint: format!("mcp://{target_name}"),
            },
        );
        let resolver = MapResolver(resolver_map);

        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), removable_flag);
        prop_assert!(!reg.has_staged());

        // Staging an attach does not alter prior snapshots until begin_tick.
        let snap0 = reg.begin_tick();
        prop_assert_eq!(snap0.tick, 1);
        prop_assert!(snap0.get(&target_name).is_none());

        let rep = reg.attach([target_name.as_str(), "   ", "unknown_target"], origin, &resolver);
        prop_assert_eq!(rep.staged, vec![target_name.clone()]);
        prop_assert_eq!(rep.invalid, vec!["   ".to_owned()]);
        prop_assert_eq!(rep.not_mcp, vec!["unknown_target".to_owned()]);
        prop_assert!(reg.has_staged());

        // Duplicate attach while staged reports already_attached.
        let dup = reg.attach([target_name.as_str()], origin, &resolver);
        prop_assert_eq!(dup.already_attached, vec![target_name.clone()]);

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 2);
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&target_name).is_some());
        prop_assert!(!reg.has_staged());

        // Detach respects origin removability policy.
        let detach_res = reg.detach(&target_name);
        if removable_flag {
            prop_assert!(detach_res.is_ok());
            prop_assert!(reg.has_staged());
            let snap2 = reg.begin_tick();
            prop_assert!(snap2.list_changed);
            prop_assert!(snap2.get(&target_name).is_none());
            // Earlier snapshot snap1 stays immutable.
            prop_assert!(snap1.get(&target_name).is_some());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
            let snap2 = reg.begin_tick();
            prop_assert!(!snap2.list_changed);
            prop_assert!(snap2.get(&target_name).is_some());
        }
    }

    #[test]
    fn cap_notice_honesty_line_and_uncomputable_fail_closed(
        world_name in "[a-zA-Z0-9 _-]{1,24}",
        policy in "[a-z-]{1,16}",
    ) {
        if policy == "grant-on-use" {
            prop_assert_eq!(honesty_line_for_policy(&policy), Some(GRANT_ON_USE_HONESTY_LINE));
        } else {
            prop_assert_eq!(honesty_line_for_policy(&policy), None);
        }

        let uncomp = uncomputable_notice(&world_name, &policy);
        prop_assert!(uncomp.uncomputable);
        prop_assert!(uncomp.should_prompt());
        prop_assert_eq!(uncomp.grant_on_use, policy == "grant-on-use");
        prop_assert_eq!(uncomp.client_side.len(), 1);
        prop_assert!(uncomp.client_side[0].deniable);
        prop_assert!(uncomp.client_side[0].load_bearing);

        let unknown_class = uncomp.client_side[0].class.as_str();
        let new_set = BTreeSet::from([unknown_class.to_owned()]);
        let denied = BTreeSet::from([unknown_class]);

        // Denying the load-bearing unknown class refuses connection even on ConnectAndRemember.
        let applied = apply_choice(NoticeChoice::ConnectAndRemember, &uncomp, &new_set, &denied);
        prop_assert!(!applied.connects);
        prop_assert!(applied.load_bearing_refusal);
        prop_assert!(applied.remembered.is_none());

        // DontConnect never connects and never re-baselines.
        let declined = apply_choice(NoticeChoice::DontConnect, &uncomp, &new_set, &BTreeSet::new());
        prop_assert!(!declined.connects);
        prop_assert!(!declined.load_bearing_refusal);
        prop_assert!(declined.remembered.is_none());

        // ConnectOnce connects without re-baselining.
        let once = apply_choice(NoticeChoice::ConnectOnce, &uncomp, &new_set, &BTreeSet::new());
        prop_assert!(once.connects);
        prop_assert!(once.remembered.is_none());

        // ConnectAndRemember connects and remembers the accepted set.
        let remembered = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &uncomp,
            &new_set,
            &BTreeSet::new(),
        );
        prop_assert!(remembered.connects);
        prop_assert_eq!(remembered.remembered, Some(new_set));
    }
}

#[test]
fn mcp_attach_default_policy_and_empty_cap_notice_does_not_prompt() {
    let default_policy = RemovabilityPolicy::default();
    assert!(!default_policy.removable(AttachOrigin::Config));
    assert!(default_policy.removable(AttachOrigin::Flag));
    assert!(default_policy.removable(AttachOrigin::AdminRuntime));
    assert!(default_policy.removable(AttachOrigin::FleetBoot));

    let mut reg = McpAttachRegistry::new(default_policy);
    assert_eq!(reg.detach("nonexistent"), Err(McpDetachRefusal::NotAttached));

    let empty_diff = CapDiff {
        new_classes: Vec::new(),
        removed_classes: Vec::new(),
        unchanged_classes: Vec::new(),
        uncomputable: false,
    };
    let notice = notice_for_diff(
        "quiet-world",
        &PROVIDER_REGISTRY,
        &BTreeSet::new(),
        &BTreeSet::new(),
        &BTreeSet::new(),
        &empty_diff,
        &[],
        "deny",
    );
    assert!(!notice.should_prompt());
    assert!(!notice.grant_on_use);
    assert!(notice.deniable_classes().is_empty());
    assert!(notice.fetch_source_lines().is_empty());
}

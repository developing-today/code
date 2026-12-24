#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    CapLedger, Decision, DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, default_ceiling_from,
};
use proptest::prelude::*;

fn arb_client_manifest_idx() -> impl Strategy<Value = usize> {
    0..CLIENT_CATALOG_ENTRIES.len()
}

proptest! {
    #[test]
    fn client_catalog_entries_satisfy_side_namespace_and_registry_bijection(
        idx in arb_client_manifest_idx(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[idx];
        prop_assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(entry.required_scope, RequiredScope::Join);
        prop_assert_eq!(entry.kind, ProviderKind::Request);
        prop_assert_eq!(entry.side_contract_violation(), None);

        let looked_up = PROVIDER_REGISTRY.get(entry.name).expect("registered in PROVIDER_REGISTRY");
        prop_assert_eq!(looked_up.name, entry.name);
        prop_assert_eq!(looked_up.side, ProviderSide::Client);
        prop_assert_eq!(looked_up.default_ceiling, DefaultCeiling::Excluded);

        prop_assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());
        prop_assert!(!PROVIDER_REGISTRY.default_ceiling_names().contains(entry.name));
    }

    #[test]
    fn client_providers_denied_by_default_ceiling_even_with_grant_on_use(
        idx in arb_client_manifest_idx(),
        extra_grants in prop::collection::btree_set(r"[a-z]{2,6}\.[a-z]{2,6}", 0..6),
        pre_grant_client in any::<bool>(),
        grant_on_use in any::<bool>(),
        actor_permits in any::<bool>(),
    ) {
        let cap_name = CLIENT_CATALOG_ENTRIES[idx].name;
        let mut granted: BTreeSet<String> = extra_grants;
        if pre_grant_client {
            granted.insert(cap_name.to_owned());
        }

        let mut ledger = CapLedger::new(granted, grant_on_use);
        let decision = ledger.decide_for(cap_name, actor_permits);
        prop_assert!(
            matches!(decision, Decision::Deny(_)),
            "client provider `{cap_name}` must be denied under default ceiling"
        );

        let mut allowed = PROVIDER_REGISTRY.default_ceiling_names();
        allowed.insert(cap_name.to_owned());
        ledger.set_allowed(allowed);
        let after = ledger.decide_for(cap_name, actor_permits);
        if !actor_permits {
            prop_assert!(matches!(after, Decision::Deny(_)));
        } else if pre_grant_client {
            prop_assert!(matches!(after, Decision::Allow));
        } else if grant_on_use {
            prop_assert!(matches!(after, Decision::AllowAndGrant));
        } else {
            prop_assert!(matches!(after, Decision::Deny(_)));
        }
    }

    #[test]
    fn client_file_read_and_notify_schemas_and_bounds_hold_invariants(
        idx in arb_client_manifest_idx(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[idx];
        let mut has_args_bound = false;
        let mut response_bound: Option<usize> = None;
        for bound in entry.bounds {
            match *bound {
                ProviderBound::ArgsBytes(n) => {
                    prop_assert_eq!(n, MAX_ARGS_BYTES);
                    has_args_bound = true;
                }
                ProviderBound::ResponseBytes(n) => {
                    prop_assert!(n > 0);
                    response_bound = Some(n);
                }
                _ => {}
            }
        }
        prop_assert!(has_args_bound);
        prop_assert!(response_bound.is_some());

        if entry.name == CLIENT_FILE_READ_NAME {
            prop_assert_eq!(response_bound, Some(MAX_CLIENT_FILE_READ_BYTES));
            if let ArgumentSchema::JsonObject(args) = CLIENT_FILE_READ_MANIFEST.argument_schema {
                prop_assert_eq!(args.len(), 1);
                prop_assert_eq!(args[0].name, "path");
                prop_assert_eq!(args[0].value_type, ArgumentType::String);
                prop_assert!(args[0].required);
            } else {
                prop_assert!(false, "client.file.read must use JsonObject argument schema");
            }
        } else if entry.name == CLIENT_NOTIFY_NAME {
            prop_assert_eq!(response_bound, Some(MAX_CLIENT_NOTIFY_RESPONSE_BYTES));
            if let ArgumentSchema::JsonObject(args) = CLIENT_NOTIFY_MANIFEST.argument_schema {
                prop_assert_eq!(args.len(), 1);
                prop_assert_eq!(args[0].name, "head");
                prop_assert_eq!(args[0].value_type, ArgumentType::UnsignedInteger);
                prop_assert!(!args[0].required);
            } else {
                prop_assert!(false, "client.notify must use JsonObject argument schema");
            }
        }
    }

    #[test]
    fn client_catalog_names_are_unique_and_non_empty(
        a in arb_client_manifest_idx(),
        b in arb_client_manifest_idx(),
    ) {
        if a != b {
            prop_assert_ne!(CLIENT_CATALOG_ENTRIES[a].name, CLIENT_CATALOG_ENTRIES[b].name);
        }
        prop_assert!(!CLIENT_CATALOG_ENTRIES[a].name.trim().is_empty());
    }
}

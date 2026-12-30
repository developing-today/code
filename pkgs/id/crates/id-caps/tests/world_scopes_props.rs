#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_recognized_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid recognized scope bits", WorldScopes::from_bits)
}

fn arb_wire_name() -> impl Strategy<Value = (&'static str, WorldScopes)> {
    prop_oneof![
        Just(("join", WorldScopes::JOIN)),
        Just(("chat", WorldScopes::CHAT)),
        Just(("history", WorldScopes::HISTORY)),
        Just(("input", WorldScopes::INPUT)),
        Just(("delegate", WorldScopes::DELEGATE)),
        Just(("builder", WorldScopes::BUILDER)),
        Just(("moderator", WorldScopes::MODERATOR)),
    ]
}

proptest! {
    #[test]
    fn from_bits_accepts_recognized_and_rejects_high_bit(raw in any::<u8>()) {
        let recognized_mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);
        if raw & !recognized_mask == 0 {
            prop_assert!(parsed.is_some());
            if let Some(scopes) = parsed {
                prop_assert_eq!(scopes.bits(), raw);
            }
        } else {
            prop_assert!(parsed.is_none());
        }

        // Admin authority bits are excluded from ALL but included in all_recognized().
        prop_assert!(!WorldScopes::ALL.is_builder());
        prop_assert!(!WorldScopes::ALL.is_moderator());
        prop_assert!(WorldScopes::all_recognized().is_builder());
        prop_assert!(WorldScopes::all_recognized().is_moderator());
    }

    #[test]
    fn lattice_union_intersect_and_contains_laws(
        a in arb_recognized_scopes(),
        b in arb_recognized_scopes(),
        c in arb_recognized_scopes(),
    ) {
        // Commutativity
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));

        // Associativity
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));

        // Idempotence and identity/absorbing elements
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.union(WorldScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(WorldScopes::EMPTY), WorldScopes::EMPTY);
        prop_assert_eq!(a.intersect(WorldScopes::all_recognized()), a);

        // Containment laws
        let u = a.union(b);
        let i = a.intersect(b);
        prop_assert!(u.contains(a));
        prop_assert!(u.contains(b));
        prop_assert!(a.contains(i));
        prop_assert!(b.contains(i));
        prop_assert_eq!(a.contains(b) && b.contains(a), a == b);
    }

    #[test]
    fn implied_and_reads_chat_invariants(s in arb_recognized_scopes()) {
        let imp = s.implied();
        prop_assert!(imp.contains(s));
        prop_assert_eq!(imp.implied(), imp);

        if s.contains(WorldScopes::CHAT) {
            prop_assert!(imp.contains(WorldScopes::HISTORY));
            prop_assert_eq!(imp, s.union(WorldScopes::HISTORY));
        } else {
            prop_assert_eq!(imp, s);
        }

        prop_assert_eq!(
            s.reads_chat(),
            s.contains(WorldScopes::CHAT) || s.contains(WorldScopes::HISTORY)
        );
        prop_assert_eq!(s.reads_chat(), imp.contains(WorldScopes::HISTORY));
        prop_assert_eq!(s.is_builder(), s.contains(WorldScopes::BUILDER));
        prop_assert_eq!(s.is_moderator(), s.contains(WorldScopes::MODERATOR));
    }

    #[test]
    fn attenuate_monotonicity_and_delegate_join_guards(
        parent in arb_recognized_scopes(),
        requested in arb_recognized_scopes(),
    ) {
        let result = parent.attenuate(requested);
        let should_succeed = parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested);

        if should_succeed {
            prop_assert_eq!(result, Some(requested));
        } else {
            prop_assert_eq!(result, None);
        }

        if !parent.contains(WorldScopes::DELEGATE) {
            prop_assert_eq!(result, None);
        }
        if !requested.contains(WorldScopes::JOIN) {
            prop_assert_eq!(result, None);
        }
    }

    #[test]
    fn from_role_and_from_names_parsing_and_rejection(
        wire_entries in prop::collection::vec(arb_wire_name(), 0..=12),
        bad_name in "[a-z_]{1,16}".prop_filter(
            "must not be a valid wire name or role",
            |s| !matches!(
                s.as_str(),
                "join"
                    | "chat"
                    | "history"
                    | "input"
                    | "delegate"
                    | "builder"
                    | "moderator"
                    | "spectator"
                    | "observer"
                    | "player"
                    | "guest"
                    | "delegator"
            )
        ),
    ) {
        // Every listed role parses to a scope set containing JOIN.
        for &role in WorldScopes::ROLES {
            let parsed = WorldScopes::from_role(role);
            prop_assert!(parsed.is_some());
            if let Some(scopes) = parsed {
                prop_assert!(scopes.contains(WorldScopes::JOIN));
            }
        }
        prop_assert_eq!(WorldScopes::from_role(&bad_name), None);

        // Valid wire names fold to their bitwise union regardless of order/duplication.
        let names: Vec<&str> = wire_entries.iter().map(|(n, _)| *n).collect();
        let expected = wire_entries
            .iter()
            .fold(WorldScopes::EMPTY, |acc, (_, s)| acc.union(*s));
        prop_assert_eq!(WorldScopes::from_names(names.iter().copied()), Some(expected));

        // Including any unknown wire name rejects the whole list.
        let mut with_bad = names;
        with_bad.push(&bad_name);
        prop_assert_eq!(WorldScopes::from_names(with_bad), None);
    }

    #[test]
    fn allows_effect_matches_provider_registry_and_unknown_defaults_to_join(
        s in arb_recognized_scopes(),
        suffix in "[a-z0-9_]{1,12}",
    ) {
        prop_assert_eq!(s.allows_effect("chat.say"), s.contains(WorldScopes::CHAT));
        prop_assert_eq!(s.allows_effect("chat.history"), s.reads_chat());

        let unknown_cap = format!("unregistered.cap.{suffix}");
        prop_assert_eq!(s.allows_effect(&unknown_cap), s.contains(WorldScopes::JOIN));
    }

    #[test]
    fn serde_json_round_trip_for_recognized_scopes(s in arb_recognized_scopes()) {
        let encoded = serde_json::to_string(&s);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<WorldScopes, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(s));
        }
    }
}

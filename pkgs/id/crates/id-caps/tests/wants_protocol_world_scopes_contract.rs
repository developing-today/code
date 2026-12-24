//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` participant
//! scope and authority contract (`world_scopes`, #20792, #20785, #28216).
//!
//! Covers Section 4g (World Scopes & Participant Authority Contract):
//! - Stable wire bit positions (`JOIN`, `CHAT`, `INPUT`, `DELEGATE`, `HISTORY`,
//!   `BUILDER`, `MODERATOR`, `EMPTY`, `GUEST`, `ALL`, `all_recognized()`),
//!   `from_bits` validation (`0x00..=0x7f` vs `0x80..=0xff`), and raw-u8 serde
//!   roundtrips.
//! - Admin authority isolation (`BUILDER` and `MODERATOR` excluded from `ALL`,
//!   preserved by `all_recognized()`).
//! - Exact role preset mapping (`ROLES` & `from_role`) and wire-name parsing
//!   (`from_names`).
//! - Implication (`CHAT` -> `HISTORY`), `reads_chat()`, and `attenuate()`
//!   monotonicity (including `CHAT` delegating `HISTORY` and mandatory `JOIN`).
//! - Exhaustive `allows_effect` coupling against `PROVIDER_REGISTRY` across
//!   `RequiredScope::Chat`, `RequiredScope::ChatRead`, and `RequiredScope::Join`.
//! - Property-based invariants (`proptest!`).

use id_caps::world_caps::{PROVIDER_REGISTRY, RequiredScope};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

#[test]
fn wire_bit_positions_and_admin_authority_isolation_are_pinned() {
    assert_eq!(WorldScopes::EMPTY.bits(), 0b0000_0000);
    assert_eq!(WorldScopes::JOIN.bits(), 0b0000_0001);
    assert_eq!(WorldScopes::CHAT.bits(), 0b0000_0010);
    assert_eq!(WorldScopes::INPUT.bits(), 0b0000_0100);
    assert_eq!(WorldScopes::DELEGATE.bits(), 0b0000_1000);
    assert_eq!(WorldScopes::HISTORY.bits(), 0b0001_0000);
    assert_eq!(WorldScopes::BUILDER.bits(), 0b0010_0000);
    assert_eq!(WorldScopes::MODERATOR.bits(), 0b0100_0000);

    assert_eq!(
        WorldScopes::GUEST,
        WorldScopes::JOIN
            .union(WorldScopes::CHAT)
            .union(WorldScopes::INPUT)
    );
    assert_eq!(
        WorldScopes::ALL,
        WorldScopes::GUEST
            .union(WorldScopes::DELEGATE)
            .union(WorldScopes::HISTORY)
    );
    assert_eq!(WorldScopes::ALL.bits(), 0b0001_1111);

    // Admin authority bits must stay excluded from ALL and preserved by all_recognized().
    assert!(!WorldScopes::ALL.is_builder());
    assert!(!WorldScopes::ALL.is_moderator());
    assert_eq!(
        WorldScopes::ALL.intersect(WorldScopes::BUILDER),
        WorldScopes::EMPTY
    );
    assert_eq!(
        WorldScopes::ALL.intersect(WorldScopes::MODERATOR),
        WorldScopes::EMPTY
    );

    let recognized = WorldScopes::all_recognized();
    assert_eq!(recognized.bits(), 0b0111_1111);
    assert!(recognized.is_builder());
    assert!(recognized.is_moderator());
    assert_eq!(
        recognized,
        WorldScopes::ALL
            .union(WorldScopes::BUILDER)
            .union(WorldScopes::MODERATOR)
    );

    // Every recognized bit mask round-trips through from_bits and serde; high bit is rejected.
    for bits in 0u8..=0x7f {
        let parsed = WorldScopes::from_bits(bits);
        assert!(parsed.is_some(), "bits {bits:#04x} must be valid");
        if let Some(scopes) = parsed {
            assert_eq!(scopes.bits(), bits);
            let encoded = serde_json::to_string(&scopes);
            assert_eq!(encoded.ok(), Some(bits.to_string()));
            assert_eq!(
                serde_json::from_str::<WorldScopes>(&bits.to_string()).ok(),
                Some(scopes)
            );
        }
    }
    for bits in 0x80u8..=0xff {
        assert_eq!(
            WorldScopes::from_bits(bits),
            None,
            "unrecognized high bit {bits:#04x} must be rejected"
        );
    }
}

#[test]
fn role_presets_and_wire_names_match_protocol_table() {
    assert_eq!(
        WorldScopes::ROLES,
        [
            "spectator",
            "observer",
            "player",
            "guest",
            "delegator",
            "builder",
            "moderator",
        ]
        .as_slice()
    );

    let expected_roles = [
        ("spectator", WorldScopes::JOIN),
        ("observer", WorldScopes::JOIN.union(WorldScopes::HISTORY)),
        ("player", WorldScopes::JOIN.union(WorldScopes::INPUT)),
        ("guest", WorldScopes::GUEST),
        ("delegator", WorldScopes::GUEST.union(WorldScopes::DELEGATE)),
        ("builder", WorldScopes::GUEST.union(WorldScopes::BUILDER)),
        (
            "moderator",
            WorldScopes::GUEST.union(WorldScopes::MODERATOR),
        ),
    ];
    for (name, expected) in expected_roles {
        assert_eq!(WorldScopes::from_role(name), Some(expected));
    }
    for unknown in ["", "Guest", "admin", "owner", "spectator "] {
        assert_eq!(
            WorldScopes::from_role(unknown),
            None,
            "unknown role {unknown:?} must return None"
        );
    }

    assert_eq!(
        WorldScopes::from_names(std::iter::empty::<&str>()),
        Some(WorldScopes::EMPTY)
    );
    assert_eq!(
        WorldScopes::from_names(["join", "join", "history"]),
        Some(WorldScopes::JOIN.union(WorldScopes::HISTORY))
    );
    assert_eq!(
        WorldScopes::from_names([
            "join",
            "chat",
            "history",
            "input",
            "delegate",
            "builder",
            "moderator",
        ]),
        Some(WorldScopes::all_recognized())
    );
    for bad in ["JOIN", "Chat", "admin", ""] {
        assert_eq!(
            WorldScopes::from_names(["join", bad]),
            None,
            "wire name {bad:?} must reject the whole scope list"
        );
    }
}

#[test]
fn implication_reads_chat_and_attenuation_enforce_protocol_rules() {
    // CHAT implies HISTORY; HISTORY does not imply CHAT.
    assert_eq!(
        WorldScopes::CHAT.implied(),
        WorldScopes::CHAT.union(WorldScopes::HISTORY)
    );
    assert_eq!(WorldScopes::HISTORY.implied(), WorldScopes::HISTORY);
    assert_eq!(WorldScopes::JOIN.implied(), WorldScopes::JOIN);

    assert!(WorldScopes::CHAT.reads_chat());
    assert!(WorldScopes::HISTORY.reads_chat());
    assert!(!WorldScopes::JOIN.reads_chat());
    assert!(!WorldScopes::INPUT.reads_chat());
    assert!(!WorldScopes::BUILDER.reads_chat());
    assert!(!WorldScopes::MODERATOR.reads_chat());

    // Attenuation requires DELEGATE on parent, JOIN on requested, and subset of parent.implied().
    let delegator = WorldScopes::GUEST.union(WorldScopes::DELEGATE);
    assert!(!delegator.contains(WorldScopes::HISTORY));
    // CHAT on delegator allows delegating HISTORY even though HISTORY bit is not directly set.
    let observer = WorldScopes::JOIN.union(WorldScopes::HISTORY);
    assert_eq!(delegator.attenuate(observer), Some(observer));
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN),
        Some(WorldScopes::JOIN)
    );
    // Missing JOIN is refused even when subset.
    assert_eq!(delegator.attenuate(WorldScopes::EMPTY), None);
    assert_eq!(delegator.attenuate(WorldScopes::CHAT), None);
    assert_eq!(delegator.attenuate(WorldScopes::HISTORY), None);
    // Escalation to admin authority bits is refused.
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::BUILDER)),
        None
    );
    assert_eq!(
        delegator.attenuate(WorldScopes::JOIN.union(WorldScopes::MODERATOR)),
        None
    );
    // Without DELEGATE, even self-attenuation to JOIN is refused.
    assert_eq!(WorldScopes::GUEST.attenuate(WorldScopes::JOIN), None);
    assert_eq!(
        WorldScopes::JOIN
            .union(WorldScopes::BUILDER)
            .attenuate(WorldScopes::JOIN),
        None
    );
}

#[test]
fn allows_effect_matches_provider_registry_required_scopes() {
    let spectator = WorldScopes::JOIN;
    let observer = WorldScopes::JOIN.union(WorldScopes::HISTORY);
    let chat_only = WorldScopes::CHAT;
    let history_only = WorldScopes::HISTORY;
    let admin_without_join = WorldScopes::BUILDER.union(WorldScopes::MODERATOR);

    let mut saw_chat = false;
    let mut saw_chat_read = false;
    let mut saw_join = false;

    for provider in PROVIDER_REGISTRY.entries() {
        match provider.required_scope {
            RequiredScope::Chat => {
                saw_chat = true;
                assert!(chat_only.allows_effect(provider.name));
                assert!(WorldScopes::GUEST.allows_effect(provider.name));
                assert!(!observer.allows_effect(provider.name));
                assert!(!spectator.allows_effect(provider.name));
                assert!(!admin_without_join.allows_effect(provider.name));
            }
            RequiredScope::ChatRead => {
                saw_chat_read = true;
                assert!(chat_only.allows_effect(provider.name));
                assert!(history_only.allows_effect(provider.name));
                assert!(observer.allows_effect(provider.name));
                assert!(!spectator.allows_effect(provider.name));
                assert!(!admin_without_join.allows_effect(provider.name));
            }
            RequiredScope::Join => {
                saw_join = true;
                assert!(spectator.allows_effect(provider.name));
                assert!(WorldScopes::GUEST.allows_effect(provider.name));
                assert!(!WorldScopes::EMPTY.allows_effect(provider.name));
                assert!(!chat_only.allows_effect(provider.name));
                assert!(!admin_without_join.allows_effect(provider.name));
            }
        }
    }

    assert!(
        saw_chat,
        "catalog must contain at least one Chat-scoped provider"
    );
    assert!(
        saw_chat_read,
        "catalog must contain at least one ChatRead-scoped provider"
    );
    assert!(
        saw_join,
        "catalog must contain at least one Join-scoped provider"
    );

    // Unknown providers fall back to RequiredScope::Join.
    assert!(spectator.allows_effect("unknown.future.provider"));
    assert!(!chat_only.allows_effect("unknown.future.provider"));
    assert!(!WorldScopes::EMPTY.allows_effect("unknown.future.provider"));
}

fn valid_scopes_strategy() -> impl Strategy<Value = WorldScopes> {
    (0u8..=0x7f).prop_filter_map("recognized bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn prop_implied_is_monotone_and_idempotent(scopes in valid_scopes_strategy()) {
        let implied = scopes.implied();
        prop_assert!(implied.contains(scopes));
        prop_assert_eq!(implied.implied(), implied);
        prop_assert_eq!(scopes.reads_chat(), implied.contains(WorldScopes::HISTORY));
    }

    #[test]
    fn prop_attenuation_is_strictly_monotone_and_requires_join_and_delegate(
        parent in valid_scopes_strategy(),
        requested in valid_scopes_strategy(),
    ) {
        match parent.attenuate(requested) {
            Some(child) => {
                prop_assert_eq!(child, requested);
                prop_assert!(parent.contains(WorldScopes::DELEGATE));
                prop_assert!(child.contains(WorldScopes::JOIN));
                prop_assert!(parent.implied().contains(child));
                prop_assert!(parent.implied().contains(child.implied()));
            }
            None => {
                prop_assert!(
                    !parent.contains(WorldScopes::DELEGATE)
                        || !requested.contains(WorldScopes::JOIN)
                        || !parent.implied().contains(requested)
                );
            }
        }
    }

    #[test]
    fn prop_union_and_intersect_satisfy_lattice_laws(
        a in valid_scopes_strategy(),
        b in valid_scopes_strategy(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(a.union(b)), a);
    }
}

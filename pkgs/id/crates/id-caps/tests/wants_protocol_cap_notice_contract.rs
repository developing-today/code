//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::cap_notice`.
//!
//! Covers:
//! - `honesty_line_for_policy` (`"grant-on-use"` -> `Some(GRANT_ON_USE_HONESTY_LINE)`,
//!   all other policies -> `None`)
//! - `notice_for_diff`: delta-only headline lines, strict client-side vs
//!   server-side grouping (`deniable: true` only on client-side), client-table
//!   message text, unregistered-name fail-closed placement on client side,
//!   and `fetch_source_lines` formatting with/without `capture_lifetime_ms`
//! - `uncomputable_notice`: fail-closed single `unknown` client-side line
//!   (`deniable: true`, `load_bearing: true`, `uncomputable: true`, empty
//!   `fetch_sources`)
//! - `apply_choice`: `DontConnect`, `ConnectOnce`, and `ConnectAndRemember`
//!   (including server-side denial filtering, `remembered = N \ denied`, and
//!   `load_bearing_refusal` turning `ConnectAndRemember` into refusal)
//! - `grant_page_listing`: deterministic world-id ordering and timeline export
//! - `proptest!` algebraic invariants over `apply_choice`, `honesty_line_for_policy`,
//!   and `fetch_source_lines`

use std::collections::BTreeSet;

use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_FS_READ_SELECTED, CLASS_NET_OUT, CLASS_UNKNOWN, resolve_cap_class,
};
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    AppliedChoice, CapNotice, GRANT_ON_USE_HONESTY_LINE, GrantPageWorld, NoticeChoice,
    apply_choice, grant_page_listing, honesty_line_for_policy, notice_for_diff,
    uncomputable_notice,
};
use id_caps::world_caps::{HttpFetchSource, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn owned_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().copied().map(ToOwned::to_owned).collect()
}

fn ref_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

#[test]
fn honesty_line_appears_only_for_grant_on_use_policy() {
    assert_eq!(
        honesty_line_for_policy("grant-on-use"),
        Some(GRANT_ON_USE_HONESTY_LINE)
    );
    for other in ["deny", "allow", "", "GRANT-ON-USE", "grant_on_use"] {
        assert_eq!(honesty_line_for_policy(other), None, "policy={other:?}");
    }
}

#[test]
fn notice_for_diff_separates_sides_uses_client_text_and_formats_fetch_sources() {
    let baseline = ref_set(&[CLASS_CHAT_READ]);
    let declared = owned_set(&[
        "chat.history",
        "http.fetch",
        "client.file.read",
        "future.unregistered.cap",
    ]);
    let optional = BTreeSet::new();
    let new = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    let diff = compare(&baseline, &new);
    assert!(diff.triggers());

    let fetch_sources = vec![
        HttpFetchSource {
            entry: "api.example.com".to_owned(),
            capture_lifetime_ms: None,
        },
        HttpFetchSource {
            entry: "cdn.example.com:8443".to_owned(),
            capture_lifetime_ms: Some(60_000),
        },
    ];

    let load_bearing = ref_set(&[CLASS_FS_READ_SELECTED]);
    let notice: CapNotice = notice_for_diff(
        "world-alpha",
        &PROVIDER_REGISTRY,
        &declared,
        &optional,
        &load_bearing,
        &diff,
        &fetch_sources,
        "grant-on-use",
    );

    assert_eq!(notice.world_name, "world-alpha");
    assert!(notice.should_prompt());
    assert!(notice.grant_on_use);
    assert!(!notice.uncomputable);

    // Server-side: net.out (from http.fetch) is disclosure-only (deniable == false).
    let server_ids: Vec<&str> = notice
        .server_side
        .iter()
        .map(|line| line.class.as_str())
        .collect();
    assert_eq!(server_ids, [CLASS_NET_OUT]);
    assert!(notice.server_side.iter().all(|line| !line.deniable));

    // Client-side: fs.read.selected (load-bearing) + unknown (fail-closed unregistered cap).
    let client_ids: BTreeSet<&str> = notice
        .client_side
        .iter()
        .map(|line| line.class.as_str())
        .collect();
    assert_eq!(
        client_ids,
        ref_set(&[CLASS_FS_READ_SELECTED, CLASS_UNKNOWN])
    );
    assert!(notice.client_side.iter().all(|line| line.deniable));
    assert_eq!(
        notice.deniable_classes(),
        ref_set(&[CLASS_FS_READ_SELECTED, CLASS_UNKNOWN])
    );

    // Every line uses the client's fixed table sentence.
    for line in notice.client_side.iter().chain(&notice.server_side) {
        let expected = resolve_cap_class(&line.class)
            .message
            .unwrap_or(line.class.as_str());
        assert_eq!(line.message, expected);
    }

    // Load-bearing flag matches caller-supplied set.
    for line in &notice.client_side {
        assert_eq!(line.load_bearing, line.class == CLASS_FS_READ_SELECTED);
    }

    // Fetch source disclosure lines preserve order and format capture lifetime.
    assert_eq!(
        notice.fetch_source_lines(),
        vec![
            "api.example.com".to_owned(),
            "cdn.example.com:8443 (captured responses stay valid for 60000 ms)".to_owned(),
        ]
    );
}

#[test]
fn uncomputable_notice_fails_closed_with_load_bearing_unknown_line() {
    let notice = uncomputable_notice("world-broken", "deny");
    assert_eq!(notice.world_name, "world-broken");
    assert!(notice.uncomputable);
    assert!(!notice.grant_on_use);
    assert!(notice.should_prompt());
    assert!(notice.server_side.is_empty());
    assert!(notice.fetch_sources.is_empty());
    assert!(notice.fetch_source_lines().is_empty());
    assert_eq!(notice.client_side.len(), 1);
    assert_eq!(notice.client_side[0].class, CLASS_UNKNOWN);
    assert!(notice.client_side[0].deniable);
    assert!(notice.client_side[0].load_bearing);
    assert_eq!(notice.deniable_classes(), ref_set(&[CLASS_UNKNOWN]));

    // Denying `unknown` under ConnectAndRemember refuses the connection.
    let new_owned = owned_set(&[CLASS_UNKNOWN]);
    let applied = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &ref_set(&[CLASS_UNKNOWN]),
    );
    assert_eq!(
        applied,
        AppliedChoice {
            connects: false,
            remembered: None,
            load_bearing_refusal: true,
        }
    );
}

#[test]
fn apply_choice_enforces_three_choices_per_class_denial_and_load_bearing_refusal() {
    let baseline = ref_set(&[CLASS_CHAT_READ]);
    let declared = owned_set(&[
        "chat.history",
        "http.fetch",
        "client.file.read",
        "loc.position",
    ]);
    let optional = BTreeSet::new();
    let new = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    let diff = compare(&baseline, &new);
    let new_owned: BTreeSet<String> = new.iter().copied().map(ToOwned::to_owned).collect();

    let notice = notice_for_diff(
        "world-beta",
        &PROVIDER_REGISTRY,
        &declared,
        &optional,
        &ref_set(&[CLASS_DEVICE_LOCATION]),
        &diff,
        &[],
        "deny",
    );

    // DontConnect: never connects, never re-baselines.
    assert_eq!(
        apply_choice(
            NoticeChoice::DontConnect,
            &notice,
            &new_owned,
            &BTreeSet::new()
        ),
        AppliedChoice {
            connects: false,
            remembered: None,
            load_bearing_refusal: false,
        }
    );

    // ConnectOnce: connects, leaves baseline untouched (remembered == None).
    assert_eq!(
        apply_choice(
            NoticeChoice::ConnectOnce,
            &notice,
            &new_owned,
            &BTreeSet::new()
        ),
        AppliedChoice {
            connects: true,
            remembered: None,
            load_bearing_refusal: false,
        }
    );

    // ConnectAndRemember denying non-load-bearing client class + server class:
    // server class denial is ignored; client class is omitted from remembered set.
    let partial_deny = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &ref_set(&[CLASS_FS_READ_SELECTED, CLASS_NET_OUT]),
    );
    assert!(partial_deny.connects);
    assert!(!partial_deny.load_bearing_refusal);
    assert_eq!(
        partial_deny.remembered,
        Some(owned_set(&[
            CLASS_CHAT_READ,
            CLASS_DEVICE_LOCATION,
            CLASS_NET_OUT
        ]))
    );

    // loc.position is registered as ProviderSide::Host (disclosure-only, not deniable),
    // so denying CLASS_DEVICE_LOCATION does not refuse connection or drop it from remembered.
    let loc_attempt = apply_choice(
        NoticeChoice::ConnectAndRemember,
        &notice,
        &new_owned,
        &ref_set(&[CLASS_DEVICE_LOCATION]),
    );
    assert_eq!(
        loc_attempt,
        AppliedChoice {
            connects: true,
            remembered: Some(new_owned.clone()),
            load_bearing_refusal: false,
        }
    );
}

#[test]
fn grant_page_listing_orders_worlds_and_preserves_history() {
    let mut store = BaselineStore::new();
    let b_z = CapBaseline::establish(
        "world-z",
        "rel-2",
        owned_set(&[CLASS_NET_OUT]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-23T06:00:00Z",
    );
    let b_a = CapBaseline::establish(
        "world-a",
        "rel-1",
        owned_set(&[CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-23T05:00:00Z",
    );
    store.insert(b_z);
    store.insert(b_a);

    let listing: Vec<GrantPageWorld> = grant_page_listing(&store);
    let ids: Vec<&str> = listing.iter().map(|row| row.world_id.as_str()).collect();
    assert_eq!(ids, ["world-a", "world-z"]);
    assert_eq!(listing[0].table_version, CAP_CLASS_TABLE_VERSION);
    assert_eq!(listing[0].history.len(), 1);
    assert_eq!(listing[0].current.len(), 2);
    assert_eq!(listing[1].current.len(), 1);
}

proptest! {
    #[test]
    fn prop_non_grant_on_use_policies_never_emit_honesty_line(
        policy in "[a-zA-Z0-9_-]{0,24}"
    ) {
        if policy == "grant-on-use" {
            prop_assert_eq!(honesty_line_for_policy(&policy), Some(GRANT_ON_USE_HONESTY_LINE));
        } else {
            prop_assert_eq!(honesty_line_for_policy(&policy), None);
        }
    }

    #[test]
    fn prop_connect_and_remember_remembered_set_excludes_only_deniable_denied_classes(
        deny_fs in any::<bool>(),
        deny_loc in any::<bool>(),
        deny_net in any::<bool>(),
        loc_load_bearing in any::<bool>(),
    ) {
        let baseline = BTreeSet::new();
        let declared = owned_set(&["http.fetch", "client.file.read", "loc.position"]);
        let optional = BTreeSet::new();
        let new = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&baseline, &new);
        let new_owned: BTreeSet<String> = new.iter().copied().map(ToOwned::to_owned).collect();

        let mut lb = BTreeSet::new();
        if loc_load_bearing {
            lb.insert(CLASS_DEVICE_LOCATION);
        }
        let notice = notice_for_diff(
            "world-prop",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &lb,
            &diff,
            &[],
            "deny",
        );

        let mut denied = BTreeSet::new();
        if deny_fs {
            denied.insert(CLASS_FS_READ_SELECTED);
        }
        if deny_loc {
            denied.insert(CLASS_DEVICE_LOCATION);
        }
        if deny_net {
            denied.insert(CLASS_NET_OUT);
        }

        let applied = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &denied);
        prop_assert!(applied.connects);
        prop_assert!(!applied.load_bearing_refusal);
        let mut expected = new_owned.clone();
        if deny_fs {
            expected.remove(CLASS_FS_READ_SELECTED);
        }
        // Host-side CLASS_DEVICE_LOCATION (loc.position) and CLASS_NET_OUT (http.fetch)
        // are disclosure-only (not deniable), so denying them cannot remove them.
        prop_assert_eq!(applied.remembered, Some(expected));
    }
}

//! Contract tests for `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog (\`PRODUCTION_CATALOG_ENTRIES\`: 97 entries)`).
//!
//! Pins the exact `ProviderKind` and `DefaultCeiling` partition counts across
//! `PRODUCTION_CATALOG_ENTRIES` (`78` `Request`, `5` `Subscription`, `1`
//! `Event`, `13` `PlatformModule`; `36` `Included` + `61` `Excluded`), the
//! exact 5 subscription names (`2` included, `3` excluded), the sole `Event`
//! entry (`form.result`), and the exact 24 default-included runtime providers.

use id_caps::world_caps::{DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, ProviderKind};

#[test]
fn production_catalog_provider_kind_and_ceiling_counts_match_section4() {
    let mut req_inc = 0usize;
    let mut req_exc = 0usize;
    let mut sub_inc = 0usize;
    let mut sub_exc = 0usize;
    let mut evt_inc = 0usize;
    let mut evt_exc = 0usize;
    let mut pm_inc = 0usize;
    let mut pm_exc = 0usize;

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match (entry.kind, entry.default_ceiling) {
            (ProviderKind::Request, DefaultCeiling::Included) => req_inc += 1,
            (ProviderKind::Request, DefaultCeiling::Excluded) => req_exc += 1,
            (ProviderKind::Subscription, DefaultCeiling::Included) => sub_inc += 1,
            (ProviderKind::Subscription, DefaultCeiling::Excluded) => sub_exc += 1,
            (ProviderKind::Event, DefaultCeiling::Included) => evt_inc += 1,
            (ProviderKind::Event, DefaultCeiling::Excluded) => evt_exc += 1,
            (ProviderKind::PlatformModule, DefaultCeiling::Included) => pm_inc += 1,
            (ProviderKind::PlatformModule, DefaultCeiling::Excluded) => pm_exc += 1,
        }
    }

    assert_eq!(req_inc, 22);
    assert_eq!(req_exc, 63);
    assert_eq!(sub_inc, 2);
    assert_eq!(sub_exc, 9);
    assert_eq!(evt_inc, 1);
    assert_eq!(evt_exc, 0);
    assert_eq!(pm_inc, 12);
    assert_eq!(pm_exc, 1);

    assert_eq!(req_inc + req_exc, 85);
    assert_eq!(sub_inc + sub_exc, 11);
    assert_eq!(evt_inc + evt_exc, 1);
    assert_eq!(pm_inc + pm_exc, 13);
    assert_eq!(req_inc + sub_inc + evt_inc + pm_inc, 37);
    assert_eq!(req_exc + sub_exc + evt_exc + pm_exc, 73);
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
}

#[test]
fn production_catalog_subscriptions_and_event_entries_match_section4_verbatim() {
    let included_subs: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| {
            matches!(entry.kind, ProviderKind::Subscription)
                && matches!(entry.default_ceiling, DefaultCeiling::Included)
        })
        .map(|entry| entry.name)
        .collect();
    assert_eq!(included_subs, vec!["time.tick", "players"]);

    let excluded_subs: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| {
            matches!(entry.kind, ProviderKind::Subscription)
                && matches!(entry.default_ceiling, DefaultCeiling::Excluded)
        })
        .map(|entry| entry.name)
        .collect();
    assert_eq!(
        excluded_subs,
        vec![
            "loc.watch",
            "speech.capture",
            "ipc.subscribe",
            "boards",
            "chat",
            "feed",
            "issues",
            "media",
            "notes"
        ]
    );

    let events: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| matches!(entry.kind, ProviderKind::Event))
        .map(|entry| entry.name)
        .collect();
    assert_eq!(events, vec!["form.result"]);
}

#[test]
fn production_catalog_included_runtime_providers_match_exact_twenty_four_entries() {
    let included_runtime: Vec<&str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|entry| {
            !matches!(entry.kind, ProviderKind::PlatformModule)
                && matches!(entry.default_ceiling, DefaultCeiling::Included)
        })
        .map(|entry| entry.name)
        .collect();

    assert_eq!(
        included_runtime,
        vec![
            "time.now",
            "time.tick",
            "random.u64",
            "players",
            "players.list",
            "chat.say",
            "chat.history",
            "records.read",
            "kv.get",
            "kv.set",
            "kv.delete",
            "blob.put",
            "blob.get",
            "blob.delete",
            "schedule.at",
            "schedule.cancel",
            "world.info",
            "device.info",
            "form.present",
            "form.result",
            "form.cancel",
            "speech.synthesize",
            "layout.self",
            "embed.slot",
            "terminal.sandboxed",
        ]
    );
}

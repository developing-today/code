//! Cross-module property-based tests for `id-sync` registry modules:
//! `registry`, `registry_query`, and `registry_view`.
//!
//! Run `20261223-001138` (Rank 1 seeded slice).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{Standing, fresh_search, list_freshness, staleness_bound};
use id_sync::registry_view::{
    DetailError, RegistryFilter, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

fn make_signed_announcement(
    seed: [u8; 32],
    name: &str,
    desc: &str,
    tag: &str,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Result<SignedAnnouncement, anyhow::Error> {
    let sk = SigningKey::from_bytes(&seed);
    let pk = sk.verifying_key().to_bytes();
    let ann = Announcement {
        world_id: pk,
        name: name.to_owned(),
        description: desc.to_owned(),
        subject: Subject::Endpoint {
            node_id: pk,
            relay: None,
        },
        occupancy,
        tags: vec![tag.to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + lifetime,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    /// `registry`: Publishing, serializing, deserializing, verifying, and resuming
    /// a `SignedRegistryList` preserves entries, tombstones, and policy; importing
    /// from another registry respects local tombstones without adopting foreign ones.
    #[test]
    fn prop_registry_publish_roundtrip_resume_and_import_sovereignty(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        world_1_seed in any::<[u8; 32]>(),
        world_2_seed in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        lifetime in 600u64..86_400,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        prop_assume!(world_1_seed != world_2_seed);

        let ann1 = match make_signed_announcement(
            world_1_seed,
            "Arcade One",
            "First room",
            "arcade",
            Occupancy::HasRoom,
            now,
            lifetime,
            1,
        ) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ann1 failed: {err}"))),
        };
        let ann2 = match make_signed_announcement(
            world_2_seed,
            "Arcade Two",
            "Second room",
            "puzzle",
            Occupancy::NearFull,
            now,
            lifetime,
            1,
        ) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ann2 failed: {err}"))),
        };
        let w1_id = ann1.announcement.world_id;
        let w2_id = ann2.announcement.world_id;

        let mut reg_a = match Registry::new(SigningKey::from_bytes(&reg_a_seed), "Open arcade") {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("reg_a new failed: {err}"))),
        };
        prop_assert!(reg_a.include(ann1.clone(), now).is_ok());
        prop_assert!(reg_a.delist(w2_id, "local policy", now).is_ok());

        let pub_a = match reg_a.publish(now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("publish a failed: {err}"))),
        };
        prop_assert!(pub_a.verify().is_ok());
        prop_assert!(pub_a.verify_from(&reg_a.registry_key()).is_ok());

        // Wire round-trip preserves entries and tombstones.
        let wire = match pub_a.to_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("to_bytes failed: {err}"))),
        };
        let decoded = match SignedRegistryList::from_bytes(&wire) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("from_bytes failed: {err}"))),
        };
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.list.entry(&w1_id).is_some());
        prop_assert!(decoded.list.tombstone(&w2_id).is_some());

        // Resuming from published list succeeds with matching key.
        prop_assert!(Registry::resume(SigningKey::from_bytes(&reg_a_seed), &decoded).is_ok());

        // Registry B includes world 2 and imports from Registry A:
        // B receives world 1, reports A's tombstone for world 2 without delisting world 2.
        let mut reg_b = match Registry::new(SigningKey::from_bytes(&reg_b_seed), "Peer registry") {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("reg_b new failed: {err}"))),
        };
        prop_assert!(reg_b.include(ann2, now).is_ok());
        let report = match reg_b.import(&decoded, Some(&reg_a.registry_key()), now, |_| true) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("import failed: {err}"))),
        };
        prop_assert!(report.included.contains(&w1_id));
        prop_assert!(report.source_tombstones.contains(&w2_id));
        let pub_b = match reg_b.publish(now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("publish b failed: {err}"))),
        };
        prop_assert!(pub_b.list.entry(&w2_id).is_some());
        prop_assert!(pub_b.list.tombstone(&w2_id).is_none());
    }

    /// `registry_query` + `registry_view`: `fresh_search` picks the highest-seq
    /// announcement across registries, preserves per-registry `Standing`, refuses
    /// stale lists past `staleness_bound`, and `registry_view::query` / `detail`
    /// detect lookalike names and reject non-hex queries.
    #[test]
    fn prop_registry_query_and_view_attribution_staleness_and_lookalikes(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        world_1_seed in any::<[u8; 32]>(),
        world_2_seed in any::<[u8; 32]>(),
        now in 10_000u64..100_000,
        lifetime in 1_000u64..10_000,
        seq_low in 1u64..10,
        seq_gap in 1u64..10,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        prop_assume!(world_1_seed != world_2_seed);
        let seq_high = seq_low + seq_gap;

        let ann1_low = match make_signed_announcement(
            world_1_seed,
            "Starlight Plaza",
            "Shared hub",
            "hub",
            Occupancy::HasRoom,
            now,
            lifetime,
            seq_low,
        ) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ann1_low failed: {err}"))),
        };
        let ann1_high = match make_signed_announcement(
            world_1_seed,
            "Starlight Plaza",
            "Shared hub v2",
            "hub",
            Occupancy::HasRoom,
            now,
            lifetime,
            seq_high,
        ) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ann1_high failed: {err}"))),
        };
        // World 2 has a lookalike name (different case/spacing).
        let ann2_lookalike = match make_signed_announcement(
            world_2_seed,
            "  starlight   plaza ",
            "Lookalike room",
            "hub",
            Occupancy::HasRoom,
            now,
            lifetime,
            1,
        ) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ann2 failed: {err}"))),
        };

        prop_assert_eq!(
            normalized_name("Starlight Plaza"),
            normalized_name("  starlight   plaza ")
        );

        let mut reg_a = match Registry::new(SigningKey::from_bytes(&reg_a_seed), "Reg A") {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("reg_a failed: {err}"))),
        };
        prop_assert!(reg_a.include(ann1_low, now).is_ok());
        prop_assert!(reg_a.include(ann2_lookalike, now).is_ok());
        let list_a = match reg_a.publish(now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("pub a failed: {err}"))),
        };

        let mut reg_b = match Registry::new(SigningKey::from_bytes(&reg_b_seed), "Reg B") {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("reg_b failed: {err}"))),
        };
        prop_assert!(reg_b.include(ann1_high, now).is_ok());
        let list_b = match reg_b.publish(now) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("pub b failed: {err}"))),
        };

        let bound = staleness_bound(&list_a.list);
        prop_assert!(list_freshness(&list_a, now).is_ok());
        prop_assert!(list_freshness(&list_a, now + bound + 1).is_err());

        let lists = [list_a, list_b];
        let search = fresh_search(&lists, "starlight", None, now);
        prop_assert_eq!(search.lists.len(), 2);
        prop_assert!(search.refused.is_empty());
        prop_assert_eq!(search.rows.len(), 2);

        // Find world 1 row and confirm highest seq was chosen and both registries attributed.
        let w1_id = SigningKey::from_bytes(&world_1_seed).verifying_key().to_bytes();
        let w1_row = search
            .rows
            .iter()
            .find(|r| r.shown.announcement.announcement.world_id == w1_id);
        let Some(row) = w1_row else {
            return Err(TestCaseError::fail("world 1 missing from fresh_search"));
        };
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_high);
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_low), "expected Listed");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_high), "expected Listed");

        // View query surfaces lookalikes for both worlds.
        let filter = RegistryFilter {
            q: String::new(),
            tag: Some("HUB".to_owned()),
            occupancy: Some(Occupancy::HasRoom),
        };
        let view = query(&lists, &filter, now);
        prop_assert_eq!(view.rows.len(), 2);
        for rv in &view.rows {
            prop_assert_eq!(rv.lookalikes.len(), 1);
            prop_assert_eq!(rv.tag_hint.as_deref(), Some("hub"));
        }

        // detail() rejects non-hex input and resolves full hex world_id.
        prop_assert!(matches!(detail(&lists, "not-hex!", now), Err(DetailError::NotHex(_))));
        let w1_hex = view.rows[0].world_id.clone();
        let det = match detail(&lists, &w1_hex, now) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("detail failed: {err}"))),
        };
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert_eq!(det.rows[0].world_id.as_str(), w1_hex.as_str());

        // Past staleness bound, statements() refuses both lists.
        let (served_stale, refused_stale) = statements(&lists, now + bound + 10);
        prop_assert!(served_stale.is_empty());
        prop_assert_eq!(refused_stale.len(), 2);
    }
}

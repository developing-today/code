//! Property-based tests for `id_sync::registry_signals` (Refs #18466).
//!
//! Verifies signature-checked snapshot deduplication and equivocation
//! rejection, deterministic curator ordering and strict expiry boundaries,
//! per-registry list/delist/relist history transitions, and cross-registry
//! continuity regression / conflict detection.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_TIME: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
    tag: &str,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [world_seed.wrapping_add(1); 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![tag.to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign announcement failed: {err}")))
}

fn world_id_for(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(seed: u8, policy: &str) -> Result<Registry, TestCaseError> {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), policy)
        .map_err(|err| TestCaseError::fail(format!("registry init failed: {err}")))
}

fn resign_list(
    mut list: SignedRegistryList,
    registry_seed: u8,
) -> Result<SignedRegistryList, TestCaseError> {
    let signing = SigningKey::from_bytes(&[registry_seed; 32]);
    let body = list
        .list
        .encode_body()
        .map_err(|err| TestCaseError::fail(format!("encode_body failed: {err}")))?;
    list.signature = signing.sign(&body).to_bytes();
    Ok(list)
}

fn ascii_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 3..16)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn verified_collapses_identical_seq_and_rejects_equivocation(
        world_seed in 1u8..100,
        reg_seed in 101u8..200,
        ann_seq in 1u64..1_000,
        delta in 1u64..300,
        desc in ascii_word(),
        other_desc in ascii_word(),
    ) {
        prop_assume!(desc != other_desc);
        let world_id = world_id_for(world_seed);
        let issued_at = BASE_TIME;
        let expires_at = BASE_TIME + 3_600;

        let mut reg = make_registry(reg_seed, "curated worlds")?;
        let ann = make_announcement(world_seed, ann_seq, issued_at, expires_at, &desc, "tag")?;
        reg.include(ann, issued_at + 5)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        let early = reg
            .publish(issued_at + 10)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let mut late = early.clone();
        late.list.published_at = early.list.published_at + delta;
        let late = resign_list(late, reg_seed)?;

        let forward = [early.clone(), late.clone()];
        let reverse = [late.clone(), early.clone()];
        let sl_fwd = SignalLists::verified(&forward)
            .map_err(|err| TestCaseError::fail(format!("verified forward failed: {err}")))?;
        let sl_rev = SignalLists::verified(&reverse)
            .map_err(|err| TestCaseError::fail(format!("verified reverse failed: {err}")))?;

        let cur_fwd = sl_fwd.curators(&world_id, issued_at + 20);
        let cur_rev = sl_rev.curators(&world_id, issued_at + 20);
        prop_assert_eq!(cur_fwd.len(), 1);
        prop_assert_eq!(cur_fwd[0].published_at, late.list.published_at);
        prop_assert_eq!(cur_fwd, cur_rev);

        // Equivocation: same registry, same list seq, different announcement payload.
        let mut alt_reg = make_registry(reg_seed, "curated worlds")?;
        let alt_ann = make_announcement(
            world_seed,
            ann_seq,
            issued_at,
            expires_at,
            &other_desc,
            "tag",
        )?;
        alt_reg
            .include(alt_ann, issued_at + 5)
            .map_err(|err| TestCaseError::fail(format!("alt include failed: {err}")))?;
        let equivocating = alt_reg
            .publish(issued_at + 10 + delta)
            .map_err(|err| TestCaseError::fail(format!("alt publish failed: {err}")))?;

        let conflict = [early, equivocating];
        prop_assert!(SignalLists::verified(&conflict).is_err());
    }

    #[test]
    fn curators_are_ordered_by_registry_key_and_respect_expiry_boundary(
        world_seed in 1u8..60,
        reg_seeds in proptest::collection::btree_set(61u8..250, 1..=4),
        ann_seq in 1u64..500,
        ttl in 100u64..10_000,
        desc in ascii_word(),
    ) {
        let world_id = world_id_for(world_seed);
        let issued_at = BASE_TIME;
        let expires_at = issued_at + ttl;
        let ann = make_announcement(world_seed, ann_seq, issued_at, expires_at, &desc, "open")?;

        let mut lists = Vec::new();
        for (idx, seed) in reg_seeds.iter().copied().enumerate() {
            let mut reg = make_registry(seed, "policy")?;
            reg.include(ann.clone(), issued_at + idx as u64 + 1)
                .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
            let published = reg
                .publish(issued_at + idx as u64 + 2)
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
            lists.push(published);
        }

        let mut reversed = lists.clone();
        reversed.reverse();

        let sl = SignalLists::verified(&lists)
            .map_err(|err| TestCaseError::fail(format!("verified failed: {err}")))?;
        let sl_rev = SignalLists::verified(&reversed)
            .map_err(|err| TestCaseError::fail(format!("verified reversed failed: {err}")))?;

        let live = sl.curators(&world_id, expires_at - 1);
        let live_rev = sl_rev.curators(&world_id, expires_at - 1);
        prop_assert_eq!(live.len(), reg_seeds.len());
        prop_assert_eq!(&live, &live_rev);

        for pair in live.windows(2) {
            prop_assert!(pair[0].registry_key < pair[1].registry_key);
        }
        for item in &live {
            prop_assert_eq!(item.announcement_seq, ann_seq);
        }

        // Strict `now < expires_at` boundary: at `expires_at` and after, world is no longer live.
        prop_assert!(sl.curators(&world_id, expires_at).is_empty());
        prop_assert!(sl.curators(&world_id, expires_at + 1).is_empty());
    }

    #[test]
    fn history_tracks_list_delist_relist_transitions_and_relisted_flag(
        world_seed in 1u8..80,
        reg_seed in 81u8..200,
        seq1 in 1u64..100,
        seq_step in 1u64..50,
        reason in ascii_word(),
    ) {
        let world_id = world_id_for(world_seed);
        let seq2 = seq1 + seq_step;
        let mut reg = make_registry(reg_seed, "moderation policy")?;

        let a1 = make_announcement(world_seed, seq1, BASE_TIME, BASE_TIME + 7_200, "first", "one")?;
        reg.include(a1, BASE_TIME + 10)
            .map_err(|err| TestCaseError::fail(format!("include 1 failed: {err}")))?;
        let snap1 = reg
            .publish(BASE_TIME + 20)
            .map_err(|err| TestCaseError::fail(format!("publish 1 failed: {err}")))?;

        reg.delist(world_id, &reason, BASE_TIME + 30)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;
        let snap2 = reg
            .publish(BASE_TIME + 40)
            .map_err(|err| TestCaseError::fail(format!("publish 2 failed: {err}")))?;

        let a2 = make_announcement(
            world_seed,
            seq2,
            BASE_TIME + 50,
            BASE_TIME + 7_200,
            "relisted",
            "two",
        )?;
        reg.include(a2, BASE_TIME + 60)
            .map_err(|err| TestCaseError::fail(format!("include 2 failed: {err}")))?;
        let snap3 = reg
            .publish(BASE_TIME + 70)
            .map_err(|err| TestCaseError::fail(format!("publish 3 failed: {err}")))?;

        // Before relist: 2 snapshots -> not relisted, current state is Delisted.
        let prefix = [snap1.clone(), snap2.clone()];
        let sl_prefix = SignalLists::verified(&prefix)
            .map_err(|err| TestCaseError::fail(format!("verified prefix failed: {err}")))?;
        let hist_prefix = sl_prefix.history(&world_id);
        prop_assert_eq!(hist_prefix.len(), 1);
        prop_assert!(!hist_prefix[0].relisted());
        let prefix_delisted = matches!(
            hist_prefix[0].current(),
            Some(HistoryState::Delisted { reason: r, .. }) if r == &reason
        );
        prop_assert!(prefix_delisted);

        // After relist (even when snapshots arrive out of order): relisted == true.
        let full = [snap3, snap1, snap2];
        let sl_full = SignalLists::verified(&full)
            .map_err(|err| TestCaseError::fail(format!("verified full failed: {err}")))?;
        let hist_full = sl_full.history(&world_id);
        prop_assert_eq!(hist_full.len(), 1);
        prop_assert_eq!(hist_full[0].events.len(), 3);
        prop_assert!(hist_full[0].relisted());
        let full_listed = matches!(
            hist_full[0].current(),
            Some(HistoryState::Listed { announcement_seq, .. }) if *announcement_seq == seq2
        );
        prop_assert!(full_listed);
    }

    #[test]
    fn continuity_detects_monotonic_span_regressions_and_conflicting_seqs(
        world_seed in 1u8..60,
        reg_a_seed in 61u8..130,
        reg_b_seed in 131u8..200,
        seq1 in 1u64..500,
        seq_gap in 1u64..100,
        time_gap in 1u64..1_000,
        desc_a in ascii_word(),
        desc_b in ascii_word(),
    ) {
        prop_assume!(desc_a != desc_b);
        let world_id = world_id_for(world_seed);
        let seq2 = seq1 + seq_gap;
        let t1 = BASE_TIME;
        let t2 = BASE_TIME + time_gap;

        // 1. Clean monotonic progression across two registries.
        let mut ra = make_registry(reg_a_seed, "a")?;
        let mut rb = make_registry(reg_b_seed, "b")?;
        let ann1 = make_announcement(world_seed, seq1, t1, t2 + 3_600, &desc_a, "alpha")?;
        let ann2 = make_announcement(world_seed, seq2, t2, t2 + 3_600, &desc_b, "beta")?;
        ra.include(ann1.clone(), t1 + 1)
            .map_err(|err| TestCaseError::fail(format!("ra include failed: {err}")))?;
        rb.include(ann2, t2 + 1)
            .map_err(|err| TestCaseError::fail(format!("rb include failed: {err}")))?;
        let la = ra
            .publish(t1 + 2)
            .map_err(|err| TestCaseError::fail(format!("ra publish failed: {err}")))?;
        let lb = rb
            .publish(t2 + 2)
            .map_err(|err| TestCaseError::fail(format!("rb publish failed: {err}")))?;

        let clean_lists = [la.clone(), lb];
        let sl_clean = SignalLists::verified(&clean_lists)
            .map_err(|err| TestCaseError::fail(format!("verified clean failed: {err}")))?;
        let sig_clean = sl_clean.signals(&world_id, t2 + 10);
        prop_assert!(sig_clean.continuity.regressions.is_empty());
        prop_assert!(sig_clean.continuity.conflicting_seqs.is_empty());
        prop_assert!(!sig_clean.contested);
        prop_assert_eq!(sig_clean.continuity.span_seconds(), time_gap);
        prop_assert_eq!(sig_clean.continuity.latest().map(|l| l.seq), Some(seq2));

        // 2. Timestamp regression at higher seq.
        let mut rb_reg = make_registry(reg_b_seed, "b")?;
        let regressed = make_announcement(
            world_seed,
            seq2,
            t1.saturating_sub(time_gap),
            t2 + 3_600,
            &desc_b,
            "beta",
        )?;
        rb_reg
            .include(regressed, t2 + 1)
            .map_err(|err| TestCaseError::fail(format!("rb_reg include failed: {err}")))?;
        let lb_reg = rb_reg
            .publish(t2 + 2)
            .map_err(|err| TestCaseError::fail(format!("rb_reg publish failed: {err}")))?;
        let reg_lists = [la.clone(), lb_reg];
        let sl_reg = SignalLists::verified(&reg_lists)
            .map_err(|err| TestCaseError::fail(format!("verified reg failed: {err}")))?;
        let cont_reg = sl_reg.continuity(&world_id);
        prop_assert_eq!(cont_reg.regressions, vec![seq2]);

        // 3. Same world seq with divergent payloads across registries is a
        // continuity conflict, not `contested`: production defines
        // `contested` as one registry's newest snapshot delisting the world
        // while another includes it now (registry_signals.rs:197-199,
        // 379-381). Both registries list the world here, so it is uncontested.
        let mut rb_conf = make_registry(reg_b_seed, "b")?;
        let conflict_ann = make_announcement(world_seed, seq1, t1, t2 + 3_600, &desc_b, "gamma")?;
        rb_conf
            .include(conflict_ann, t1 + 5)
            .map_err(|err| TestCaseError::fail(format!("rb_conf include failed: {err}")))?;
        let lb_conf = rb_conf
            .publish(t1 + 6)
            .map_err(|err| TestCaseError::fail(format!("rb_conf publish failed: {err}")))?;
        let conf_lists = [la.clone(), lb_conf];
        let sl_conf = SignalLists::verified(&conf_lists)
            .map_err(|err| TestCaseError::fail(format!("verified conf failed: {err}")))?;
        let sig_conf = sl_conf.signals(&world_id, t1 + 10);
        prop_assert_eq!(sig_conf.continuity.conflicting_seqs, vec![seq1]);
        prop_assert!(!sig_conf.contested);

        // 4. True contested case: registry B's newest snapshot delists the
        // world while registry A still includes it.
        rb_conf
            .delist(world_id, "disputed", t1 + 7)
            .map_err(|err| TestCaseError::fail(format!("rb_conf delist failed: {err}")))?;
        let lb_delisted = rb_conf
            .publish(t1 + 8)
            .map_err(|err| TestCaseError::fail(format!("rb_conf delist publish failed: {err}")))?;
        let contested_lists = [la, lb_delisted];
        let sl_contested = SignalLists::verified(&contested_lists)
            .map_err(|err| TestCaseError::fail(format!("verified contested failed: {err}")))?;
        let sig_contested = sl_contested.signals(&world_id, t1 + 10);
        prop_assert_eq!(sig_contested.curators.len(), 1);
        prop_assert!(sig_contested.contested);
    }
}

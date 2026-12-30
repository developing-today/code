rop_assert!(reg
            .admit(
                String::from("r-attest"),
                bad_vk,
                String::from("p1"),
                admitted_at,
                1,
                None,
                payload.clone(),
            )
            .is_ok());

        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-bad"),
                subject: RevocationSubject::Key(bad_vk),
                effective_from: admitted_at,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: admitted_at,
            })
            .is_ok(), "expected the asserted outcome");
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-att"),
                subject: RevocationSubject::Key(revoked_att_vk),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .is_ok(), "expected the asserted outcome");
        prop_assert!(reg
            .admit(String::from("r4"), k2, String::from("p2"), t0, 1, None, vec![4])
            .is_ok());

        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-1"),
                subject: RevocationSubject::Key(k1),
                effective_from: t0,
                effective_until: Some(t0.saturating_add(100)),
                reason: RevocationReason::KeyCompromise,
                recorded_at: t0,
            })
            .is_ok(), "expected the asserted outcome");
        prop_assert!(reg
            .revalidate(
                "r3",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: t0.saturating_add(1),
                },
                t0.saturating_add(2),
            )
            .is_ok(), "expected the asserted outcome");

        let summary = reg.summary_at(probe);
        prop_assert_eq!(summary.total_revocations, reg.revocations().len());
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(probe));
        prop_assert_eq!(summary.total_records, reg.records().len());
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            summary.total_records
        );
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.revalidated_records,
            reg.releasable_count()
        );
    }
}

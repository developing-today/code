// World membership: the governance actions expel and admit (#18842).

use super::*;

use id_caps::governance::GovernanceScopes;

/// The key an authority records in a membership entry: `None` for the
/// process admin, the signing key otherwise.
pub(super) fn recorded_by(authority: &Authority) -> Option<String> {
    match authority {
        Authority::Admin => None,
        Authority::Signed(key) => Some(key.clone()),
    }
}

impl WorldActor {
    /// Trusted host root provisioning, deliberately separate from the legacy
    /// Authority scope mapping. No transport exposes this operation implicitly.
    pub(in crate::world::actor) fn trusted_bootstrap_governance(
        &mut self,
        authority: &Authority,
        target: &JoinCapability,
        scopes: GovernanceScopes,
    ) -> Result<u64> {
        self.check_writable()?;
        ensure!(
            matches!(authority, Authority::Admin),
            "trusted governance bootstrap requires process admin"
        );
        self.assign_governance(target, scopes, None)
    }

    pub(in crate::world::actor) fn delegate_governance(
        &mut self,
        token: &JoinCapability,
        target: &JoinCapability,
        scopes: GovernanceScopes,
    ) -> Result<u64> {
        self.check_writable()?;
        let issuer = self
            .core
            .authorize_governance(token, GovernanceScopes::DELEGATE)?;
        self.check_admission(issuer)?;
        ensure!(
            self.core
                .effective_governance_scopes(issuer)?
                .attenuate(scopes)
                .is_some(),
            "governance delegation must attenuate"
        );
        self.assign_governance(target, scopes, Some(issuer))
    }

    fn assign_governance(
        &mut self,
        target: &JoinCapability,
        scopes: GovernanceScopes,
        delegated_by: Option<u64>,
    ) -> Result<u64> {
        let participant_id = self.core.authorize(target, WorldScopes::EMPTY)?;
        self.check_admission(participant_id)?;
        self.core
            .validate_governance_assignment(participant_id, scopes, delegated_by)?;
        self.persist(JournalEntry::GovernanceGranted {
            participant_id,
            scopes,
            delegated_by,
        })?;
        self.core
            .apply_governance_assignment(participant_id, scopes, delegated_by);
        Ok(participant_id)
    }

    /// Expel `subject` (#18842, the governance action **expel**): revoke
    /// every live capability acting for the account, with everything
    /// delegated from each, and refuse to mint it another until it is
    /// admitted again. Expulsion is not **revoke**: revoke removes one
    /// capability tree, expel removes the account. Returns `false` when the
    /// account is already expelled.
    ///
    /// The revocations and the expulsion are journaled as one transaction.
    /// Like a revoke, they take effect in memory even if the append fails:
    /// denying access is the safe side, and the failure is surfaced.
    pub(in crate::world::actor) fn expel(
        &mut self,
        authority: &Authority,
        subject: &str,
    ) -> Result<bool> {
        self.check_writable()?;
        self.require_governance(authority, GovernanceScopes::EXPEL, "expels an account")?;
        ensure!(
            self.core.directory().account(subject).is_some(),
            "unknown account {subject:?}"
        );
        if self.core.is_expelled(subject) {
            return Ok(false);
        }
        let at_ms = Some(self.core.clock().now_ms());
        let mut entries = Vec::new();
        let mut revoked = Vec::new();
        for participant_id in self.core.live_capabilities_for(subject) {
            let tree = self.core.revoke_tree_at(participant_id, None, at_ms);
            if !tree.is_empty() {
                entries.push(JournalEntry::Revoked {
                    participant_id,
                    by: None,
                    revoked_at: at_ms,
                });
                revoked.extend(tree);
            }
        }
        let by = recorded_by(authority);
        entries.push(JournalEntry::Expelled {
            subject: subject.to_owned(),
            by: by.clone(),
            at_ms,
        });
        self.core
            .expelled
            .insert(subject.to_owned(), Expulsion { by, at_ms });
        let persisted = self.persist_transaction(&entries);
        for id in revoked {
            let _ = self.revocation_sender.send(id);
        }
        persisted.map(|()| true)
    }

    /// Admit `subject` again (#18842, the governance action **admit**):
    /// lift its expulsion, so the world may mint capabilities for it once
    /// more. Capabilities the expulsion revoked stay revoked. Returns
    /// `false` when the account is not expelled. The admission is
    /// journaled before it takes effect, since admitting widens access.
    pub(in crate::world::actor) fn admit(
        &mut self,
        authority: &Authority,
        subject: &str,
    ) -> Result<bool> {
        self.check_writable()?;
        self.require_governance(authority, GovernanceScopes::ADMIT, "admits an account")?;
        if !self.core.is_expelled(subject) {
            return Ok(false);
        }
        self.persist(JournalEntry::Admitted {
            subject: subject.to_owned(),
            by: recorded_by(authority),
            at_ms: Some(self.core.clock().now_ms()),
        })?;
        self.core.expelled.remove(subject);
        Ok(true)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn test_actor() -> WorldActor {
        let core = WorldCore::new("membership-prop-world", WorldLimits::default()).unwrap();
        WorldActor::for_test(core, Box::<EmptyWorldProgram>::default(), None)
    }

    fn issue_guest(actor: &mut WorldActor, name: &str) -> (u64, JoinCapability) {
        let (participant, token) = actor
            .core
            .issue_capability(name, WorldScopes::GUEST, CapabilityBounds::default())
            .unwrap();
        (participant.id, token)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn prop_recorded_by_preserves_signed_key_and_maps_admin_to_none(
            key in ".*",
        ) {
            prop_assert_eq!(recorded_by(&Authority::Admin), None);
            prop_assert_eq!(
                recorded_by(&Authority::Signed(key.clone())),
                Some(key)
            );
        }

        #[test]
        fn prop_trusted_bootstrap_governance_rejects_any_signed_authority(
            key in ".{1,48}",
            bits in 0_u16..=GovernanceScopes::all_recognized().bits(),
        ) {
            let scopes = GovernanceScopes::from_bits(bits & GovernanceScopes::all_recognized().bits())
                .unwrap();
            let mut actor = test_actor();
            let (_, target) = issue_guest(&mut actor, "target");

            prop_assert!(
                actor
                    .trusted_bootstrap_governance(&Authority::Signed(key), &target, scopes)
                    .is_err()
            );
        }

        #[test]
        fn prop_delegate_governance_enforces_attenuation_and_no_self_or_duplicate_grant(
            root_raw in any::<u16>(),
            child_raw in any::<u16>(),
        ) {
            let mask = GovernanceScopes::all_recognized().bits();
            let root_scopes = GovernanceScopes::from_bits(root_raw & mask).unwrap();
            let child_scopes = GovernanceScopes::from_bits(child_raw & mask).unwrap();

            let mut actor = test_actor();
            let (root_id, root_token) = issue_guest(&mut actor, "root");
            let (target_id, target_token) = issue_guest(&mut actor, "target");

            let bootstrapped = actor
                .trusted_bootstrap_governance(&Authority::Admin, &root_token, root_scopes)
                .unwrap();
            prop_assert_eq!(bootstrapped, root_id);

            // Self-delegation must always fail regardless of scopes.
            prop_assert!(
                actor
                    .delegate_governance(&root_token, &root_token, child_scopes)
                    .is_err()
            );

            let delegated = actor.delegate_governance(&root_token, &target_token, child_scopes);
            if root_scopes.attenuate(child_scopes).is_some() {
                prop_assert_eq!(delegated.unwrap(), target_id);
                // Re-assigning governance to the same participant must fail.
                prop_assert!(
                    actor
                        .delegate_governance(&root_token, &target_token, child_scopes)
                        .is_err()
                );
            } else {
                prop_assert!(delegated.is_err());
            }
        }

        #[test]
        fn prop_expel_rejects_unknown_account_and_admit_is_noop_when_not_expelled(
            subject in "[a-z][a-z0-9_-]{0,15}",
        ) {
            let mut actor = test_actor();
            prop_assert!(actor.expel(&Authority::Admin, &subject).is_err());
            prop_assert_eq!(actor.admit(&Authority::Admin, &subject).unwrap(), false);
        }
    }
}

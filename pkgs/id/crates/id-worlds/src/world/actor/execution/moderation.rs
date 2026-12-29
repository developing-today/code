// Moderation, policy, and capability-ceiling operations.

use super::*;

impl WorldActor {
    /// Refuse unless `authority` carries every governance action in
    /// `action` (#18842). The refusal names the missing actions, so a
    /// moderator refused an action outside the moderation neighbourhood
    /// learns which action it lacks rather than only that it is not an
    /// admin.
    pub(in crate::world::actor) fn require_governance(
        &self,
        authority: &Authority,
        action: id_caps::governance::GovernanceScopes,
        what: &str,
    ) -> Result<()> {
        let held = authority.governance_scopes(self.core.directory());
        if held.contains(action) {
            return Ok(());
        }
        Err(crate::directory::Refusal::Forbidden(governance_refusal(held, action, what)).into())
    }

    /// World-policy changes (isolation, cross-world writes, file scope)
    /// stay with the moderation neighbourhood: an admin or a directory
    /// moderator. They are policy, not one of the governance record's
    /// eight actions, so they gate on the whole moderator preset.
    pub(in crate::world::actor) fn require_moderation(
        &self,
        authority: &Authority,
        what: &str,
    ) -> Result<()> {
        self.require_governance(
            authority,
            id_caps::governance::GovernanceScopes::MODERATION,
            what,
        )
    }

    /// The world's owner (an account holding an admin seat in one of its
    /// groups) or the operator (the process admin) may change its
    /// lifecycle; everyone else gets the same forbidden refusal any other
    /// owner-only act gives (#10694).
    pub(in crate::world::actor) fn require_ownership(
        &self,
        authority: &Authority,
        what: &str,
    ) -> Result<()> {
        let directory = self.core.directory();
        let allowed = match authority {
            Authority::Admin => true,
            Authority::Signed(key) => directory.account_for_key(key).is_some_and(|account| {
                directory.groups().any(|group| {
                    directory.level_in(&account, group.id) == Some(crate::directory::Level::Admin)
                })
            }),
        };
        if allowed {
            Ok(())
        } else {
            Err(crate::directory::Refusal::Forbidden(format!(
                "only the world's owner or the operator {what}"
            ))
            .into())
        }
    }

    pub(in crate::world::actor) fn set_isolation(
        &mut self,
        authority: &Authority,
        isolation: Isolation,
    ) -> Result<Isolation> {
        self.check_writable()?;
        self.require_moderation(authority, "changes isolation")?;
        self.persist(JournalEntry::Isolation { isolation })?;
        self.core.isolation = isolation;
        Ok(isolation)
    }

    pub(in crate::world::actor) fn set_cross_world_write(
        &mut self,
        authority: &Authority,
        enabled: bool,
    ) -> Result<WorldPolicy> {
        self.check_writable()?;
        self.require_moderation(authority, "changes cross-world writes")?;
        if !enabled && self.core.cross_world_forced && *authority != Authority::Admin {
            return Err(crate::directory::Refusal::Forbidden(
                "the admin forced cross-world writes on; only the admin can turn them off"
                    .to_owned(),
            )
            .into());
        }
        self.persist(JournalEntry::CrossWorldWrite { enabled })?;
        self.core.cross_world_write = enabled;
        if !enabled {
            self.core.cross_world_forced = false;
        }
        Ok(self.core.policy())
    }

    pub(in crate::world::actor) fn force_cross_world_write(
        &mut self,
        authority: &Authority,
    ) -> Result<WorldPolicy> {
        self.check_writable()?;
        if *authority != Authority::Admin {
            return Err(crate::directory::Refusal::Forbidden(
                "only the admin forces cross-world writes".to_owned(),
            )
            .into());
        }
        if self.core.isolation == Isolation::Isolated {
            return Err(crate::directory::Refusal::Forbidden(
                "an isolated world cannot be forced to accept cross-world writes; unisolate it first"
                    .to_owned(),
            )
            .into());
        }
        self.persist(JournalEntry::CrossWorldWriteForced)?;
        self.core.cross_world_write = true;
        self.core.cross_world_forced = true;
        Ok(self.core.policy())
    }

    pub(in crate::world::actor) fn set_file_scope(
        &mut self,
        authority: &Authority,
        scope: FileScope,
        write_override: Option<bool>,
    ) -> Result<WorldPolicy> {
        self.check_writable()?;
        self.require_moderation(authority, "changes the file scope")?;
        if write_override.is_some() && *authority != Authority::Admin {
            return Err(crate::directory::Refusal::Forbidden(
                "only the admin sets the file write override".to_owned(),
            )
            .into());
        }
        self.persist(JournalEntry::FileScope { scope })?;
        self.core.file_scope = scope;
        if let Some(enabled) = write_override {
            self.persist(JournalEntry::FileWriteOverride { enabled })?;
            self.core.file_write_override = enabled;
        }
        Ok(self.core.policy())
    }

    /// Replace the world's capability ceiling. It takes effect now: uses and
    /// subscriptions the ceiling excludes are refused from here on. Grants are
    /// kept, so lifting the ceiling again restores them.
    pub(in crate::world::actor) fn set_caps_ceiling(
        &mut self,
        ceiling: Vec<String>,
    ) -> Result<CapsReport> {
        self.check_writable()?;
        crate::world_caps::validate_ceiling_names(&ceiling)?;
        let ceiling: BTreeSet<String> = ceiling.into_iter().collect();
        self.persist(JournalEntry::CapsCeiling {
            ceiling: ceiling.iter().cloned().collect(),
        })?;
        self.core.caps_ceiling = ceiling;
        self.core.sync_ledger_ceiling();
        self.reconcile_subscriptions();
        self.caps_report()
    }

    /// Replace the active program's declared `http.fetch` source set
    /// (#18746) and journal it when it changes (#18887), in the same
    /// whole-set style as the capability ceiling: a reader of the
    /// journal can then tell which declaration was in force for any
    /// later entry. A declaration equal to the stored one, after
    /// canonicalization, writes nothing and returns `false`. It takes
    /// effect at once: the next `http.fetch` check uses it.
    pub(in crate::world::actor) fn set_http_fetch_sources(
        &mut self,
        sources: Option<Vec<crate::world_caps::HttpFetchSource>>,
    ) -> Result<bool> {
        self.check_writable()?;
        let sources = crate::world::WorldCore::canonical_http_fetch_sources(sources)?;
        if sources == self.core.http_fetch_sources {
            return Ok(false);
        }
        self.persist(JournalEntry::HttpFetchSources {
            sources: sources.clone(),
        })?;
        self.core.http_fetch_sources = sources;
        Ok(true)
    }

    /// Change how the active bundle install follows later versions
    /// (#8546) and journal it before the record changes. A policy equal to
    /// the current one writes nothing and returns `false`.
    pub(in crate::world::actor) fn set_install_policy(
        &mut self,
        policy: crate::world::InstallPolicy,
    ) -> Result<bool> {
        self.check_writable()?;
        let Some(module_hash) = self.core.active_module_hash.clone() else {
            anyhow::bail!("no program is installed");
        };
        let Some(crate::world::ModuleProvenance::Bundle(record)) =
            self.core.active_module_provenance.as_ref()
        else {
            anyhow::bail!("the active program is not a bundle install");
        };
        if record.policy == policy {
            return Ok(false);
        }
        self.persist(JournalEntry::InstallPolicySet {
            module_hash,
            policy,
        })?;
        if let Some(crate::world::ModuleProvenance::Bundle(record)) =
            self.core.active_module_provenance.as_mut()
        {
            record.policy = policy;
        }
        Ok(true)
    }

    /// Re-check subscriptions after an authority change. An armed one that is
    /// no longer granted is dropped and its tick disarmed. Every refused one is
    /// dropped too, so the next pass decides it again: a refusal that still
    /// holds is announced again, and one the change now grants is armed.
    pub(in crate::world::actor) fn reconcile_subscriptions(&mut self) {
        let ledger = &self.core.ledger;
        let refused = &self.denied_subs;
        self.active_subs
            .retain(|sub| !refused.contains(&sub.spec()) && ledger.is_granted(sub.cap()));
        self.denied_subs.clear();
        let active = &self.active_subs;
        self.ticks
            .retain(|ms, _| active.contains(&Subscription::Tick(*ms)));
        // Location watches disarm alongside ticks (#2341, PR #8643
        // Codex P1): a watch whose capability authority was removed
        // must stop delivering readings, not merely lose its
        // subscription record.
        self.loc_watches
            .retain(|ms, _| active.contains(&Subscription::LocWatch(*ms)));
    }

    /// The capability report an admin sees.
    pub(in crate::world::actor) fn caps_report(&mut self) -> Result<CapsReport> {
        let requested = match self.program.wants() {
            Ok(Some(text)) => crate::world_caps::parse_wants(&text)
                .map(|wants| wants.caps().into_iter().collect::<Vec<_>>())
                .unwrap_or_default(),
            Ok(None) => Vec::new(),
            Err(_) => Vec::new(),
        };
        let granted: Vec<String> = self.core.ledger.granted().iter().cloned().collect();
        let effective: Vec<String> = self.core.ledger.effective().into_iter().collect();
        let missing: Vec<String> = requested
            .iter()
            .filter(|cap| !effective.contains(cap))
            .cloned()
            .collect();
        Ok(CapsReport {
            granted,
            requested,
            missing,
            usage: self.core.ledger.usage().clone(),
            policy: if self.core.ledger.grant_on_use() {
                "grant-on-use"
            } else {
                "deny"
            }
            .to_owned(),
            catalog: crate::world_caps::PROVIDER_REGISTRY
                .ordered_names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            ceiling: self.core.caps_ceiling.iter().cloned().collect(),
            effective,
            view_failures: self.view_failures,
        })
    }
}

/// The refusal text for an authority holding `held` that asked for
/// `action`. The moderation neighbourhood keeps its long-standing
/// wording; any other action names what is missing.
fn governance_refusal(
    held: id_caps::governance::GovernanceScopes,
    action: id_caps::governance::GovernanceScopes,
    what: &str,
) -> String {
    if action == id_caps::governance::GovernanceScopes::MODERATION {
        format!("only an admin or a moderator {what}")
    } else {
        let missing = governance_names(action.bits() & !held.bits());
        format!("only a holder of the {missing} governance action {what}")
    }
}

/// The wire names of the governance actions in `bits`, joined by `+`.
fn governance_names(bits: u16) -> String {
    const NAMES: [(id_caps::governance::GovernanceScopes, &str); 9] = [
        (id_caps::governance::GovernanceScopes::FLAG, "flag"),
        (id_caps::governance::GovernanceScopes::HIDE, "hide"),
        (
            id_caps::governance::GovernanceScopes::CLOSE_REPORT,
            "close_report",
        ),
        (
            id_caps::governance::GovernanceScopes::DECIDE_APPEAL,
            "decide_appeal",
        ),
        (id_caps::governance::GovernanceScopes::REVOKE, "revoke"),
        (id_caps::governance::GovernanceScopes::ADMIT, "admit"),
        (id_caps::governance::GovernanceScopes::EXPEL, "expel"),
        (id_caps::governance::GovernanceScopes::SUCCEED, "succeed"),
        (id_caps::governance::GovernanceScopes::DELEGATE, "delegate"),
    ];
    NAMES
        .iter()
        .filter(|(scope, _)| bits & scope.bits() != 0)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::governance_refusal;
    use id_caps::governance::GovernanceScopes;

    #[test]
    fn moderation_refusal_keeps_its_wording() {
        assert_eq!(
            governance_refusal(
                GovernanceScopes::EMPTY,
                GovernanceScopes::MODERATION,
                "changes isolation"
            ),
            "only an admin or a moderator changes isolation"
        );
    }

    #[test]
    fn other_refusals_name_only_the_missing_actions() {
        assert_eq!(
            governance_refusal(
                GovernanceScopes::MODERATION,
                GovernanceScopes::CLOSE_REPORT.union(GovernanceScopes::EXPEL),
                "expels a participant"
            ),
            "only a holder of the expel governance action expels a participant"
        );
        assert_eq!(
            governance_refusal(
                GovernanceScopes::EMPTY,
                GovernanceScopes::ADMIT.union(GovernanceScopes::SUCCEED),
                "hands the world on"
            ),
            "only a holder of the admit+succeed governance action hands the world on"
        );
    }

    mod property_tests {
        use super::super::{governance_names, governance_refusal};
        use id_caps::governance::GovernanceScopes;
        use proptest::prelude::*;

        const KNOWN: [(GovernanceScopes, &str); 9] = [
            (GovernanceScopes::FLAG, "flag"),
            (GovernanceScopes::HIDE, "hide"),
            (GovernanceScopes::CLOSE_REPORT, "close_report"),
            (GovernanceScopes::DECIDE_APPEAL, "decide_appeal"),
            (GovernanceScopes::REVOKE, "revoke"),
            (GovernanceScopes::ADMIT, "admit"),
            (GovernanceScopes::EXPEL, "expel"),
            (GovernanceScopes::SUCCEED, "succeed"),
            (GovernanceScopes::DELEGATE, "delegate"),
        ];

        fn known_mask() -> u16 {
            KNOWN
                .iter()
                .fold(0u16, |acc, (scope, _)| acc | scope.bits())
        }

        proptest! {
            #[test]
            fn governance_names_matches_canonical_order_and_popcount(bits in any::<u16>()) {
                let effective = bits & known_mask();
                let rendered = governance_names(bits);
                if effective == 0 {
                    prop_assert!(rendered.is_empty());
                } else {
                    let parts: Vec<&str> = rendered.split('+').collect();
                    prop_assert_eq!(parts.len(), effective.count_ones() as usize);
                    let expected: Vec<&str> = KNOWN
                        .iter()
                        .filter(|(scope, _)| effective & scope.bits() != 0)
                        .map(|(_, name)| *name)
                        .collect();
                    prop_assert_eq!(parts, expected);
                }
            }

            #[test]
            fn governance_names_union_and_difference_monotonicity(a in any::<u16>(), b in any::<u16>()) {
                let union_str = governance_names(a | b);
                let union_parts: Vec<&str> = if union_str.is_empty() {
                    Vec::new()
                } else {
                    union_str.split('+').collect()
                };
                for single in [governance_names(a), governance_names(b)] {
                    if !single.is_empty() {
                        for tok in single.split('+') {
                            prop_assert!(union_parts.contains(&tok));
                        }
                    }
                }

                let diff_str = governance_names(a & !b);
                let b_str = governance_names(b);
                if !diff_str.is_empty() && !b_str.is_empty() {
                    let b_parts: Vec<&str> = b_str.split('+').collect();
                    for tok in diff_str.split('+') {
                        prop_assert!(!b_parts.contains(&tok));
                    }
                }
            }

            #[test]
            fn moderation_refusal_keeps_exact_wording_for_any_held_scopes(
                held_bits in any::<u16>(),
                what in "[a-z ]{1,40}",
            ) {
                let mask = GovernanceScopes::all_recognized().bits();
                let held = GovernanceScopes::from_bits(held_bits & mask)
                    .ok_or_else(|| TestCaseError::fail("masked held bits must be recognized"))?;
                let msg = governance_refusal(held, GovernanceScopes::MODERATION, &what);
                prop_assert_eq!(msg, format!("only an admin or a moderator {what}"));
            }

            #[test]
            fn non_moderation_refusal_names_exact_missing_actions(
                held_bits in any::<u16>(),
                action_bits in any::<u16>(),
                what in "[a-z ]{1,40}",
            ) {
                let mask = known_mask();
                let held = GovernanceScopes::from_bits(held_bits & mask)
                    .ok_or_else(|| TestCaseError::fail("masked held bits must be recognized"))?;
                let action = GovernanceScopes::from_bits(action_bits & mask)
                    .ok_or_else(|| TestCaseError::fail("masked action bits must be recognized"))?;
                prop_assume!(action != GovernanceScopes::MODERATION);

                let missing_bits = action.bits() & !held.bits();
                prop_assume!(missing_bits != 0);

                let expected_missing = governance_names(missing_bits);
                let msg = governance_refusal(held, action, &what);
                prop_assert_eq!(
                    msg,
                    format!("only a holder of the {expected_missing} governance action {what}")
                );

                let held_names = governance_names(held.bits());
                if !held_names.is_empty() {
                    let missing_tokens: Vec<&str> = expected_missing.split('+').collect();
                    for held_tok in held_names.split('+') {
                        prop_assert!(!missing_tokens.contains(&held_tok));
                    }
                }
            }
        }
    }
}

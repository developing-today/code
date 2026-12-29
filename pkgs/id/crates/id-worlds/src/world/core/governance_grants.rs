//! Explicit, immutable participant governance assignments (#18842).

use super::*;
use id_caps::governance::GovernanceScopes;

#[derive(Clone, Copy, Debug)]
pub(crate) struct GovernanceGrant {
    scopes: GovernanceScopes,
    delegated_by: Option<u64>,
}

impl WorldCore {
    /// Structural admission shared by live preparation and replay. Replay
    /// deliberately admits revoked/expired records: checkpoints preserve those
    /// facts too; usability is checked at presentation, never inferred here.
    pub(crate) fn validate_governance_assignment(
        &self,
        participant_id: u64,
        scopes: GovernanceScopes,
        delegated_by: Option<u64>,
    ) -> Result<()> {
        ensure!(
            GovernanceScopes::from_bits(scopes.bits()).is_some(),
            "unknown governance scope bits"
        );
        ensure!(
            self.capabilities.contains_key(&participant_id),
            "unknown governance participant"
        );
        ensure!(
            !self.governance_grants.contains_key(&participant_id),
            "governance grant already assigned"
        );
        if let Some(parent) = delegated_by {
            ensure!(
                parent != participant_id,
                "governance grant cannot delegate to itself"
            );
            let grant = self
                .governance_grants
                .get(&parent)
                .context("missing governance delegator")?;
            ensure!(
                grant.scopes.attenuate(scopes).is_some(),
                "governance delegation must attenuate with DELEGATE"
            );
        }
        Ok(())
    }

    pub(crate) fn apply_governance_assignment(
        &mut self,
        participant_id: u64,
        scopes: GovernanceScopes,
        delegated_by: Option<u64>,
    ) {
        self.governance_grants.insert(
            participant_id,
            GovernanceGrant {
                scopes,
                delegated_by,
            },
        );
    }

    /// Authentication reuses the participant bearer validator, including the
    /// ordinary capability ancestry, expiry, revocation and world-local digest.
    pub(crate) fn authorize_governance(
        &self,
        token: &JoinCapability,
        required: GovernanceScopes,
    ) -> Result<u64> {
        ensure!(
            GovernanceScopes::from_bits(required.bits()).is_some(),
            "unknown governance scope bits"
        );
        let participant_id = self.authorize(token, WorldScopes::EMPTY)?;
        ensure!(
            self.effective_governance_scopes(participant_id)?
                .contains(required),
            "insufficient governance capability"
        );
        Ok(participant_id)
    }

    pub(crate) fn effective_governance_scopes(
        &self,
        participant_id: u64,
    ) -> Result<GovernanceScopes> {
        let mut cursor = Some(participant_id);
        let mut effective = GovernanceScopes::all_recognized();
        let mut remaining = self.governance_grants.len();
        while let Some(id) = cursor {
            // Each ancestor is independently bound to a still-valid ordinary
            // participant capability tree, even across different such trees.
            let mut participant = Some(id);
            let mut cap_remaining = self.capabilities.len();
            while let Some(id) = participant {
                ensure!(cap_remaining > 0, "cyclic governance capability ancestry");
                cap_remaining -= 1;
                let record = self
                    .capabilities
                    .get(&id)
                    .context("unknown governance capability")?;
                ensure!(!record.revoked, "revoked governance capability");
                participant = record.parent;
            }
            self.ensure_not_expired(id)?;
            let Some(grant) = self.governance_grants.get(&id) else {
                return Ok(GovernanceScopes::EMPTY);
            };
            ensure!(remaining > 0, "cyclic governance grant ancestry");
            remaining -= 1;
            effective = effective.intersect(grant.scopes);
            cursor = grant.delegated_by;
        }
        Ok(effective)
    }

    /// Parents precede children even when a newer participant delegated to an
    /// older one. Assignments are immutable and admission forbids cycles.
    pub(crate) fn governance_grant_entries(&self) -> Vec<JournalEntry> {
        let mut grants: Vec<_> = self.governance_grants.iter().collect();
        let max_depth = self.governance_grants.len();
        grants.sort_by_key(|(id, _)| {
            let mut depth = 0;
            let mut cursor = Some(**id);
            while depth < max_depth {
                let Some(grant) = cursor.and_then(|id| self.governance_grants.get(&id)) else {
                    break;
                };
                depth += 1;
                cursor = grant.delegated_by;
            }
            (depth, **id)
        });
        grants
            .into_iter()
            .map(|(&participant_id, grant)| JournalEntry::GovernanceGranted {
                participant_id,
                scopes: grant.scopes,
                delegated_by: grant.delegated_by,
            })
            .collect()
    }
}

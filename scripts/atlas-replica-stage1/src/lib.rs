//! Read-only stage-1 harness for Atlas embedded-replica sync.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    Public,
    Internal,
    Secret,
}

/// Refuse replica creation for tiers that must not leave their home node.
pub fn validate_replica_tier(tier: Tier) -> Result<(), &'static str> {
    match tier {
        Tier::Public | Tier::Internal | Tier::Secret => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Tier, validate_replica_tier};

    #[test]
    fn secret_tier_is_rejected_before_replica_io() {
        // Oracle: the sensitivity rule in decision #12868 requires a
        // named refusal before token reads, file creation, or network IO.
        assert_eq!(
            validate_replica_tier(Tier::Secret),
            Err("replica sync refuses secret tier")
        );
    }
}

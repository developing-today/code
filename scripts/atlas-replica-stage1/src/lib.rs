//! Read-only stage-1 harness for Atlas embedded-replica sync.

use std::path::Path;

use clap::ValueEnum;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum Tier {
    Public,
    Internal,
    Secret,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Tier::Public => "public",
            Tier::Internal => "internal",
            Tier::Secret => "secret",
        }
    }

    pub fn scan_database_prefix(self) -> Option<&'static str> {
        match self {
            Tier::Public => Some("atlas-core-public-"),
            Tier::Internal => Some("atlas-core-internal-"),
            Tier::Secret => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReplicaOptions {
    pub tier: Tier,
    pub database: String,
    pub remote_url: String,
    pub token_file: std::path::PathBuf,
    pub local_path: std::path::PathBuf,
    pub resume: bool,
}

/// Refuse replica creation for tiers that must not leave their home node.
pub fn validate_replica_options(options: &ReplicaOptions) -> Result<(), &'static str> {
    let prefix = options
        .tier
        .scan_database_prefix()
        .ok_or("replica sync refuses secret tier")?;

    if !options.database.starts_with(prefix) || options.database.ends_with("-content") {
        return Err("database name does not identify a scan shard in the requested tier");
    }

    let url = options.remote_url.trim();
    let host_prefix = format!("turso://{}-", options.database);
    let https_prefix = format!("https://{}-", options.database);
    if !(url.starts_with(&host_prefix) || url.starts_with(&https_prefix)) {
        return Err("remote URL does not match the requested scan database");
    }

    if !options.local_path.is_absolute() {
        return Err("local path must be absolute");
    }
    if options.resume {
        if !options.local_path.is_file() {
            return Err("resume requires an existing replica file");
        }
    } else if options.local_path.exists() {
        return Err("local path already exists; pass --resume to use a sync-owned replica");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{ReplicaOptions, Tier, validate_replica_options};

    #[test]
    fn secret_tier_is_rejected_before_replica_io() {
        // Oracle: decision #12868 requires the named secret-tier refusal
        // before token access, file creation, or network IO. Invalid later
        // fields must not mask that refusal.
        let options = ReplicaOptions {
            tier: Tier::Secret,
            database: "atlas-core-secret-main-01".to_string(),
            remote_url: "not-a-url".to_string(),
            token_file: PathBuf::from("/no-such-token-file"),
            local_path: PathBuf::from("relative.db"),
            resume: false,
        };
        assert_eq!(
            validate_replica_options(&options),
            Err("replica sync refuses secret tier")
        );
    }

    #[test]
    fn tier_and_host_must_name_the_same_scan_database() {
        // Oracle: a replica must not silently cross the physical tier or
        // sync a content store through the scan-shard interface.
        let options = ReplicaOptions {
            tier: Tier::Internal,
            database: "atlas-core-internal-misc-01".to_string(),
            remote_url: "turso://atlas-core-public-misc-01-owner.aws-us-east-1.turso.io"
                .to_string(),
            token_file: PathBuf::from("/no-such-token-file"),
            local_path: PathBuf::from("/tmp/atlas-replica-test.db"),
            resume: false,
        };
        assert_eq!(
            validate_replica_options(&options),
            Err("remote URL does not match the requested scan database")
        );
    }
}

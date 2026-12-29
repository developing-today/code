//! `id setup` argument definitions: create a native ID through the
//! setup ceremony (#5884, #20411).

use std::path::PathBuf;

use clap::Args;
use id_core::setup_statement::CustodyVariant;

/// Default native ID key file. Kept apart from the node keys
/// (`.iroh-key`, `.iroh-key-client`): node bootstrap keeps its own lazy
/// path, and this ceremony never generates over an existing file.
pub const NATIVE_KEY_FILE: &str = ".id-native-key";

/// Default directory the public genesis record is published to.
pub const GENESIS_DIR: &str = ".id-genesis";

/// Arguments for `id setup`.
#[derive(Args, Debug)]
pub struct SetupArgs {
    /// Custody variant this ID starts in: `b` (device-local key),
    /// `c` (recovery codes as the fallback) or `d-ready` (pseudo-logins
    /// are delegated after genesis). Variant `a`, service custody, is
    /// entered only through a service's own enrolment, never here.
    #[arg(long, value_name = "VARIANT", value_parser = parse_local_variant)]
    pub variant: Option<CustodyVariant>,
    /// The native ID key file: 32 secret bytes, owner-only (mode 0600).
    #[arg(long, value_name = "PATH", default_value = NATIVE_KEY_FILE)]
    pub key_file: PathBuf,
    /// Directory the public genesis record is written to.
    #[arg(long, value_name = "DIR", default_value = GENESIS_DIR)]
    pub journal: PathBuf,
    /// Finish an incomplete setup with the key it already holds.
    #[arg(long, conflicts_with = "abort")]
    pub resume: bool,
    /// Abandon an incomplete setup: delete its unpublished key file.
    #[arg(long)]
    pub abort: bool,
}

/// Parse `--variant`, refusing service custody: a local setup that
/// recorded `a` would claim a custody the service never accepted.
pub fn parse_local_variant(text: &str) -> Result<CustodyVariant, String> {
    match CustodyVariant::parse(text) {
        Ok(CustodyVariant::A) => Err(
            "variant a (service custody) starts only through a service's enrolment; use b, c or d-ready"
                .to_owned(),
        ),
        Ok(variant) => Ok(variant),
        Err(_) => Err(format!(
            "unknown custody variant `{text}`: use b, c or d-ready"
        )),
    }
}

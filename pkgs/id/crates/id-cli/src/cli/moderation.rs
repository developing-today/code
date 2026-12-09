//! `id moderation` subcommand definitions: sign, inspect and resolve
//! `id.label/1` moderation labels (#21550).

use std::path::PathBuf;

use clap::Subcommand;

/// Subcommands for `id moderation`. Labels are advisory: nothing here hides
/// or deletes anything, and nothing is published or sent to peers.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum ModerationCommand {
    /// Sign one label as a labeler and write its envelope to a file.
    ///
    /// # Examples
    ///
    /// ```bash
    /// id moderation sign --key labeler.key --target id://world/post/1 --value spam --out spam.label
    /// ```
    Sign {
        /// The labeler's raw 32-byte signing key file. It must already exist.
        #[arg(long, value_name = "PATH")]
        key: PathBuf,
        /// The labelled object, world or account, as an `id://` URI.
        #[arg(long, value_name = "URI")]
        target: String,
        /// The label value, such as `spam` or `!hide`.
        #[arg(long, value_name = "VALUE")]
        value: String,
        /// Pin the label to one version of the target: its 32-byte content
        /// hash as 64 hex characters.
        #[arg(long, value_name = "HEX")]
        hash: Option<String>,
        /// Retract this labeler's earlier label with the same target and value.
        #[arg(long)]
        retract: bool,
        /// An optional reason category, such as `harassment`.
        #[arg(long, value_name = "CATEGORY")]
        reason: Option<String>,
        /// Creation time, UTC Unix seconds. Defaults to now.
        #[arg(long, value_name = "SECS")]
        created: Option<u64>,
        /// Expiry time, UTC Unix seconds. Without it the label does not expire.
        #[arg(long, value_name = "SECS")]
        expires: Option<u64>,
        /// Where to write the signed envelope. An existing file is not replaced.
        #[arg(long, value_name = "PATH")]
        out: PathBuf,
    },
    /// Verify one label envelope file and print its fields.
    Inspect {
        /// The label envelope file to read.
        file: PathBuf,
    },
    /// Resolve the action one user's subscriptions give an object, from
    /// label envelope files, and say which labels decided it.
    ///
    /// The subscriptions file is JSON: `{"clock_skew_secs": 300,
    /// "labelers": {"<64 hex>": {"spam": "hide", "nsfw": "blur"}}}`, where
    /// each action is one of allow, warn, collapse, blur or hide.
    Resolve {
        /// The subscriptions JSON file.
        #[arg(long, value_name = "PATH")]
        subscriptions: PathBuf,
        /// The object to resolve, as an `id://` URI.
        #[arg(long, value_name = "URI")]
        target: String,
        /// The content hash of the version you hold, as 64 hex characters.
        /// Without it, labels pinned to a version are skipped.
        #[arg(long, value_name = "HEX")]
        hash: Option<String>,
        /// The time to resolve at, UTC Unix seconds. Defaults to now.
        #[arg(long, value_name = "SECS")]
        now: Option<u64>,
        /// Label envelope files. A file that does not verify is reported
        /// and left out.
        #[arg(required = true, value_name = "LABEL")]
        labels: Vec<PathBuf>,
    },
}

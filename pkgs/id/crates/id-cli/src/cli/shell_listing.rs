//! `id shell-listing`: publish and inspect signed shell listings
//! (#20320, the `id-shell-listing` profile).

use std::path::PathBuf;

use clap::{Args, Subcommand};

/// Arguments for `id shell-listing`.
#[derive(Args, Debug)]
pub struct ShellListingArgs {
    /// What to do.
    #[command(subcommand)]
    pub command: ShellListingCommand,
}

/// Subcommands for `id shell-listing`.
#[derive(Subcommand, Debug)]
pub enum ShellListingCommand {
    /// Sign a listing document into a program bundle with the
    /// `id-shell-listing-v1` category. The listing is checked against the
    /// profile first, so a listing that breaks it is never signed. Local
    /// only: nothing is sent to a registry unless `--gallery` names a
    /// gallery directory on this machine.
    Publish {
        /// The listing document (`shell-listing.v1.schema.json`).
        listing: PathBuf,
        /// File holding the publisher's signing key (created on first
        /// use). Its public half is the listing's publisher.
        #[arg(long)]
        key_file: String,
        /// The listing's own version on its (publisher, name) line. A
        /// later version supersedes an earlier one.
        #[arg(long)]
        version: u64,
        /// Write the signed bundle here.
        #[arg(long)]
        out: PathBuf,
        /// Also publish the bundle into this gallery directory (the one
        /// `id serve --gallery-dir` serves).
        #[arg(long)]
        gallery: Option<PathBuf>,
    },
    /// Verify a listing bundle and say what a reader may show for it:
    /// the publisher's standing, the contract pin against this binary's
    /// contract, the cited reports, and whether a gallery lists it now.
    /// It reads files only, and changes nothing.
    Inspect {
        /// The signed listing bundle.
        bundle: PathBuf,
        /// A publisher key (64 hex characters) this reader trusts
        /// (repeatable). With none, every publisher is unknown.
        #[arg(long = "trust-key", value_name = "HEX")]
        trust_keys: Vec<String>,
        /// A conformance report the reader fetched (repeatable). The
        /// listing cites reports by digest, so only matching files count.
        #[arg(long = "report", value_name = "FILE")]
        reports: Vec<PathBuf>,
        /// A gallery directory to observe now: whether it lists the
        /// bundle is the freshness the reader shows.
        #[arg(long)]
        gallery: Option<PathBuf>,
        /// The oldest observation still shown as current, such as 1h.
        #[arg(long, default_value = "1h", value_parser = crate::helpers::parse_duration_secs)]
        max_age: u64,
        /// Print one JSON object instead of text lines.
        #[arg(long)]
        json: bool,
    },
}

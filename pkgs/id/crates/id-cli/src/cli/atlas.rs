//! `id atlas` subcommand definitions: search Atlas — the fleet's
//! cross-database search surface — through its hosted Worker
//! (#31062).
//!
//! The verb is an operator client of the atlas-search Worker: it
//! states no Launchpad user, so the answer is the unscoped
//! operator one the Worker pins for gate-token callers. The
//! Launchpad per-user ceiling is a different surface (the
//! pm-search door's `launchpad:search` route) and is never
//! reachable from here: this target carries no user field at all.

use clap::{Args, Subcommand};

use crate::cli::hosted::parse_hosted_url;

/// The production atlas-search Worker origin.
pub const DEFAULT_ATLAS_URL: &str = "https://atlas-search.developing-today.workers.dev";

/// Which Atlas surface to talk to, and the gate token that admits
/// the caller.
#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct AtlasTarget {
    /// The atlas-search Worker origin, for example
    /// `https://atlas-search.developing-today.workers.dev`.
    /// `http://` is accepted only for a local development instance
    /// on localhost or 127.0.0.1.
    #[arg(
        long,
        env = "ID_ATLAS_URL",
        default_value = DEFAULT_ATLAS_URL,
        value_parser = parse_hosted_url
    )]
    pub url: String,
    /// The Worker gate token (vault name
    /// `atlas.search-worker-gate-token`). It travels as a bearer
    /// header, so pass it through the environment rather than a
    /// shell history line where possible.
    #[arg(long, env = "ID_ATLAS_TOKEN")]
    pub token: Option<String>,
}

/// The actions of `id atlas`.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum AtlasCommand {
    /// Search every Atlas corpus at once and print the results
    /// grouped by the session each chunk came from.
    Search {
        /// The Atlas surface.
        #[command(flatten)]
        target: AtlasTarget,
        /// How many results to ask for (the Worker may serve
        /// fewer).
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
        /// Skip every cache read; the fresh answer still refreshes
        /// the cached entry.
        #[arg(long)]
        no_cache: bool,
        /// Serve only a fresh answer; a cache entry that cannot
        /// prove its freshness does not serve.
        #[arg(long)]
        realtime: bool,
        /// The search words. Multiple words are joined with spaces.
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
    },
}

impl AtlasCommand {
    /// The Atlas surface this action talks to.
    #[must_use]
    pub const fn target(&self) -> &AtlasTarget {
        match self {
            Self::Search { target, .. } => target,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::cli::{Command, try_parse_on_big_stack};

    #[test]
    fn test_search_parses_with_defaults() {
        // Oracle: the verb's own clap definition — `id atlas search
        // hello world` joins the words, defaults the URL to the
        // production Worker, and asks for 10 results unscoped.
        let cli = try_parse_on_big_stack(["id", "atlas", "search", "hello", "world"]).unwrap();
        let command = cli.command;
        let expected_search = matches!(
            &command,
            Some(Command::Atlas {
                json: false,
                command: AtlasCommand::Search {
                    limit: 10,
                    no_cache: false,
                    realtime: false,
                    ..
                },
            })
        );
        assert!(expected_search, "expected an atlas search command");
        let Some(Command::Atlas {
            command: AtlasCommand::Search { target, query, .. },
            ..
        }) = command
        else {
            return;
        };
        assert_eq!(target.url, DEFAULT_ATLAS_URL);
        assert_eq!(target.token, None);
        assert_eq!(query, vec!["hello".to_string(), "world".to_string()]);
    }

    #[test]
    fn test_search_rejects_remote_http_url() {
        // Oracle: parse_hosted_url's rule, shared with `id hosted`
        // — a bearer token never travels in the clear to a remote
        // host.
        let parsed = try_parse_on_big_stack([
            "id",
            "atlas",
            "search",
            "--url",
            "http://example.com",
            "hello",
        ]);
        assert!(parsed.is_err());
    }
}

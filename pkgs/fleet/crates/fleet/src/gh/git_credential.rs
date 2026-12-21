//! `fleet git-credential` — the git credential helper (code#16577),
//! split out of `gh.rs` for the production-line guard (#16255 slice 14).
//! The parent module re-exports `run_git_credential` (the `main.rs`
//! entry point) and the items its test module drives.

use super::{
    CacheFlags, EXIT_OK, EXIT_UNRESOLVED, FleetTokenProvider, GITHUB_API, TokenProvider,
    TokenSource, api_call, cache_addrs, distinct_errors, rotation_sources, split_cache_flags,
    usage_error,
};
use fleet_config::Config;
use std::io::Write;

// ---------------------------------------------------------------------------
// `fleet git-credential` — the git credential helper (code#16577).
// ---------------------------------------------------------------------------

const GIT_CREDENTIAL_USAGE: &str = "\
Usage: fleet git-credential [--cache-addr <addr>...] [--no-cache] <get|store|erase>

Git credential helper over the fleet gh token rotation: `get` answers
git's credential query for github.com with the first rotation
credential that can see the target repo, skipping any that provably
cannot. `store` and `erase` are no-ops — fleet keeps no credential
store; every `get` resolves fresh from the rotation.

Configure it in git (the canonical seat gitconfig does this):

  [credential \"https://github.com\"]
      helper = !fleet git-credential
      useHttpPath = true

`useHttpPath` is what lets git tell the helper which repo a query is
for; without it the helper cannot check visibility and offers the
first resolvable credential, as `gh auth git-credential` does.";

/// One parsed git credential query (the `get` input): `key=value`
/// lines ended by a blank line or EOF. Only the fields the helper
/// acts on are kept; the answer echoes protocol and host back.
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct CredQuery {
    protocol: Option<String>,
    host: Option<String>,
    path: Option<String>,
}

/// Parse a credential query. A `url` attribute stands in for the
/// components when they are absent (git sends one form or the
/// other). Unknown attributes are ignored, per the protocol.
pub(crate) fn parse_cred_query(bytes: &[u8]) -> CredQuery {
    let text = String::from_utf8_lossy(bytes);
    let mut query = CredQuery::default();
    let mut url: Option<String> = None;
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            break;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "protocol" => query.protocol = Some(value.to_string()),
            "host" => query.host = Some(value.to_string()),
            "path" => query.path = Some(value.to_string()),
            "url" => url = Some(value.to_string()),
            _ => {}
        }
    }
    if (query.host.is_none() || query.path.is_none())
        && let Some(url) = &url
        && let Some((scheme, rest)) = url.split_once("://")
    {
        let (host, path) = match rest.split_once('/') {
            Some((host, path)) => (host, Some(path.to_string())),
            None => (rest, None),
        };
        // A userinfo part is not the host.
        let host = host.rsplit('@').next().unwrap_or(host);
        if query.protocol.is_none() {
            query.protocol = Some(scheme.to_string());
        }
        if query.host.is_none() {
            query.host = Some(host.to_string());
        }
        if query.path.is_none() {
            query.path = path;
        }
    }
    query
}

impl CredQuery {
    /// Fleet credentials exist only for github.com over HTTPS.
    pub(crate) fn is_github(&self) -> bool {
        self.protocol
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("https"))
            && self
                .host
                .as_deref()
                .is_some_and(|h| h.eq_ignore_ascii_case("github.com"))
    }
}

/// The (owner, repo) a query targets, from its path — the first
/// two path segments, a trailing `.git` on the repo dropped. Both
/// segments must be plain GitHub names; anything else is not a
/// repo this helper can check, and the query is treated as
/// repo-less (first resolvable credential wins).
pub(crate) fn cred_repo(query: &CredQuery) -> Option<(String, String)> {
    let path = query.path.as_deref()?;
    let mut segments = path
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty());
    let owner = segments.next()?;
    let repo = segments.next()?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let plain = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !plain(owner) || !plain(repo) {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

/// Whether one token can see one repo. `Unknown` is every outcome
/// that proves nothing either way — the check must never skip a
/// credential on a guess (code#16577).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RepoVisibility {
    Visible,
    NotVisible,
    Unknown,
}

/// The repo-visibility seam, so tests drive the selection with
/// fakes and no network.
pub(crate) trait RepoVisibilityCheck {
    fn visibility(&mut self, token: &str, owner: &str, repo: &str) -> RepoVisibility;
}

/// The live check: `GET /repos/{owner}/{repo}` under the candidate
/// token. GitHub answers 404 both for a missing repo and for one
/// the token cannot see — either way the credential is useless for
/// this target, which is exactly the skip condition. 200 proves
/// sight; anything else (rate limit, 5xx, transport) proves
/// nothing.
pub(crate) struct HttpRepoVisibility {
    agent: ureq::Agent,
}

impl HttpRepoVisibility {
    fn new() -> Self {
        // Same agent shape as the minter's: platform root store,
        // so a TLS-intercepting egress proxy does not fail the
        // check into `Unknown` on every call.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .timeout_connect(Some(std::time::Duration::from_secs(10)))
            .http_status_as_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        HttpRepoVisibility { agent }
    }
}

impl RepoVisibilityCheck for HttpRepoVisibility {
    fn visibility(&mut self, token: &str, owner: &str, repo: &str) -> RepoVisibility {
        let url = format!("{GITHUB_API}/repos/{owner}/{repo}");
        match api_call(&self.agent, "GET", &url, token, None) {
            Ok((200, _)) => RepoVisibility::Visible,
            Ok((404, _)) => RepoVisibility::NotVisible,
            _ => RepoVisibility::Unknown,
        }
    }
}

/// The outcome of walking the rotation for one credential query.
pub(crate) enum CredSelection {
    /// A candidate offered on positive or inconclusive evidence —
    /// the normal answer.
    Chosen { label: String, token: String },
    /// Every resolvable candidate provably cannot see the repo;
    /// the first of them is offered anyway (see the module
    /// header), so git reports the refusal itself.
    Fallback { label: String, token: String },
    /// No source resolved at all; the errors are value-free.
    Unresolved { errors: Vec<String> },
}

/// Walk the rotation for one `get` query. Oracle: code#16577 —
/// a credential that cannot see the target repo is never the one
/// offered while a later candidate can see it.
pub(crate) fn select_credential<P: TokenProvider, V: RepoVisibilityCheck>(
    provider: &mut P,
    visibility: &mut V,
    sources: &[TokenSource],
    target: Option<&(String, String)>,
    trace: bool,
) -> CredSelection {
    let mut errors: Vec<String> = Vec::new();
    let mut first_resolved: Option<(String, String)> = None;
    for source in sources {
        let token = match provider.token_for(source) {
            Ok(t) => t,
            Err(e) => {
                if trace {
                    eprintln!("fleet git-credential: skipping {} ({e})", source.label());
                }
                errors.push(e);
                continue;
            }
        };
        if first_resolved.is_none() {
            first_resolved = Some((source.label(), token.clone()));
        }
        let Some((owner, repo)) = target else {
            // The query names no repo: nothing can be checked, so
            // the first resolvable credential is the answer — the
            // pre-helper behavior, kept for path-less queries.
            return CredSelection::Chosen {
                label: source.label(),
                token,
            };
        };
        match visibility.visibility(&token, owner, repo) {
            RepoVisibility::Visible | RepoVisibility::Unknown => {
                return CredSelection::Chosen {
                    label: source.label(),
                    token,
                };
            }
            RepoVisibility::NotVisible => {
                if trace {
                    eprintln!(
                        "fleet git-credential: skipping {} (cannot see {owner}/{repo})",
                        source.label()
                    );
                }
            }
        }
    }
    match first_resolved {
        Some((label, token)) => CredSelection::Fallback { label, token },
        None => CredSelection::Unresolved { errors },
    }
}

/// The credential answer for one chosen token: the token travels
/// as the password under the `x-access-token` username — the shape
/// GitHub accepts for OAuth and installation tokens alike, and the
/// one upstream gh's helper uses for environment tokens.
pub(crate) fn cred_answer(query: &CredQuery, token: &str) -> String {
    format!(
        "protocol={}\nhost={}\nusername=x-access-token\npassword={token}\n\n",
        query.protocol.as_deref().unwrap_or("https"),
        query.host.as_deref().unwrap_or("github.com"),
    )
}

/// `fleet git-credential`: the git credential helper over the gh
/// rotation (code#16577). Git invokes it as
/// `fleet git-credential <get|store|erase>` with the query on
/// stdin; seats configure it as the credential helper for
/// github.com in place of `gh auth git-credential`.
pub fn run_git_credential(config: &Config, args: &[String]) -> i32 {
    let flags = match split_cache_flags(args) {
        Ok(f) => f,
        Err(e) => return usage_error(&e),
    };
    let rest = &flags.rest;
    match rest.first().map(|s| s.as_str()) {
        Some("--help" | "-h") if rest.len() == 1 => {
            println!("{GIT_CREDENTIAL_USAGE}");
            EXIT_OK
        }
        // Stateless: fleet stores no credentials of its own, so
        // there is nothing to store and nothing to erase. The
        // query on stdin is drained so git never writes into a
        // closed pipe; exit 0 tells git the operation is handled.
        Some("store" | "erase") if rest.len() == 1 => {
            use std::io::Read;
            let mut sink = Vec::new();
            let _ = std::io::stdin().lock().read_to_end(&mut sink);
            EXIT_OK
        }
        Some("get") if rest.len() == 1 => run_git_credential_get(config, &flags),
        _ => usage_error(
            "expected exactly one operation for 'fleet git-credential': get, store or erase",
        ),
    }
}

fn run_git_credential_get(config: &Config, flags: &CacheFlags) -> i32 {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Err(e) = std::io::stdin().lock().read_to_end(&mut buf) {
        eprintln!("fleet git-credential: reading the credential query failed: {e}");
        return EXIT_UNRESOLVED;
    }
    let query = parse_cred_query(&buf);
    if !query.is_github() {
        // Not a target fleet holds credentials for: answer with
        // nothing, so git asks the next helper (or prompts).
        return EXIT_OK;
    }
    let target = cred_repo(&query);
    let hint_args: Vec<String> = match &target {
        Some((owner, repo)) => vec!["--repo".to_string(), format!("{owner}/{repo}")],
        None => Vec::new(),
    };
    let trace = std::env::var("FLEET_GH_TRACE").is_ok_and(|v| v == "1");
    let tiers = match cache_addrs(config, flags) {
        Ok(tiers) => tiers,
        Err(e) => return usage_error(&e),
    };
    let mut provider = FleetTokenProvider::new(config, tiers);
    let sources = rotation_sources(config, &mut provider, &hint_args);
    let mut visibility = HttpRepoVisibility::new();
    let token = match select_credential(
        &mut provider,
        &mut visibility,
        &sources,
        target.as_ref(),
        trace,
    ) {
        CredSelection::Chosen { token, .. } => token,
        CredSelection::Fallback { label, token } => {
            if trace {
                eprintln!(
                    "fleet git-credential: no candidate can see the target repo; \
                     offering {label} (first resolvable)"
                );
            }
            token
        }
        CredSelection::Unresolved { errors } => {
            for e in distinct_errors(&errors) {
                eprintln!("fleet git-credential: {e}");
            }
            eprintln!("fleet git-credential: no token source could be resolved");
            return EXIT_UNRESOLVED;
        }
    };
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(cred_answer(&query, &token).as_bytes());
    let _ = out.flush();
    EXIT_OK
}

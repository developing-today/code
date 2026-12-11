//! Local Atlas Notes authority process backed by ID sessions and grants.
//!
//! Command line: `id-atlas-notes-access --state PATH`; reads one strict JSON
//! request per line on stdin and writes one JSON response per line.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery_search::{ReaderScope, SourceRevision};
use id_directory::directory_auth::{DirectoryAuth, Principal};
use id_grants::{
    AccessRequest, Decision, Duration, Grant, GrantId, GrantSet, Operation, Requester, Scope,
    Subject,
};
use serde::Deserialize;
use serde_json::{Value, json};

const OWNER: &str = "atlas-notes-reader-a";
const RECIPIENT: &str = "atlas-notes-reader-b";
const GRANT_ID_PREFIX: &str = "atlas-notes-reader-a-note-a-r2-to-reader-b";

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Session { account: String },
    Scope { token: String },
    Publish { token: String },
    Grant { token: String },
    Revoke { token: String },
}

fn now() -> anyhow::Result<u64> {
    Ok(u64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
    )?)
}

fn revisions() -> [SourceRevision; 2] {
    [
        SourceRevision {
            source_id: "note-a".to_owned(),
            revision_id: "r2".to_owned(),
        },
        SourceRevision {
            source_id: "note-b".to_owned(),
            revision_id: "r1".to_owned(),
        },
    ]
}

fn scope(
    auth: &mut DirectoryAuth,
    grants: &GrantSet,
    token: &str,
    at: u64,
) -> anyhow::Result<Value> {
    let Some(Principal::Account(identity)) = auth.principal(token, at) else {
        anyhow::bail!("session is invalid or expired");
    };

    let allowed_revisions: BTreeSet<_> = revisions()
        .into_iter()
        .filter(|revision| {
            let object = format!("{}@{}", revision.source_id, revision.revision_id);
            if identity == OWNER {
                return revision.source_id == "note-a" || revision.source_id == "note-b";
            }
            let requester = Requester {
                identity: identity.clone(),
                groups: BTreeSet::new(),
            };
            matches!(
                grants.authorize_rooted_in(
                    &AccessRequest {
                        requester: Some(&requester),
                        object: &object,
                        collection: None,
                        operation: Operation::Read,
                        now: at,
                    },
                    OWNER,
                ),
                Decision::Allow(_)
            )
        })
        .collect();
    let policy_epoch = u64::try_from(
        grants
            .grants()
            .filter(|grant| grants.is_live(&grant.id, at))
            .count(),
    )?;
    let allowed_edges = if identity == OWNER {
        BTreeSet::from(["a-to-b".to_owned()])
    } else {
        BTreeSet::new()
    };
    Ok(json!({
        "reader_id": identity.clone(),
        "scope": ReaderScope { reader_id: identity, policy_epoch, allowed_revisions, allowed_edges }
    }))
}

fn sample_grant(id: String) -> Grant {
    Grant {
        id: GrantId(id),
        issuer: OWNER.to_owned(),
        subject: Subject::Identity(RECIPIENT.to_owned()),
        scopes: BTreeSet::from([Scope::Object("note-a@r2".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Default::default(),
        parent: None,
    }
}

fn require_owner(auth: &mut DirectoryAuth, token: &str, at: u64) -> anyhow::Result<()> {
    anyhow::ensure!(
        auth.principal(token, at) == Some(Principal::Account(OWNER.to_owned())),
        "only the current Reader A ID session can change grants"
    );
    Ok(())
}

fn persist_grants(path: &Path, grants: &GrantSet) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("grant state path has no file name"))?
        .to_string_lossy();
    let temporary = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let write = (|| -> anyhow::Result<()> {
        let mut file = options.open(&temporary)?;
        serde_json::to_writer(&mut file, &grants.to_snapshot())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if write.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write
}

fn load_grants(path: &Path) -> anyhow::Result<GrantSet> {
    match fs::read(path) {
        Ok(bytes) => {
            let snapshot: id_grants::GrantSetSnapshot = serde_json::from_slice(&bytes)?;
            Ok(GrantSet::from_snapshot(snapshot)?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(GrantSet::new()),
        Err(error) => Err(error.into()),
    }
}

fn next_grant_id(grants: &GrantSet) -> String {
    let mut suffix = 0_u64;
    loop {
        let candidate = if suffix == 0 {
            GRANT_ID_PREFIX.to_owned()
        } else {
            format!("{GRANT_ID_PREFIX}-{suffix}")
        };
        if grants.get(&GrantId(candidate.clone())).is_none() {
            return candidate;
        }
        suffix += 1;
    }
}

fn handle(
    auth: &mut DirectoryAuth,
    grants: &mut GrantSet,
    sessions: &mut HashMap<String, String>,
    state_path: &Path,
    request: Request,
) -> anyhow::Result<Value> {
    let at = now()?;
    match request {
        Request::Session { account } => {
            let principal = match account.as_str() {
                "reader-a" => OWNER,
                "reader-b" => RECIPIENT,
                _ => anyhow::bail!("unknown local demo account"),
            };
            let token = match sessions
                .get(&account)
                .filter(|token| auth.principal(token, at).is_some())
            {
                Some(token) => token.clone(),
                None => auth.open_session(Principal::Account(principal.to_owned()), at)?,
            };
            sessions.insert(account, token.clone());
            Ok(json!({"token": token}))
        }
        Request::Scope { token } => scope(auth, grants, &token, at),
        Request::Publish { token } => {
            require_owner(auth, &token, at)?;
            Ok(json!({"published": ["note-a@r2", "note-b@r1"]}))
        }
        Request::Grant { token } => {
            require_owner(auth, &token, at)?;
            let already_granted = grants.grants().any(|grant| {
                grant.issuer == OWNER
                    && grant.subject == Subject::Identity(RECIPIENT.to_owned())
                    && grant
                        .scopes
                        .contains(&Scope::Object("note-a@r2".to_owned()))
                    && grants.is_live(&grant.id, at)
            });
            if already_granted {
                return Ok(
                    json!({"granted": "note-a@r2", "recipient": "reader-b", "already_active": true}),
                );
            }
            let grant_id = next_grant_id(grants);
            let mut updated = grants.clone();
            updated.insert_root(sample_grant(grant_id))?;
            persist_grants(state_path, &updated)?;
            *grants = updated;
            Ok(json!({"granted": "note-a@r2", "recipient": "reader-b", "already_active": false}))
        }
        Request::Revoke { token } => {
            require_owner(auth, &token, at)?;
            let ids: Vec<_> = grants
                .grants()
                .filter(|grant| {
                    grant.issuer == OWNER
                        && grant.subject == Subject::Identity(RECIPIENT.to_owned())
                        && grant
                            .scopes
                            .contains(&Scope::Object("note-a@r2".to_owned()))
                        && grants.is_live(&grant.id, at)
                })
                .map(|grant| grant.id.clone())
                .collect();
            if !ids.is_empty() {
                let mut updated = grants.clone();
                for id in &ids {
                    updated.revoke(id);
                }
                persist_grants(state_path, &updated)?;
                *grants = updated;
            }
            Ok(json!({"revoked": !ids.is_empty(), "scope": "note-a@r2", "recipient": "reader-b"}))
        }
    }
}

fn state_path() -> anyhow::Result<PathBuf> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 || args[0] != "--state" || args[1].is_empty() {
        anyhow::bail!("usage: id-atlas-notes-access --state PATH");
    }
    Ok(PathBuf::from(&args[1]))
}

fn main() -> anyhow::Result<()> {
    let state_path = state_path()?;
    let mut auth = DirectoryAuth::default();
    let mut sessions = HashMap::new();
    let mut grants = load_grants(&state_path)?;

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let response = match line {
            Ok(line) => match serde_json::from_str::<Request>(&line)
                .map_err(anyhow::Error::from)
                .and_then(|request| {
                    handle(&mut auth, &mut grants, &mut sessions, &state_path, request)
                }) {
                Ok(value) => value,
                Err(error) => json!({"error": error.to_string()}),
            },
            Err(error) => json!({"error": error.to_string()}),
        };
        serde_json::to_writer(&mut stdout, &response)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}

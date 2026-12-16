//! Local Atlas Notes authority process backed by ID sessions and grants.
//!
//! Command line: `id-atlas-notes-access (--state PATH | --notebook PATH)`; reads one strict JSON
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
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const OWNER: &str = "atlas-notes-reader-a";
const RECIPIENT: &str = "atlas-notes-reader-b";
// The opt-in local notebook stores only the two current revisions. A
// replacement never inherits a grant, even when the text is identical.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Note {
    revision: u64,
    text: String,
}

type Notes = [Option<Note>; 2];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: String,
    grants: id_grants::GrantSetSnapshot,
    notes: Notes,
}

const FORMAT: &str = "id.atlas-notes.local.v1";
const SOURCES: [&str; 2] = ["note-a", "note-b"];

fn validate_text(text: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !text.trim().is_empty() && text.len() <= 1024 && !text.as_bytes().contains(&0),
        "expected 1 to 1024 bytes of note text"
    );
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Ready,
    Session {
        account: String,
    },
    Scope {
        token: String,
    },
    Publish {
        token: String,
    },
    Write {
        token: String,
        source: String,
        text: String,
    },
    Grant {
        token: String,
    },
    Revoke {
        token: String,
    },
}

fn now() -> anyhow::Result<u64> {
    Ok(u64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
    )?)
}

fn revisions(notes: Option<&Notes>) -> Vec<SourceRevision> {
    if let Some(notes) = notes {
        return SOURCES
            .iter()
            .zip(notes)
            .filter_map(|(id, slot)| {
                slot.as_ref().map(|note| SourceRevision {
                    source_id: (*id).to_owned(),
                    revision_id: format!("r{}", note.revision),
                })
            })
            .collect();
    }
    vec![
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
    notes: Option<&Notes>,
    token: &str,
    at: u64,
) -> anyhow::Result<Value> {
    let Some(Principal::Account(identity)) = auth.principal(token, at) else {
        anyhow::bail!("session is invalid or expired");
    };

    let allowed_revisions: BTreeSet<_> = revisions(notes)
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
    let allowed_edges = if identity == OWNER && notes.is_none() {
        BTreeSet::from(["a-to-b".to_owned()])
    } else {
        BTreeSet::new()
    };
    let mut documents = Vec::new();
    if let Some(notes) = notes {
        for (source, slot) in SOURCES.iter().zip(notes) {
            if let Some(note) = slot {
                let revision = SourceRevision {
                    source_id: (*source).to_owned(),
                    revision_id: format!("r{}", note.revision),
                };
                if allowed_revisions.contains(&revision) {
                    documents.push(json!({
                        "source": revision, "text": note.text, "current": true, "links": [],
                        "provenance_id": format!("pub-local-{source}-r{}", note.revision),
                    }));
                }
            }
        }
    }
    Ok(json!({
        "documents": documents,
        "reader_id": identity.clone(),
        "scope": ReaderScope { reader_id: identity, policy_epoch, allowed_revisions, allowed_edges }
    }))
}

fn grant_object(notes: Option<&Notes>) -> anyhow::Result<String> {
    match notes {
        None => Ok("note-a@r2".to_owned()),
        Some([Some(note), _]) => Ok(format!("note-a@r{}", note.revision)),
        _ => anyhow::bail!("publish note-a first"),
    }
}

fn live_grants(grants: &GrantSet, object: &str, at: u64) -> Vec<GrantId> {
    let scope = Scope::Object(object.to_owned());
    grants
        .grants()
        .filter(|grant| {
            grant.issuer == OWNER
                && grant.subject == Subject::Identity(RECIPIENT.to_owned())
                && grant.scopes.contains(&scope)
                && grants.is_live(&grant.id, at)
        })
        .map(|grant| grant.id.clone())
        .collect()
}

fn note_grant(id: String, object: &str) -> Grant {
    Grant {
        id: GrantId(id),
        issuer: OWNER.to_owned(),
        subject: Subject::Identity(RECIPIENT.to_owned()),
        scopes: BTreeSet::from([Scope::Object(object.to_owned())]),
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

fn persist(path: &Path, grants: &GrantSet, notes: Option<&Notes>) -> anyhow::Result<()> {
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
        if let Some(notes) = notes {
            let snapshot = Snapshot {
                format: FORMAT.to_owned(),
                grants: grants.to_snapshot(),
                notes: notes.clone(),
            };
            serde_json::to_writer(&mut file, &snapshot)?;
        } else {
            serde_json::to_writer(&mut file, &grants.to_snapshot())?;
        }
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

fn load(path: &Path, local: bool) -> anyhow::Result<(GrantSet, Option<Notes>)> {
    match fs::read(path) {
        Ok(bytes) if local => {
            let snapshot: Snapshot = serde_json::from_slice(&bytes)?;
            anyhow::ensure!(snapshot.format == FORMAT, "unexpected notebook format");
            for note in snapshot.notes.iter().flatten() {
                anyhow::ensure!(note.revision > 0, "invalid revision");
                validate_text(&note.text)?;
            }
            Ok((
                GrantSet::from_snapshot(snapshot.grants)?,
                Some(snapshot.notes),
            ))
        }
        Ok(bytes) => {
            let snapshot: id_grants::GrantSetSnapshot = serde_json::from_slice(&bytes)?;
            Ok((GrantSet::from_snapshot(snapshot)?, None))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok((GrantSet::new(), local.then_some([None, None])))
        }
        Err(error) => Err(error.into()),
    }
}

fn next_grant_id(grants: &GrantSet, object: &str) -> String {
    let prefix = format!(
        "atlas-notes-reader-a-{}-to-reader-b",
        object.replace('@', "-")
    );
    let mut suffix = 0_u64;
    loop {
        let candidate = if suffix == 0 {
            prefix.clone()
        } else {
            format!("{prefix}-{suffix}")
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
    notes: &mut Option<Notes>,
    sessions: &mut HashMap<String, String>,
    state_path: &Path,
    request: Request,
) -> anyhow::Result<Value> {
    let at = now()?;
    match request {
        Request::Ready => Ok(json!({"ready": true})),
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
        Request::Scope { token } => scope(auth, grants, notes.as_ref(), &token, at),
        Request::Write {
            token,
            source,
            text,
        } => {
            require_owner(auth, &token, at)?;
            validate_text(&text)?;
            let index = SOURCES
                .iter()
                .position(|id| *id == source)
                .ok_or_else(|| anyhow::anyhow!("unknown source"))?;
            let current = notes
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("authoring disabled"))?;
            let previous = current[index].as_ref().map_or(0, |note| note.revision);
            let revision = previous
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("revision limit"))?;
            let mut updated = current.clone();
            updated[index] = Some(Note { revision, text });
            let mut access = grants.clone();
            if index == 0 && previous != 0 {
                for id in live_grants(grants, &grant_object(Some(current))?, at) {
                    access.revoke(&id);
                }
            }
            persist(state_path, &access, Some(&updated))?;
            *notes = Some(updated);
            *grants = access;
            Ok(json!({"published": [format!("{source}@r{revision}")]}))
        }
        Request::Publish { token } => {
            anyhow::ensure!(notes.is_none(), "sample publishing disabled");
            require_owner(auth, &token, at)?;
            Ok(json!({"published": ["note-a@r2", "note-b@r1"]}))
        }
        Request::Grant { token } => {
            require_owner(auth, &token, at)?;
            let object = grant_object(notes.as_ref())?;
            let already_granted = !live_grants(grants, &object, at).is_empty();
            if already_granted {
                return Ok(
                    json!({"granted": object, "recipient": "reader-b", "already_active": true}),
                );
            }
            let grant_id = next_grant_id(grants, &object);
            let mut updated = grants.clone();
            updated.insert_root(note_grant(grant_id, &object))?;
            persist(state_path, &updated, notes.as_ref())?;
            *grants = updated;
            Ok(json!({"granted": object, "recipient": "reader-b", "already_active": false}))
        }
        Request::Revoke { token } => {
            require_owner(auth, &token, at)?;
            let object = grant_object(notes.as_ref())?;
            let ids = live_grants(grants, &object, at);
            if !ids.is_empty() {
                let mut updated = grants.clone();
                for id in &ids {
                    updated.revoke(id);
                }
                persist(state_path, &updated, notes.as_ref())?;
                *grants = updated;
            }
            Ok(json!({"revoked": !ids.is_empty(), "scope": object, "recipient": "reader-b"}))
        }
    }
}

fn state_path() -> anyhow::Result<(PathBuf, bool)> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 || (args[0] != "--state" && args[0] != "--notebook") || args[1].is_empty() {
        anyhow::bail!("usage: id-atlas-notes-access (--state PATH | --notebook PATH)");
    }
    Ok((PathBuf::from(&args[1]), args[0] == "--notebook"))
}

fn main() -> anyhow::Result<()> {
    let (state_path, local) = state_path()?;
    let mut auth = DirectoryAuth::default();
    let mut sessions = HashMap::new();
    let _writer = if local {
        let mut path = state_path.as_os_str().to_owned();
        path.push(".lock");
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        lock.try_lock()?;
        Some(lock)
    } else {
        None
    };
    let (mut grants, mut notes) = load(&state_path, local)?;

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let response = match line {
            Ok(line) => match serde_json::from_str::<Request>(&line)
                .map_err(anyhow::Error::from)
                .and_then(|request| {
                    handle(
                        &mut auth,
                        &mut grants,
                        &mut notes,
                        &mut sessions,
                        &state_path,
                        request,
                    )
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

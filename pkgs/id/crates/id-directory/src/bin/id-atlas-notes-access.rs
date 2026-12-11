//! Local Atlas Notes authority process backed by ID sessions and grants.
//!
//! Command line: `id-atlas-notes-access` (no arguments); reads one strict
//! JSON request per line on stdin and writes one JSON response per line.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, Write};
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
const GRANT_ID: &str = "atlas-notes-reader-a-note-a-r2-to-reader-b";

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Session { account: String },
    Scope { token: String },
    Publish { token: String },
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

fn handle(
    auth: &mut DirectoryAuth,
    grants: &GrantSet,
    sessions: &mut HashMap<String, String>,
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
            if auth.principal(&token, at) != Some(Principal::Account(OWNER.to_owned())) {
                anyhow::bail!("only the current Reader A ID session can publish these notes");
            }
            Ok(json!({"published": ["note-a@r2", "note-b@r1"]}))
        }
    }
}

fn main() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::args_os().len() == 1,
        "usage: id-atlas-notes-access (no arguments)"
    );
    let mut auth = DirectoryAuth::default();
    let mut sessions = HashMap::new();
    let owner = OWNER.to_owned();
    let recipient = RECIPIENT.to_owned();
    let mut grants = GrantSet::new();
    grants.insert_root(Grant {
        id: GrantId(GRANT_ID.to_owned()),
        issuer: owner,
        subject: Subject::Identity(recipient),
        scopes: BTreeSet::from([Scope::Object("note-a@r2".to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Default::default(),
        parent: None,
    })?;

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let response = match line {
            Ok(line) => match serde_json::from_str::<Request>(&line)
                .map_err(anyhow::Error::from)
                .and_then(|request| handle(&mut auth, &grants, &mut sessions, request))
            {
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

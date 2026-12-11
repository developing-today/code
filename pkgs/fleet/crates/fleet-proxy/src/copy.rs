//! `fleet proxy copy` — any-to-any file copy with SCP-style addressing
//! on both sides (developing-today/code#10355, requirements 1 and 2).
//!
//! Each side is either a local path or `name:path` on a named remote.
//! The parse follows scp: a colon whose prefix is non-empty and holds
//! no `/` makes the argument remote, so `./odd:name` and `/abs:x` stay
//! local. A name then resolves through a small table:
//!
//! - `local`, `localhost`, and this machine's own fleet location (the
//!   `fleet init` location, design #5687) mean the local host, so
//!   `fleet proxy copy sandbox:/a laptop:/b` run on the sandbox is a
//!   put.
//! - Every other name must be in [`REMOTES`]. Today that is `laptop`,
//!   reached over the session broker's files transport. The target is
//!   always a name the caller gives, never an implied "the laptop", so
//!   more endpoints join the table without a change to the verb.
//!
//! The transfers are the hash-verified `/files/*` paths of
//! [`crate::files`]: local to remote is a put, remote to local is a
//! get, both resumable through their deterministic temps. Remote to
//! remote on the same host uses [`crate::files::copy_file_direct`];
//! different remotes use destination-scoped delegation when the
//! destination has a direct tailnet endpoint. In both cases daemons
//! move bytes directly; older or undiscoverable peers fall back to the
//! caller relay.

use std::path::{Path, PathBuf};

use fleet_config::Config;

use crate::client::{ClientError, ensure_broker};
use crate::files::{
    BrokerFilesTransport, FilesTransport, copy_file_delegated, copy_file_direct, get_file,
    is_unsupported_delegated_copy, is_unsupported_direct_copy, parse_transfer_args, put_file,
    validate_remote_path,
};

pub const COPY_USAGE: &str = "\
Usage: fleet proxy copy [--mode OCTAL] [--no-resume] <source> <destination>

Copy one file between any two hosts (#10355). Each side is a local
path or NAME:PATH on a named remote, as in scp:
  fleet proxy copy ./report.txt laptop:/home/user/report.txt
  fleet proxy copy laptop:/home/user/a.txt /tmp/a.txt
  fleet proxy copy sandbox:/home/hatch/t.txt laptop:/home/user/t2.txt
A bare path is local; prefix ./ to keep a path with a colon local.
NAME is 'local', 'localhost', this host's fleet location, or a known
remote (laptop). Every transfer is SHA-256 verified and lands by
atomic rename; an interrupted copy resumes unless --no-resume.
Remote to remote on the same host is delegated to that host's
daemon (#14219). Different remote hosts use a scoped destination
capability when direct tailnet addressing is available; otherwise the
copy relays through this host. Directories and stdin/stdout are 'fleet proxy put
-r' and 'fleet proxy get -' / 'put -'.
Exit codes: 2 usage, 3 transport, 69 capability-unavailable.";

/// Opens the files transport for a named remote.
pub type Connect<'a> = dyn FnMut(&str) -> Result<Box<dyn FilesTransport>, ClientError> + 'a;

/// The named remotes `copy` can reach, besides the local host.
pub const REMOTES: &[&str] = &["laptop"];

/// Names that always mean the local host.
const LOCAL_NAMES: &[&str] = &["local", "localhost"];

/// One side of a copy, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Side {
    /// A path on this host.
    Local(String),
    /// `name:path` on a named host.
    Named { name: String, path: String },
}

/// Split one argument the scp way: `name:path` when the text before
/// the first colon is non-empty and holds no `/`, otherwise a local
/// path.
pub fn parse_side(arg: &str) -> Side {
    if let Some((name, path)) = arg.split_once(':') {
        if !name.is_empty() && !name.contains('/') {
            return Side::Named {
                name: name.to_string(),
                path: path.to_string(),
            };
        }
    }
    Side::Local(arg.to_string())
}

/// One side of a copy, resolved to where its bytes live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// A path on this host.
    Local(PathBuf),
    /// A path on a remote from [`REMOTES`].
    Remote { remote: String, path: String },
}

/// Resolve a side. `here` is this host's fleet location, if known.
///
/// # Errors
///
/// [`ClientError::Usage`] for an empty path, `-`, or a name that is
/// neither local nor in [`REMOTES`].
pub fn resolve(side: Side, here: Option<&str>) -> Result<Endpoint, ClientError> {
    match side {
        Side::Local(path) => local_endpoint(path),
        Side::Named { name, path } => {
            if LOCAL_NAMES.contains(&name.as_str()) || here == Some(name.as_str()) {
                return local_endpoint(path);
            }
            if !REMOTES.contains(&name.as_str()) {
                let mut known: Vec<&str> = LOCAL_NAMES.to_vec();
                if let Some(here) = here {
                    known.push(here);
                }
                known.extend(REMOTES);
                return Err(ClientError::Usage(format!(
                    "unknown host {name:?} in {name}:{path}; known: {} (prefix ./ for a local path with a colon)",
                    known.join(", ")
                )));
            }
            validate_remote_path(&path)?;
            Ok(Endpoint::Remote { remote: name, path })
        }
    }
}

fn local_endpoint(path: String) -> Result<Endpoint, ClientError> {
    if path.is_empty() {
        return Err(ClientError::Usage("local path is empty".to_string()));
    }
    if path == "-" {
        return Err(ClientError::Usage(
            "copy takes no '-'; stream with 'fleet proxy put -' or 'fleet proxy get ... -'"
                .to_string(),
        ));
    }
    Ok(Endpoint::Local(PathBuf::from(path)))
}

/// What a copy does, decided from its two endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Local to remote: one put.
    Put {
        local: PathBuf,
        remote: String,
        path: String,
    },
    /// Remote to local: one get.
    Get {
        remote: String,
        path: String,
        local: PathBuf,
    },
    /// Remote to remote on the same host: delegated to the daemon
    /// (#14219) — the bytes never pass through the caller.
    Direct {
        remote: String,
        from_path: String,
        to_path: String,
    },
    /// Remote to remote across hosts: get into a local spool, then put.
    Relay {
        from_remote: String,
        from_path: String,
        to_remote: String,
        to_path: String,
    },
}

/// Decide the transfer for a source and destination.
///
/// # Errors
///
/// [`ClientError::Usage`] when both sides are local: that is `cp`.
pub fn plan(source: Endpoint, destination: Endpoint) -> Result<Plan, ClientError> {
    match (source, destination) {
        (Endpoint::Local(a), Endpoint::Local(b)) => Err(ClientError::Usage(format!(
            "both sides are local ({} -> {}); use cp",
            a.display(),
            b.display()
        ))),
        (Endpoint::Local(local), Endpoint::Remote { remote, path }) => Ok(Plan::Put {
            local,
            remote,
            path,
        }),
        (Endpoint::Remote { remote, path }, Endpoint::Local(local)) => Ok(Plan::Get {
            remote,
            path,
            local,
        }),
        (
            Endpoint::Remote {
                remote: from_remote,
                path: from_path,
            },
            Endpoint::Remote {
                remote: to_remote,
                path: to_path,
            },
        ) if from_remote == to_remote => Ok(Plan::Direct {
            remote: from_remote,
            from_path,
            to_path,
        }),
        (
            Endpoint::Remote {
                remote: from_remote,
                path: from_path,
            },
            Endpoint::Remote {
                remote: to_remote,
                path: to_path,
            },
        ) => Ok(Plan::Relay {
            from_remote,
            from_path,
            to_remote,
            to_path,
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyArgs {
    pub no_resume: bool,
    pub mode: Option<u32>,
    pub source: String,
    pub destination: String,
}

impl CopyArgs {
    pub fn parse(argv: &[String]) -> Result<CopyArgs, ClientError> {
        let (recursive, no_resume, mode, positional) = parse_transfer_args(argv, COPY_USAGE)?;
        if recursive {
            return Err(ClientError::Usage(
                "copy -r is not in v1; use 'fleet proxy put -r' for a directory upload".to_string(),
            ));
        }
        if positional.len() != 2 {
            return Err(ClientError::Usage(COPY_USAGE.to_string()));
        }
        Ok(CopyArgs {
            no_resume,
            mode,
            source: positional[0].clone(),
            destination: positional[1].clone(),
        })
    }
}

/// What a finished copy moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyReport {
    pub size: u64,
    pub sha256: String,
}

/// Run a plan. `connect` opens the files transport for a remote name;
/// `spool_dir` holds the relay's local spool.
///
/// # Errors
///
/// Whatever the put or get returns; a local source that is missing
/// or a directory is a usage error.
pub fn execute(
    plan: &Plan,
    mode: Option<u32>,
    resume: bool,
    spool_dir: &Path,
    connect: &mut Connect<'_>,
    log: &mut dyn FnMut(&str),
) -> Result<CopyReport, ClientError> {
    match plan {
        Plan::Put {
            local,
            remote,
            path,
        } => {
            if local.is_dir() {
                return Err(ClientError::Usage(format!(
                    "{} is a directory; use 'fleet proxy put -r'",
                    local.display()
                )));
            }
            if !local.exists() {
                return Err(ClientError::Usage(format!(
                    "{} does not exist",
                    local.display()
                )));
            }
            let mut t = connect(remote)?;
            let report = put_file(t.as_mut(), local, path, mode, resume, log)?;
            Ok(CopyReport {
                size: report.size,
                sha256: report.sha256,
            })
        }
        Plan::Get {
            remote,
            path,
            local,
        } => {
            let mut t = connect(remote)?;
            let report = get_file(t.as_mut(), path, local, mode, resume, log)?;
            Ok(CopyReport {
                size: report.size,
                sha256: report.sha256,
            })
        }
        Plan::Direct {
            remote,
            from_path,
            to_path,
        } => {
            let mut t = connect(remote)?;
            match copy_file_direct(t.as_mut(), from_path, to_path, mode, log) {
                Ok(report) => Ok(CopyReport {
                    size: report.size,
                    sha256: report.sha256,
                }),
                // A pre-#14219 daemon has no /files/copy route: the
                // copy still works, relayed through this host.
                Err(e) if is_unsupported_direct_copy(&e) => {
                    drop(t);
                    log(
                        "fleet proxy copy: daemon has no /files/copy route; relaying through this host",
                    );
                    execute_relay(
                        remote, from_path, remote, to_path, mode, resume, spool_dir, connect, log,
                    )
                }
                Err(e) => Err(e),
            }
        }
        Plan::Relay {
            from_remote,
            from_path,
            to_remote,
            to_path,
        } => execute_relay(
            from_remote,
            from_path,
            to_remote,
            to_path,
            mode,
            resume,
            spool_dir,
            connect,
            log,
        ),
    }
}

/// The caller relay: get into a local spool, then put. The spool
/// is ours alone (pid + nanos named, removed on every exit path)
/// and the two hashes must agree before the copy reports success.
#[allow(clippy::too_many_arguments)]
fn execute_relay(
    from_remote: &str,
    from_path: &str,
    to_remote: &str,
    to_path: &str,
    mode: Option<u32>,
    resume: bool,
    spool_dir: &Path,
    connect: &mut Connect<'_>,
    log: &mut dyn FnMut(&str),
) -> Result<CopyReport, ClientError> {
    let mut from = connect(from_remote)?;
    let mut to = connect(to_remote)?;
    if from_remote != to_remote {
        if let Some(destination_url) = to.direct_endpoint().map(str::to_string) {
            match copy_file_delegated(
                from.as_mut(),
                to.as_mut(),
                from_path,
                to_path,
                mode,
                &destination_url,
            ) {
                Ok(report) => {
                    log(&format!(
                        "fleet proxy copy: delegated {from_remote}:{from_path} -> {to_remote}:{to_path}"
                    ));
                    return Ok(CopyReport {
                        size: report.size,
                        sha256: report.sha256,
                    });
                }
                Err(error) if is_unsupported_delegated_copy(&error) => {
                    log(
                        "fleet proxy copy: peer lacks delegated-copy routes; relaying through this host",
                    );
                }
                Err(error) => return Err(error),
            }
        }
    }

    let spool = spool_dir.join(format!(
        "fleet-proxy-copy-{}-{}.spool",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let result = (|| -> Result<CopyReport, ClientError> {
        // The spool is ours alone: no resume across runs.
        let got = get_file(from.as_mut(), from_path, &spool, None, false, log)?;
        drop(from);
        let put = put_file(to.as_mut(), &spool, to_path, mode, resume, log)?;
        if put.sha256 != got.sha256 {
            return Err(ClientError::Transport(format!(
                "relay hash changed in the spool: got {}, put {}",
                got.sha256, put.sha256
            )));
        }
        Ok(CopyReport {
            size: put.size,
            sha256: put.sha256,
        })
    })();
    let _ = std::fs::remove_file(&spool);
    result
}

/// The verb entry point.
///
/// # Errors
///
/// Usage errors for bad addressing; transport errors from the broker
/// or the daemon.
pub fn run_copy(
    args: &CopyArgs,
    config: &Config,
    client: &str,
    capabilities: &[String],
) -> Result<i32, ClientError> {
    let here = config
        .resolve_host()
        .ok()
        .flatten()
        .map(|host| host.location);
    let source = resolve(parse_side(&args.source), here.as_deref())?;
    let destination = resolve(parse_side(&args.destination), here.as_deref())?;
    let plan = plan(source, destination)?;
    let mut ensured = None;
    let mut connect = |remote: &str| -> Result<Box<dyn FilesTransport>, ClientError> {
        match remote {
            "laptop" => {
                if ensured.is_none() {
                    ensured = Some(ensure_broker(config, client, capabilities)?);
                }
                Ok(Box::new(BrokerFilesTransport::new(config)))
            }
            other => Err(ClientError::Usage(format!(
                "no transport for remote {other:?}"
            ))),
        }
    };
    let mut log = |line: &str| eprintln!("{line}");
    let report = execute(
        &plan,
        args.mode,
        !args.no_resume,
        &std::env::temp_dir(),
        &mut connect,
        &mut log,
    )?;
    eprintln!(
        "fleet proxy copy: {} -> {}: {} bytes, sha256 {}",
        args.source, args.destination, report.size, report.sha256
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::files::{b64_decode, b64_encode, sha256_hex, temp_path_for};

    // --- Addressing -----------------------------------------------------

    #[test]
    fn sides_parse_the_scp_way() {
        assert_eq!(
            parse_side("laptop:/home/user/a.txt"),
            Side::Named {
                name: "laptop".into(),
                path: "/home/user/a.txt".into()
            }
        );
        assert_eq!(parse_side("/abs/a:b"), Side::Local("/abs/a:b".into()));
        assert_eq!(parse_side("./odd:name"), Side::Local("./odd:name".into()));
        assert_eq!(parse_side("dir/x:y"), Side::Local("dir/x:y".into()));
        assert_eq!(parse_side(":leading"), Side::Local(":leading".into()));
        assert_eq!(parse_side("plain.txt"), Side::Local("plain.txt".into()));
        // A user@host form is a name, so it is refused loudly rather
        // than silently written as a local file.
        assert!(matches!(parse_side("me@box:/x"), Side::Named { .. }));
    }

    #[test]
    fn names_resolve_to_local_or_a_known_remote() {
        let here = Some("sandbox");
        assert_eq!(
            resolve(parse_side("sandbox:/home/hatch/t.txt"), here).unwrap(),
            Endpoint::Local("/home/hatch/t.txt".into())
        );
        assert_eq!(
            resolve(parse_side("localhost:/tmp/x"), None).unwrap(),
            Endpoint::Local("/tmp/x".into())
        );
        assert_eq!(
            resolve(parse_side("laptop:/home/user/t2.txt"), here).unwrap(),
            Endpoint::Remote {
                remote: "laptop".into(),
                path: "/home/user/t2.txt".into()
            }
        );
        // On the laptop itself, laptop: is local.
        assert_eq!(
            resolve(parse_side("laptop:/x"), Some("laptop")).unwrap(),
            Endpoint::Local("/x".into())
        );
        let unknown = resolve(parse_side("me@box:/x"), here).unwrap_err();
        let ClientError::Usage(text) = unknown else {
            panic!("expected a usage error");
        };
        assert!(text.contains("unknown host"), "{text}");
        assert!(text.contains("laptop"), "{text}");
        assert!(text.contains("sandbox"), "{text}");
        assert!(matches!(
            resolve(parse_side("laptop:"), here),
            Err(ClientError::Usage(_))
        ));
        assert!(matches!(
            resolve(parse_side("-"), here),
            Err(ClientError::Usage(_))
        ));
    }

    #[test]
    fn plans_cover_every_pair() {
        let local = || Endpoint::Local("/tmp/a".into());
        let remote = |p: &str| Endpoint::Remote {
            remote: "laptop".into(),
            path: p.into(),
        };
        assert!(matches!(plan(local(), local()), Err(ClientError::Usage(_))));
        assert!(matches!(plan(local(), remote("/b")), Ok(Plan::Put { .. })));
        assert!(matches!(plan(remote("/b"), local()), Ok(Plan::Get { .. })));
        // Same host on both sides delegates (#14219); two different
        // hosts still relay through the caller.
        assert_eq!(
            plan(remote("/b"), remote("/c")).unwrap(),
            Plan::Direct {
                remote: "laptop".into(),
                from_path: "/b".into(),
                to_path: "/c".into(),
            }
        );
        let other = Endpoint::Remote {
            remote: "elsewhere".into(),
            path: "/c".into(),
        };
        assert_eq!(
            plan(remote("/b"), other).unwrap(),
            Plan::Relay {
                from_remote: "laptop".into(),
                from_path: "/b".into(),
                to_remote: "elsewhere".into(),
                to_path: "/c".into(),
            }
        );
    }

    #[test]
    fn args_parse() {
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let parsed = CopyArgs::parse(&argv(&["--mode", "600", "a", "laptop:/b"])).unwrap();
        assert_eq!(parsed.mode, Some(0o600));
        assert!(!parsed.no_resume);
        assert_eq!(parsed.source, "a");
        assert_eq!(parsed.destination, "laptop:/b");
        assert!(CopyArgs::parse(&argv(&["a"])).is_err());
        assert!(CopyArgs::parse(&argv(&["-r", "a", "laptop:/b"])).is_err());
        assert!(CopyArgs::parse(&argv(&["--bogus", "a", "b"])).is_err());
    }

    // --- Transfers against an in-memory daemon --------------------------

    /// The `/files/*` route semantics, in memory: deterministic temps,
    /// extend-only writes, hash-checked atomic commit.
    #[derive(Default)]
    struct Daemon {
        files: HashMap<String, Vec<u8>>,
        corrupt_reads: bool,
        read_calls: usize,
        write_calls: usize,
        copy_calls: usize,
        /// `/files/copy` is an unknown route — a pre-#14219 daemon.
        no_copy_route: bool,
        /// `/files/copy` dies after this many temp bytes — the
        /// killed-transfer oracle.
        fail_copy_after: Option<usize>,
    }

    impl Daemon {
        fn handle(&mut self, route: &str, body: &Value) -> Value {
            let path = body["path"].as_str().unwrap_or("").to_string();
            let sha = body["sha256"].as_str().unwrap_or("").to_string();
            match route {
                "/files/stat" => match self.files.get(&path) {
                    Some(bytes) => json!({
                        "exists": true, "type": "file", "size": bytes.len() as u64,
                        "sha256": sha256_hex(bytes),
                    }),
                    None => json!({"exists": false, "type": "missing", "size": 0}),
                },
                "/files/begin" => {
                    self.files.entry(temp_path_for(&path, &sha)).or_default();
                    json!({"ok": true})
                }
                "/files/copy" => {
                    if self.no_copy_route {
                        return json!({"error": "unknown route /files/copy"});
                    }
                    self.copy_calls += 1;
                    let source = body["source"].as_str().unwrap_or("").to_string();
                    let Some(bytes) = self.files.get(&source).cloned() else {
                        return json!({"error": "no such file"});
                    };
                    if sha256_hex(&bytes) != sha {
                        return json!({"error": "source changed since stat"});
                    }
                    // Daemon-side stream into the deterministic temp,
                    // hash-checked atomic commit — the #14219 route
                    // contract in miniature.
                    let temp = temp_path_for(&path, &sha);
                    let mut slot = self.files.get(&temp).cloned().unwrap_or_default();
                    if !bytes.starts_with(&slot) {
                        slot.clear();
                    }
                    if let Some(limit) = self.fail_copy_after {
                        if slot.len() < limit && limit < bytes.len() {
                            slot.extend_from_slice(&bytes[slot.len()..limit]);
                            self.files.insert(temp, slot);
                            return json!({"error": "copy interrupted"});
                        }
                    }
                    slot = bytes.clone();
                    if sha256_hex(&slot) != sha {
                        self.files.insert(temp, slot);
                        return json!({"error": "sha256 mismatch"});
                    }
                    self.files.remove(&temp);
                    let size = slot.len() as u64;
                    self.files.insert(path, slot);
                    json!({"size": size, "sha256": sha})
                }
                "/files/write" => {
                    self.write_calls += 1;
                    let data = b64_decode(body["data_b64"].as_str().unwrap_or("")).unwrap();
                    let slot = self.files.entry(temp_path_for(&path, &sha)).or_default();
                    let offset = body["offset"].as_u64().unwrap_or(0) as usize;
                    if offset != slot.len() {
                        return json!({"error": "offset is not the temp's end"});
                    }
                    slot.extend_from_slice(&data);
                    json!({"size": slot.len() as u64})
                }
                "/files/commit" => {
                    let temp = temp_path_for(&path, &sha);
                    let bytes = self.files.remove(&temp).unwrap_or_default();
                    let actual = sha256_hex(&bytes);
                    if actual != sha {
                        return json!({"error": "sha256 mismatch", "actual": actual});
                    }
                    let size = bytes.len() as u64;
                    self.files.insert(path, bytes);
                    json!({"size": size, "sha256": actual})
                }
                "/files/read" => {
                    self.read_calls += 1;
                    let offset = body["offset"].as_u64().unwrap_or(0) as usize;
                    let length = body["length"].as_u64().unwrap_or(0) as usize;
                    let Some(bytes) = self.files.get(&path) else {
                        return json!({"error": "no such file"});
                    };
                    let end = (offset + length).min(bytes.len());
                    let mut slice = bytes[offset.min(end)..end].to_vec();
                    if self.corrupt_reads {
                        if let Some(first) = slice.first_mut() {
                            *first ^= 0xff;
                        }
                    }
                    json!({"data_b64": b64_encode(&slice), "size": bytes.len() as u64})
                }
                _ => json!({"error": format!("unknown route {route}")}),
            }
        }
    }

    struct Transport(Arc<Mutex<Daemon>>);

    impl FilesTransport for Transport {
        fn post(&mut self, path: &str, body: Value) -> Result<Value, ClientError> {
            let reply = self.0.lock().unwrap().handle(path, &body);
            if let Some(error) = reply.get("error").and_then(|v| v.as_str()) {
                return Err(ClientError::Transport(error.to_string()));
            }
            Ok(reply)
        }
    }

    #[derive(Default)]
    struct PeerPair {
        source: HashMap<String, Vec<u8>>,
        destination: HashMap<String, Vec<u8>>,
        mode: Option<u32>,
        source_reads: usize,
        destination_writes: usize,
        controller_payload_bytes: usize,
    }

    struct PeerTransport {
        pair: Arc<Mutex<PeerPair>>,
        source: bool,
    }

    impl FilesTransport for PeerTransport {
        fn post(&mut self, route: &str, body: Value) -> Result<Value, ClientError> {
            let mut pair = self.pair.lock().unwrap();
            let path = body["path"].as_str().unwrap_or("").to_string();
            let reply = if route == "/files/stat" && self.source {
                match pair.source.get(&path) {
                    Some(bytes) => json!({
                        "exists": true, "type": "file", "size": bytes.len(),
                        "sha256": sha256_hex(bytes),
                    }),
                    None => json!({"exists": false, "type": "missing", "size": 0}),
                }
            } else if route == "/files/delegation/mint" && !self.source {
                json!({"capability": "destination-scoped-test-capability"})
            } else if route == "/files/copy-delegated" && self.source {
                pair.controller_payload_bytes += serde_json::to_vec(&body).unwrap().len();
                if body.get("data_b64").is_some() {
                    json!({"error": "controller request included file bytes"})
                } else if let Some(bytes) = pair.source.get(body["source"].as_str().unwrap_or("")) {
                    let bytes = bytes.clone();
                    pair.destination.insert(path.clone(), bytes.clone());
                    pair.mode = body["mode"].as_u64().map(|mode| mode as u32);
                    json!({"size": bytes.len(), "sha256": sha256_hex(&bytes)})
                } else {
                    json!({"error": "no such source file"})
                }
            } else if route == "/files/read" && self.source {
                pair.source_reads += 1;
                json!({"error": "unexpected controller read"})
            } else if route == "/files/write" && !self.source {
                pair.destination_writes += 1;
                json!({"error": "unexpected controller write"})
            } else {
                json!({"error": format!("unknown route {route}")})
            };
            if let Some(error) = reply.get("error").and_then(Value::as_str) {
                Err(ClientError::Transport(error.to_string()))
            } else {
                Ok(reply)
            }
        }

        fn direct_endpoint(&self) -> Option<&str> {
            (!self.source).then_some("http://100.64.0.2:9911")
        }
    }

    #[test]
    fn different_remotes_delegate_without_controller_file_bytes_or_spool() {
        let dir = scratch("delegated-remotes");
        let pair = Arc::new(Mutex::new(PeerPair::default()));
        let data = bytes(5 * 1024 * 1024 + 17);
        pair.lock()
            .unwrap()
            .source
            .insert("/srv/source.bin".into(), data.clone());
        let plan = Plan::Relay {
            from_remote: "source".into(),
            from_path: "/srv/source.bin".into(),
            to_remote: "destination".into(),
            to_path: "/srv/destination.bin".into(),
        };
        let mut connect = |remote: &str| -> Result<Box<dyn FilesTransport>, ClientError> {
            match remote {
                "source" => Ok(Box::new(PeerTransport {
                    pair: pair.clone(),
                    source: true,
                })),
                "destination" => Ok(Box::new(PeerTransport {
                    pair: pair.clone(),
                    source: false,
                })),
                _ => Err(ClientError::Usage(format!("unknown test remote {remote}"))),
            }
        };
        let report = execute(&plan, Some(0o600), true, &dir, &mut connect, &mut |_| {}).unwrap();
        let pair = pair.lock().unwrap();
        assert_eq!(report.size, data.len() as u64);
        assert_eq!(report.sha256, sha256_hex(&data));
        assert_eq!(pair.destination.get("/srv/destination.bin"), Some(&data));
        assert_eq!(pair.mode, Some(0o600));
        assert_eq!(pair.source_reads, 0);
        assert_eq!(pair.destination_writes, 0);
        assert!(pair.controller_payload_bytes < 4096);
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fleet-copy-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn bytes(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 37 % 251) as u8).collect()
    }

    fn run(
        daemon: &Arc<Mutex<Daemon>>,
        plan: &Plan,
        spool: &Path,
    ) -> Result<CopyReport, ClientError> {
        let mut connect = |remote: &str| -> Result<Box<dyn FilesTransport>, ClientError> {
            assert_eq!(remote, "laptop");
            Ok(Box::new(Transport(daemon.clone())))
        };
        execute(plan, None, true, spool, &mut connect, &mut |_| {})
    }

    #[test]
    fn local_to_remote_to_local_round_trips() {
        let dir = scratch("roundtrip");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let data = bytes(crate::files::CHUNK_SIZE + 4321);
        let source = dir.join("source.bin");
        std::fs::write(&source, &data).unwrap();

        let up = plan(
            Endpoint::Local(source.clone()),
            resolve(parse_side("laptop:/srv/copy.bin"), Some("sandbox")).unwrap(),
        )
        .unwrap();
        let put = run(&daemon, &up, &dir).unwrap();
        assert_eq!(put.sha256, sha256_hex(&data));
        assert_eq!(
            daemon.lock().unwrap().files.get("/srv/copy.bin"),
            Some(&data)
        );

        let back = dir.join("back.bin");
        let down = plan(
            resolve(parse_side("laptop:/srv/copy.bin"), None).unwrap(),
            Endpoint::Local(back.clone()),
        )
        .unwrap();
        let got = run(&daemon, &down, &dir).unwrap();
        assert_eq!(got.sha256, put.sha256);
        assert_eq!(std::fs::read(&back).unwrap(), data);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_to_remote_same_host_delegates_and_moves_no_bytes_through_the_caller() {
        let dir = scratch("direct");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let data = bytes(70_000);
        daemon
            .lock()
            .unwrap()
            .files
            .insert("/srv/a.bin".into(), data.clone());
        let direct = plan(
            resolve(parse_side("laptop:/srv/a.bin"), None).unwrap(),
            resolve(parse_side("laptop:/srv/b.bin"), None).unwrap(),
        )
        .unwrap();
        assert!(matches!(direct, Plan::Direct { .. }));
        let report = run(&daemon, &direct, &dir).unwrap();
        assert_eq!(report.size, data.len() as u64);
        assert_eq!(report.sha256, sha256_hex(&data));
        let d = daemon.lock().unwrap();
        assert_eq!(d.files.get("/srv/b.bin"), Some(&data));
        assert_eq!(d.copy_calls, 1);
        assert_eq!(d.read_calls, 0, "no bytes may transit the caller");
        assert_eq!(d.write_calls, 0, "no bytes may transit the caller");
        drop(d);
        let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(leftovers.is_empty(), "spool left behind: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn direct_copy_of_100_mib_matches_the_source_hash() {
        // The #14219 acceptance oracle at its stated size.
        let dir = scratch("direct-100mib");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let data = bytes(100 * 1024 * 1024);
        let want = sha256_hex(&data);
        daemon
            .lock()
            .unwrap()
            .files
            .insert("/srv/big.bin".into(), data);
        let direct = plan(
            resolve(parse_side("laptop:/srv/big.bin"), None).unwrap(),
            resolve(parse_side("laptop:/srv/big-copy.bin"), None).unwrap(),
        )
        .unwrap();
        let report = run(&daemon, &direct, &dir).unwrap();
        assert_eq!(report.size, 100 * 1024 * 1024);
        assert_eq!(report.sha256, want);
        let d = daemon.lock().unwrap();
        assert_eq!(
            d.files.get("/srv/big-copy.bin").map(|b| sha256_hex(b)),
            Some(want)
        );
        assert_eq!(d.read_calls + d.write_calls, 0);
        drop(d);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_killed_direct_copy_leaves_no_partial_destination() {
        let dir = scratch("direct-killed");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let data = bytes(70_000);
        daemon
            .lock()
            .unwrap()
            .files
            .insert("/srv/a.bin".into(), data.clone());
        daemon.lock().unwrap().fail_copy_after = Some(30_000);
        let direct = plan(
            resolve(parse_side("laptop:/srv/a.bin"), None).unwrap(),
            resolve(parse_side("laptop:/srv/b.bin"), None).unwrap(),
        )
        .unwrap();
        assert!(run(&daemon, &direct, &dir).is_err());
        assert!(
            !daemon.lock().unwrap().files.contains_key("/srv/b.bin"),
            "a killed transfer must leave no partial destination"
        );
        daemon.lock().unwrap().fail_copy_after = None;
        let report = run(&daemon, &direct, &dir).unwrap();
        assert_eq!(report.sha256, sha256_hex(&data));
        assert_eq!(daemon.lock().unwrap().files.get("/srv/b.bin"), Some(&data));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_daemon_without_the_copy_route_falls_back_to_the_relay() {
        let dir = scratch("direct-legacy");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let data = bytes(70_000);
        daemon
            .lock()
            .unwrap()
            .files
            .insert("/srv/a.bin".into(), data.clone());
        daemon.lock().unwrap().no_copy_route = true;
        let direct = plan(
            resolve(parse_side("laptop:/srv/a.bin"), None).unwrap(),
            resolve(parse_side("laptop:/srv/b.bin"), None).unwrap(),
        )
        .unwrap();
        let report = run(&daemon, &direct, &dir).unwrap();
        assert_eq!(report.sha256, sha256_hex(&data));
        let d = daemon.lock().unwrap();
        assert_eq!(d.files.get("/srv/b.bin"), Some(&data));
        assert!(d.read_calls > 0 && d.write_calls > 0, "relay must have run");
        drop(d);
        let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(leftovers.is_empty(), "spool left behind: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupted_download_never_lands_at_the_destination() {
        let dir = scratch("corrupt");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        daemon
            .lock()
            .unwrap()
            .files
            .insert("/srv/a.bin".into(), bytes(1000));
        daemon.lock().unwrap().corrupt_reads = true;

        let dest = dir.join("dest.bin");
        let down = plan(
            resolve(parse_side("laptop:/srv/a.bin"), None).unwrap(),
            Endpoint::Local(dest.clone()),
        )
        .unwrap();
        assert!(matches!(
            run(&daemon, &down, &dir),
            Err(ClientError::Transport(_))
        ));
        assert!(!dest.exists());

        // A relay with a bad download writes nothing on the far side
        // and removes its spool. (Constructed directly: same-host
        // pairs now plan Direct, the relay is the cross-host path.)
        let relay = Plan::Relay {
            from_remote: "laptop".into(),
            from_path: "/srv/a.bin".into(),
            to_remote: "laptop".into(),
            to_path: "/srv/b.bin".into(),
        };
        let spool = scratch("corrupt-spool");
        assert!(run(&daemon, &relay, &spool).is_err());
        assert!(!daemon.lock().unwrap().files.contains_key("/srv/b.bin"));
        let spool_files: Vec<_> = std::fs::read_dir(&spool)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".spool"))
            .collect();
        assert!(spool_files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&spool);
    }

    #[test]
    fn a_missing_or_directory_source_is_a_usage_error() {
        let dir = scratch("source");
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let to = |p: &Path| Plan::Put {
            local: p.to_path_buf(),
            remote: "laptop".into(),
            path: "/srv/x".into(),
        };
        assert!(matches!(
            run(&daemon, &to(&dir.join("missing")), &dir),
            Err(ClientError::Usage(_))
        ));
        assert!(matches!(
            run(&daemon, &to(&dir), &dir),
            Err(ClientError::Usage(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

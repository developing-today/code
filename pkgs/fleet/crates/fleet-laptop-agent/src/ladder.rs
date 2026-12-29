//! The transport ladder: an ordered list of legs, tried in turn.
//!
//! The fall-through rule is what keeps the ladder safe to automate:
//!
//! * an absent leg (not configured here) or a leg that failed before
//!   the request left this machine is skipped, and the next leg is
//!   tried;
//! * a leg that failed after the request was written is retried on
//!   the next leg only when the request is idempotent. A non-idempotent
//!   request (an exec, a job submit) that may already have run on the
//!   laptop is never replayed: the call errors, naming the leg.

use std::fmt;

#[derive(Clone, Debug)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    pub body: Option<serde_json::Value>,
    pub trip: String,
    pub idempotent: bool,
    /// Raw-byte replies (GET /file) cannot cross the broker leg: its
    /// protocol is JSON-only. Direct legs only, like the Python client.
    pub direct_only: bool,
}

#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum LegError {
    /// The leg is not configured for this request; nothing was tried.
    Absent(String),
    /// The leg failed before the request left this machine.
    Unsent(String),
    /// The request was written, then the leg failed.
    Sent(String),
}

pub trait Leg: Send + Sync {
    fn name(&self) -> &'static str;
    fn call(&self, req: &Request) -> Result<Reply, LegError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub leg: &'static str,
    pub kind: &'static str,
    pub reason: String,
}

#[derive(Debug, PartialEq)]
pub struct Answer {
    pub leg: &'static str,
    pub reply: Reply,
    /// Legs tried before the one that answered, and why each failed.
    pub fallbacks: Vec<Failure>,
}

#[derive(Debug, PartialEq)]
pub enum CallError {
    /// Every leg failed before the request reached the daemon.
    AllLegsFailed(Vec<Failure>),
    /// A non-idempotent request failed mid-flight and was not replayed.
    NotReplayed {
        failure: Failure,
        earlier: Vec<Failure>,
    },
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::AllLegsFailed(failures) => {
                write!(f, "all transport legs failed: {}", render(failures))
            }
            CallError::NotReplayed { failure, earlier } => {
                let mut all = earlier.clone();
                all.push(failure.clone());
                write!(
                    f,
                    "{} failed after the request was sent and was not replayed (not idempotent); legs: {}",
                    failure.leg,
                    render(&all)
                )
            }
        }
    }
}

fn render(failures: &[Failure]) -> String {
    failures
        .iter()
        .map(|f| format!("{}: {}", f.leg, f.reason))
        .collect::<Vec<_>>()
        .join("; ")
}

pub struct Ladder {
    legs: Vec<Box<dyn Leg>>,
}

fn validate_request_path(path: &str) -> Result<(), String> {
    if !path.starts_with('/') {
        return Err("request path must start with '/'".into());
    }
    if path.chars().any(char::is_control) {
        return Err("request path contains control characters".into());
    }
    let path_only = path.split_once('?').map_or(path, |(p, _)| p);
    if path_only.split('/').any(|seg| seg == "..") {
        return Err("request path must not contain '..' traversal segments".into());
    }
    Ok(())
}

fn is_ssh_owned_path(path: &str) -> bool {
    let path_only = path.split_once('?').map_or(path, |(p, _)| p);
    let mut segments = path_only
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".");
    matches!(
        (segments.next(), segments.next()),
        (Some("jobs"), Some(id)) if id.starts_with("sshfb-")
    )
}

impl Ladder {
    pub fn new(legs: Vec<Box<dyn Leg>>) -> Ladder {
        Ladder { legs }
    }

    pub fn call(&self, req: &Request) -> Result<Answer, CallError> {
        if let Err(reason) = validate_request_path(&req.path) {
            return Err(CallError::AllLegsFailed(vec![Failure {
                leg: "ladder",
                kind: "invalid",
                reason,
            }]));
        }
        // SSH fallback jobs live in a separate spool, not the daemon's job
        // store. A recovered HTTP leg must not answer for an SSH-owned ID.
        let ssh_owned = is_ssh_owned_path(&req.path);
        let mut failures: Vec<Failure> = Vec::new();
        for leg in &self.legs {
            let name = leg.name();
            if ssh_owned && name != "ssh" {
                continue;
            }
            if req.direct_only && name == "broker" {
                continue;
            }
            match leg.call(req) {
                Ok(reply) => {
                    return Ok(Answer {
                        leg: name,
                        reply,
                        fallbacks: failures,
                    });
                }
                Err(LegError::Absent(reason)) => failures.push(Failure {
                    leg: name,
                    kind: "absent",
                    reason,
                }),
                Err(LegError::Unsent(reason)) => failures.push(Failure {
                    leg: name,
                    kind: "unsent",
                    reason,
                }),
                Err(LegError::Sent(reason)) => {
                    let failure = Failure {
                        leg: name,
                        kind: "sent",
                        reason,
                    };
                    if !req.idempotent {
                        return Err(CallError::NotReplayed {
                            failure,
                            earlier: failures,
                        });
                    }
                    failures.push(failure);
                }
            }
        }
        if ssh_owned && failures.is_empty() {
            failures.push(Failure {
                leg: "ssh",
                kind: "absent",
                reason: "SSH-owned sshfb job requires the SSH leg, but none is configured".into(),
            });
        } else if req.direct_only && failures.is_empty() {
            failures.push(Failure {
                leg: "direct",
                kind: "absent",
                reason: "direct-only request skipped broker, and no direct leg is configured"
                    .into(),
            });
        }
        Err(CallError::AllLegsFailed(failures))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fake {
        name: &'static str,
        outcome: Mutex<Option<Result<Reply, LegError>>>,
        calls: Arc<AtomicUsize>,
    }

    impl Leg for Fake {
        fn name(&self) -> &'static str {
            self.name
        }
        fn call(&self, _req: &Request) -> Result<Reply, LegError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.outcome
                .lock()
                .unwrap()
                .take()
                .expect("one call per fake")
        }
    }

    fn fake(
        name: &'static str,
        outcome: Result<Reply, LegError>,
    ) -> (Box<dyn Leg>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let leg = Fake {
            name,
            outcome: Mutex::new(Some(outcome)),
            calls: calls.clone(),
        };
        (Box::new(leg), calls)
    }

    fn ok(status: u16) -> Result<Reply, LegError> {
        Ok(Reply {
            status,
            body: b"{}".to_vec(),
        })
    }

    fn req(idempotent: bool) -> Request {
        Request {
            method: "POST",
            path: "/exec".into(),
            body: None,
            trip: "t".into(),
            idempotent,
            direct_only: false,
        }
    }

    // Oracle: the sshfb namespace belongs exclusively to the SSH spool;
    // unrelated HTTP stores must never observe its lifecycle requests.
    #[test]
    fn sshfb_lifecycle_uses_only_ssh_even_when_http_is_healthy() {
        for (method, path) in [
            ("GET", "/jobs/sshfb-test"),
            ("GET", "/jobs/sshfb-test?out_off=0&err_off=0&wait_s=1"),
            ("POST", "/jobs/sshfb-test/kill"),
        ] {
            let (broker, broker_calls) = fake("broker", ok(404));
            let (cf, cf_calls) = fake("cloudflare", ok(404));
            let (ts, ts_calls) = fake("tailscale", ok(404));
            let (ssh, ssh_calls) = fake("ssh", ok(200));
            let mut request = req(true);
            request.method = method;
            request.path = path.into();
            let answer = Ladder::new(vec![broker, cf, ts, ssh])
                .call(&request)
                .unwrap();
            assert_eq!(answer.leg, "ssh", "{method} {path}");
            assert!(answer.fallbacks.is_empty());
            assert_eq!(ssh_calls.load(Ordering::SeqCst), 1);
            for calls in [broker_calls, cf_calls, ts_calls] {
                assert_eq!(calls.load(Ordering::SeqCst), 0);
            }
        }
    }

    // Oracle: absence/failure of the authoritative owner is an error, never
    // permission to consult another store (even if SSH precedes that store).
    #[test]
    fn sshfb_without_usable_ssh_fails_without_contacting_http() {
        for (method, path, idempotent) in [
            ("GET", "/jobs/sshfb-test", true),
            ("POST", "/jobs/sshfb-test/kill", true),
            ("POST", "/jobs/sshfb-test/kill", false),
        ] {
            for kind in ["missing", "absent", "unsent", "sent"] {
                let mut legs = Vec::new();
                let outcome = match kind {
                    "absent" => Some(LegError::Absent("no script".into())),
                    "unsent" => Some(LegError::Unsent("connection refused".into())),
                    "sent" => Some(LegError::Sent("connection lost".into())),
                    _ => None,
                };
                if let Some(error) = outcome {
                    legs.push(fake("ssh", Err(error)).0);
                }
                let mut http_calls = Vec::new();
                for name in ["broker", "cloudflare", "tailscale"] {
                    let (leg, calls) = fake(name, ok(200));
                    legs.push(leg);
                    http_calls.push(calls);
                }
                let mut request = req(idempotent);
                request.method = method;
                request.path = path.into();
                let error = Ladder::new(legs).call(&request).unwrap_err();
                if kind == "sent" && !idempotent {
                    assert!(matches!(error, CallError::NotReplayed { .. }));
                } else {
                    let CallError::AllLegsFailed(failures) = error else {
                        panic!("expected owner failure, got {error:?}");
                    };
                    assert_eq!(failures.len(), 1);
                    assert_eq!(failures[0].leg, "ssh");
                    assert_eq!(
                        failures[0].kind,
                        if kind == "missing" { "absent" } else { kind }
                    );
                    assert!(!failures[0].reason.is_empty());
                }
                for calls in http_calls {
                    assert_eq!(calls.load(Ordering::SeqCst), 0);
                }
            }
        }
    }

    // Oracle: requests outside the SSH-owned namespace keep normal ladder
    // ordering, including collection operations and similar-looking IDs.
    #[test]
    fn non_sshfb_requests_retain_the_normal_ladder() {
        for (method, path) in [
            ("GET", "/jobs/normal-id"),
            ("POST", "/jobs/normal-id/kill"),
            ("GET", "/jobs"),
            ("POST", "/jobs"),
            ("GET", "/jobs/not-sshfb-test"),
            ("GET", "/jobs/sshfb"),
        ] {
            let (broker, broker_calls) = fake("broker", Err(LegError::Unsent("offline".into())));
            let (cf, cf_calls) = fake("cloudflare", ok(200));
            let (ssh, ssh_calls) = fake("ssh", ok(200));
            let mut request = req(true);
            request.method = method;
            request.path = path.into();
            let answer = Ladder::new(vec![broker, cf, ssh]).call(&request).unwrap();
            assert_eq!(answer.leg, "cloudflare");
            assert_eq!(broker_calls.load(Ordering::SeqCst), 1);
            assert_eq!(cf_calls.load(Ordering::SeqCst), 1);
            assert_eq!(ssh_calls.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn a_dead_leg_degrades_to_the_next_and_names_it() {
        let (a, a_calls) = fake("broker", Err(LegError::Absent("no socket".into())));
        let (b, b_calls) = fake(
            "cloudflare",
            Err(LegError::Unsent("connect refused".into())),
        );
        let (c, _) = fake("tailscale", ok(200));
        let ladder = Ladder::new(vec![a, b, c]);
        let answer = ladder.call(&req(false)).unwrap();
        assert_eq!(answer.leg, "tailscale");
        assert_eq!(answer.reply.status, 200);
        assert_eq!(answer.fallbacks.len(), 2);
        assert_eq!(answer.fallbacks[1].kind, "unsent");
        assert_eq!(answer.fallbacks[1].reason, "connect refused");
        assert_eq!(a_calls.load(Ordering::SeqCst), 1);
        assert_eq!(b_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn total_failure_names_every_leg() {
        let (a, _) = fake("broker", Err(LegError::Absent("no socket".into())));
        let (b, _) = fake(
            "tailscale",
            Err(LegError::Unsent("HTTPS_PROXY unset".into())),
        );
        let err = Ladder::new(vec![a, b]).call(&req(true)).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("broker: no socket"), "{text}");
        assert!(text.contains("tailscale: HTTPS_PROXY unset"), "{text}");
    }

    #[test]
    fn a_sent_non_idempotent_request_is_never_replayed() {
        let (a, _) = fake("tailscale", Err(LegError::Sent("reset by peer".into())));
        let (b, b_calls) = fake("cloudflare", ok(200));
        let err = Ladder::new(vec![a, b]).call(&req(false)).unwrap_err();
        assert!(matches!(err, CallError::NotReplayed { .. }), "{err:?}");
        assert_eq!(b_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_sent_idempotent_request_falls_through() {
        let (a, _) = fake("tailscale", Err(LegError::Sent("reset by peer".into())));
        let (b, _) = fake("cloudflare", ok(200));
        let answer = Ladder::new(vec![a, b]).call(&req(true)).unwrap();
        assert_eq!(answer.leg, "cloudflare");
        assert_eq!(answer.fallbacks[0].kind, "sent");
    }

    #[test]
    fn an_http_error_status_is_an_answer_not_a_fallback() {
        let (a, _) = fake("broker", ok(401));
        let (b, b_calls) = fake("tailscale", ok(200));
        let answer = Ladder::new(vec![a, b]).call(&req(true)).unwrap();
        assert_eq!(answer.reply.status, 401);
        assert_eq!(b_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn normalized_sshfb_paths_still_route_only_to_ssh() {
        for path in ["//jobs/sshfb-abc", "/./jobs/sshfb-abc?wait=1"] {
            let (broker, broker_calls) = fake("broker", ok(200));
            let (ts, ts_calls) = fake("tailscale", ok(200));
            let (ssh, ssh_calls) = fake("ssh", ok(200));
            let mut r = req(true);
            r.path = path.into();
            let answer = Ladder::new(vec![broker, ts, ssh]).call(&r).unwrap();
            assert_eq!(answer.leg, "ssh");
            assert_eq!(broker_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ts_calls.load(Ordering::SeqCst), 0);
            assert_eq!(ssh_calls.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn malformed_paths_fail_closed_without_calling_any_leg() {
        for bad in ["jobs/1", "/jobs/../admin", "/jobs/1\r\nX-Inject: 1"] {
            let (a, a_calls) = fake("broker", ok(200));
            let mut r = req(true);
            r.path = bad.into();
            let err = Ladder::new(vec![a]).call(&r).unwrap_err();
            assert!(matches!(err, CallError::AllLegsFailed(_)), "{err:?}");
            assert_eq!(a_calls.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn direct_only_without_direct_leg_reports_explicit_failure() {
        let (broker, broker_calls) = fake("broker", ok(200));
        let mut r = req(true);
        r.direct_only = true;
        let err = Ladder::new(vec![broker]).call(&r).unwrap_err();
        assert_eq!(broker_calls.load(Ordering::SeqCst), 0);
        assert!(err.to_string().contains("direct:"), "{err}");
    }
}

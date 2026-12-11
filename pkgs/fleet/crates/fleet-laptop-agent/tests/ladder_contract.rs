//! Contract tests for `fleet_laptop_agent::ladder`.

use fleet_laptop_agent::ladder::{CallError, Ladder, Leg, LegError, Reply, Request};

struct StubLeg {
    name: &'static str,
    outcome: fn(&Request) -> Result<Reply, LegError>,
}

impl Leg for StubLeg {
    fn name(&self) -> &'static str {
        self.name
    }

    fn call(&self, req: &Request) -> Result<Reply, LegError> {
        (self.outcome)(req)
    }
}

fn sample_req(idempotent: bool) -> Request {
    Request {
        method: "POST",
        path: "/exec".to_string(),
        body: None,
        trip: "abcdef012345".to_string(),
        idempotent,
        direct_only: false,
    }
}

#[test]
fn ladder_falls_back_on_absent_and_unsent() {
    let ladder = Ladder::new(vec![
        Box::new(StubLeg {
            name: "first",
            outcome: |_| Err(LegError::Absent("missing".to_string())),
        }),
        Box::new(StubLeg {
            name: "second",
            outcome: |_| Err(LegError::Unsent("refused".to_string())),
        }),
        Box::new(StubLeg {
            name: "third",
            outcome: |_| {
                Ok(Reply {
                    status: 200,
                    body: b"ok".to_vec(),
                })
            },
        }),
    ]);

    let ans = ladder
        .call(&sample_req(false))
        .expect("third leg must answer");
    assert_eq!(ans.leg, "third");
    assert_eq!(ans.reply.status, 200);
    assert_eq!(ans.fallbacks.len(), 2);
}

#[test]
fn non_idempotent_sent_failure_does_not_replay() {
    let ladder = Ladder::new(vec![
        Box::new(StubLeg {
            name: "primary",
            outcome: |_| Err(LegError::Sent("reset mid-flight".to_string())),
        }),
        Box::new(StubLeg {
            name: "backup",
            outcome: |_| {
                Ok(Reply {
                    status: 200,
                    body: b"should-not-run".to_vec(),
                })
            },
        }),
    ]);

    let err = ladder.call(&sample_req(false)).unwrap_err();
    assert!(matches!(err, CallError::NotReplayed { .. }));
    assert!(!err.to_string().is_empty());
}

#[test]
fn all_legs_failed_aggregates_errors() {
    let ladder = Ladder::new(vec![Box::new(StubLeg {
        name: "only",
        outcome: |_| Err(LegError::Unsent("unreachable".to_string())),
    })]);
    let err = ladder.call(&sample_req(true)).unwrap_err();
    assert!(matches!(err, CallError::AllLegsFailed(ref v) if v.len() == 1));
}

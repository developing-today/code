#!/usr/bin/env python3
"""Indexed-Job batch hardening checker + failure simulation (#24666).

#24666 migrates sharded batch Jobs to ``completionMode: Indexed``
with ``restartPolicy: Never``, ``podFailurePolicy`` rules
(DisruptionTarget ignored, FailJob for non-retriable exit codes),
and per-index retry budgets (``backoffLimitPerIndex`` +
``maxFailedIndexes``). This checker validates a Job manifest dict
for that contract and simulates per-index outcomes so the fail-fast
behaviour is demonstrated, not asserted:

- completionMode Indexed and restartPolicy Never (Indexed Jobs
  require Never; OnFailure would restart the whole pod and lose
  index accounting);
- completions set and parallelism within [1, completions];
- podFailurePolicy has a DisruptionTarget Ignore rule (node drains
  must not consume the failure budget) and at least one FailJob rule
  naming non-retriable exit codes;
- backoffLimitPerIndex and maxFailedIndexes both set, with
  maxFailedIndexes < completions (a budget that tolerates every
  index failing is no budget) and backoffLimitPerIndex not
  exceeding the Job-level backoffLimit when both are set.

``simulate`` walks per-index attempt outcomes (exit codes, or
``"disrupted"`` for a DisruptionTarget eviction) and reports
whether the Job succeeds, fails fast on a non-retriable code, or
exhausts a budget — a single non-retriable index must fail the Job
without burning every other index's retries.
"""


def _spec(job):
    return (job or {}).get("spec") or {}


def _rules(job):
    policy = _spec(job).get("podFailurePolicy") or {}
    return policy.get("rules") or []


def failjob_exit_codes(job):
    codes = set()
    for rule in _rules(job):
        if rule.get("action") != "FailJob":
            continue
        on_exit = rule.get("onExitCodes") or {}
        if on_exit.get("operator", "In") == "In":
            codes.update(on_exit.get("values") or [])
    return codes


def validate_job(job):
    """Return findings for a Job manifest dict; [] means hardened."""
    findings = []
    spec = _spec(job)
    if spec.get("completionMode") != "Indexed":
        findings.append("completionMode must be Indexed for sharded batch")
    template_spec = (spec.get("template") or {}).get("spec") or {}
    if template_spec.get("restartPolicy") != "Never":
        findings.append("restartPolicy must be Never for Indexed Jobs")
    completions = spec.get("completions")
    if not isinstance(completions, int) or completions < 1:
        findings.append("completions must be a positive integer")
        completions = None
    parallelism = spec.get("parallelism")
    if parallelism is not None:
        if not isinstance(parallelism, int) or parallelism < 1:
            findings.append("parallelism must be a positive integer")
        elif completions is not None and parallelism > completions:
            findings.append("parallelism exceeds completions")

    rules = _rules(job)
    if not any(
        r.get("action") == "Ignore"
        and any(
            c.get("type") == "DisruptionTarget"
            for c in (r.get("onPodConditions") or [])
        )
        for r in rules
    ):
        findings.append(
            "podFailurePolicy needs a DisruptionTarget Ignore rule so "
            "node drains do not consume the failure budget"
        )
    if not failjob_exit_codes(job):
        findings.append(
            "podFailurePolicy needs a FailJob rule naming non-retriable exit codes"
        )

    per_index = spec.get("backoffLimitPerIndex")
    if not isinstance(per_index, int) or per_index < 0:
        findings.append("backoffLimitPerIndex must be set (>= 0)")
    backoff = spec.get("backoffLimit")
    if isinstance(per_index, int) and isinstance(backoff, int) and per_index > backoff:
        findings.append(
            "backoffLimitPerIndex exceeds Job backoffLimit: per-index "
            "budget can never be reached"
        )
    max_failed = spec.get("maxFailedIndexes")
    if not isinstance(max_failed, int) or max_failed < 0:
        findings.append("maxFailedIndexes must be set (>= 0)")
    elif completions is not None and max_failed >= completions:
        findings.append(
            "maxFailedIndexes >= completions tolerates every index "
            "failing: not a budget"
        )
    return findings


def simulate(job, outcomes):
    """Simulate per-index attempts.

    ``outcomes`` maps index -> list of attempt results: 0 = success,
    other ints = exit codes, ``"disrupted"`` = DisruptionTarget
    eviction (ignored, does not consume retries). Returns a dict
    with ``result`` in {succeeded, failed-fast, budget-exhausted,
    incomplete} and the deciding index/reason.
    """
    spec = _spec(job)
    completions = spec.get("completions") or 0
    per_index = spec.get("backoffLimitPerIndex")
    max_failed = spec.get("maxFailedIndexes")
    fail_codes = failjob_exit_codes(job)
    failed_indexes = 0
    for index in range(completions):
        attempts = outcomes.get(index)
        if attempts is None:
            return {
                "result": "incomplete",
                "index": index,
                "reason": "no outcome recorded for index",
            }
        retries = 0
        done = False
        for attempt in attempts:
            if attempt == "disrupted":
                continue
            if attempt == 0:
                done = True
                break
            if attempt in fail_codes:
                return {
                    "result": "failed-fast",
                    "index": index,
                    "reason": f"non-retriable exit code {attempt}",
                }
            retries += 1
            if per_index is not None and retries > per_index:
                failed_indexes += 1
                done = True
                break
        if not done:
            return {
                "result": "incomplete",
                "index": index,
                "reason": "attempts exhausted without success/failure",
            }
        if max_failed is not None and failed_indexes > max_failed:
            return {
                "result": "budget-exhausted",
                "index": index,
                "reason": f"{failed_indexes} failed indexes exceeds "
                f"maxFailedIndexes={max_failed}",
            }
    return {
        "result": "succeeded",
        "index": None,
        "reason": f"all {completions} indexes completed "
        f"({failed_indexes} failed within budget)",
    }


GOOD_JOB = {
    "apiVersion": "batch/v1",
    "kind": "Job",
    "spec": {
        "completionMode": "Indexed",
        "completions": 8,
        "parallelism": 4,
        "backoffLimit": 16,
        "backoffLimitPerIndex": 2,
        "maxFailedIndexes": 1,
        "podFailurePolicy": {
            "rules": [
                {"action": "Ignore", "onPodConditions": [{"type": "DisruptionTarget"}]},
                {
                    "action": "FailJob",
                    "onExitCodes": {"operator": "In", "values": [42, 43]},
                },
            ]
        },
        "template": {"spec": {"restartPolicy": "Never"}},
    },
}


def _self_check() -> None:
    assert validate_job(GOOD_JOB) == []
    assert validate_job({})
    ok = {i: [0] for i in range(8)}
    assert simulate(GOOD_JOB, ok)["result"] == "succeeded"
    fast = dict(ok)
    fast[3] = [42]
    outcome = simulate(GOOD_JOB, fast)
    assert outcome["result"] == "failed-fast" and outcome["index"] == 3
    drained = dict(ok)
    drained[0] = ["disrupted", "disrupted", 0]
    assert simulate(GOOD_JOB, drained)["result"] == "succeeded"
    print("k8s_indexed_job_check self-check ok")


if __name__ == "__main__":
    _self_check()

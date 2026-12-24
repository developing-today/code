#!/usr/bin/env python3
"""one-queue model guard (developing-today/code#8827).

One queue: lanes pull in priority order from available+eligible items;
claim-time composable filters; claimer identity stamped, not a filter
by default; two-sided requires (task + claimer) enforced on pick,
by-id, and transfer alike.
"""


def evaluate(plan):
    findings = []
    if not plan.get("single_queue"):
        findings.append("exactly one queue; no side queues")
    if not plan.get("priority_order_pull"):
        findings.append("lanes pull in priority order")
    if not plan.get("claim_time_filters_composable"):
        findings.append("claim-time filters must be composable boolean expressions")
    if not plan.get("claimer_identity_stamped"):
        findings.append("claimer identity must be stamped on claim")
    if plan.get("claimer_identity_default_filter"):
        findings.append("claimer identity must not be a default filter")
    if not plan.get("task_requires_enforced_pick_byid_transfer"):
        findings.append("task requires enforced on pick, by-id, and transfer")
    if not plan.get("claimer_requirements_enforced"):
        findings.append("claimer requirements enforced (two-sided matching)")
    if not plan.get("requires_default_empty"):
        findings.append("both requires sides default empty")
    return findings


GOOD_PLAN = {
    "single_queue": True,
    "priority_order_pull": True,
    "claim_time_filters_composable": True,
    "claimer_identity_stamped": True,
    "claimer_identity_default_filter": False,
    "task_requires_enforced_pick_byid_transfer": True,
    "claimer_requirements_enforced": True,
    "requires_default_empty": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("one_queue_model_guard self-check PASS")


if __name__ == "__main__":
    main()

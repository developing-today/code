#!/usr/bin/env python3
"""Cloudflare Worker build/health-gate/promotion gate (#18339, lane JJ).

Pure reference model for U6: every in-scope (non-PM) production Worker
builds from main, deploys as a new version, reports its deployed commit,
and promotes only after the health gate proves deployed commit == merge
commit. A failed build, deploy, or health gate leaves the prior serving
version in place and emits a visible failure. Manual deploy instructions
retire only after the pipeline proves itself; the daily drift census
compares deployed commit to main. Live pipelines remain on the umbrella.
"""


class PromotionError(ValueError):
    pass


def decide_promotion(worker):
    """Return (promote, findings) for one Worker's candidate version."""
    findings = []
    if worker.get("pm_stack"):
        return False, ["pm-worker-out-of-scope"]
    if not worker.get("builds_from_main"):
        findings.append("not-built-from-main")
    if not worker.get("deployed_commit"):
        findings.append("no-commit-endpoint")
    elif worker["deployed_commit"] != worker.get("merge_commit"):
        findings.append("deployed-commit-mismatch")
    if not worker.get("health_ok"):
        findings.append("health-gate-failed")
    return (not findings), findings


def apply_gate(worker):
    """Promote on a clean gate; otherwise prior version keeps serving
    and the failure is visible, never silent."""
    promote, findings = decide_promotion(worker)
    if promote:
        return {"serving": worker["deployed_commit"], "promoted": True, "failure": None}
    return {
        "serving": worker.get("prior_serving"),
        "promoted": False,
        "failure": findings,
    }


def check_manual_retirement(worker):
    if worker.get("manual_deploy_retired") and not worker.get("pipeline_proven"):
        raise PromotionError(
            "manual deploy instructions retire only after the "
            "repository pipeline proves itself"
        )
    return True


def drift_census(workers, main_commit):
    """Daily census: deployed commit vs main, per in-scope Worker."""
    drift = {}
    for worker in workers:
        if worker.get("pm_stack"):
            continue
        deployed = worker.get("deployed_commit")
        if not deployed:
            drift[worker["name"]] = "no-commit-endpoint"
        elif deployed != main_commit:
            drift[worker["name"]] = "behind-main"
    return drift


def _self_check():
    good = {
        "name": "w",
        "builds_from_main": True,
        "deployed_commit": "abc",
        "merge_commit": "abc",
        "health_ok": True,
        "prior_serving": "old",
    }
    assert apply_gate(good)["promoted"]
    bad = dict(good, health_ok=False)
    result = apply_gate(bad)
    assert not result["promoted"] and result["serving"] == "old"
    assert result["failure"] == ["health-gate-failed"]
    assert drift_census([good], "abc") == {}
    print("worker_promotion_gate self-check ok")


if __name__ == "__main__":
    _self_check()

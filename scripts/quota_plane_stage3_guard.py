"""Guard for #12694 quota-plane Stage 3 predictive self-tuning."""


def validate(r):
    f = []
    if r.get("child_started") and not r.get("design_reviewed_by_drew"):
        f.append(
            "started-before-review: implementation children start only after Drew reviews the design"
        )
    if r.get("history_days", 0) < 14:
        f.append(
            "thin-evidence: predictive tuning needs a substantial gatherer history window"
        )
    if not r.get("gatherer_live"):
        f.append("gatherer-down: no tuning on a dead gatherer heartbeat")
    cap = r.get("tuning_cap_pct")
    adj = r.get("proposed_adjustment_pct", 0)
    if cap is None or abs(adj) > cap:
        f.append(
            "unbounded-tuning: self-tuning adjustment must stay within a declared cap"
        )
    if r.get("weekly_used_pct", 0) >= 100 and r.get("lanes_running"):
        f.append("quota-stand-down: at 100% weekly quota lanes stand down, no refill")
    if (
        r.get("projection_pct") is not None
        and r.get("projection_pct") > 100
        and not r.get("trim_or_stand_down_planned")
    ):
        f.append(
            "over-projection: projection past 100% needs a trim or stand-down plan"
        )
    if r.get("tuning_applied") and not r.get("audit_record"):
        f.append("unaudited-tuning: every applied adjustment needs an audit record")
    return f


def self_check():
    ok = {
        "design_reviewed_by_drew": True,
        "child_started": True,
        "history_days": 33,
        "gatherer_live": True,
        "tuning_cap_pct": 10,
        "proposed_adjustment_pct": 5,
    }
    assert validate(ok) == []
    assert validate({}) != []
    print("quota_plane_stage3_guard self-check ok")


if __name__ == "__main__":
    self_check()

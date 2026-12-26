#!/usr/bin/env python3
"""Fork upkeep / feature-gap guard (#10395).

Both forks upstream-merged and build-green with fleet config;
gap list per fork; removed-features verdict recorded per
feature, never in bulk; mobile-app gap assessed explicitly.
"""


def evaluate(s):
    f = []
    if not s.get("opencode_upstream_merged"):
        f.append("opencode-upstream-unmerged")
    if not s.get("openchamber_upstream_merged"):
        f.append("openchamber-upstream-unmerged")
    if not s.get("both_build_green"):
        f.append("forks-not-build-green")
    if not s.get("fleet_config_routing_verified"):
        f.append("fleet-config-unverified")
    if not s.get("gap_list_per_fork"):
        f.append("no-per-fork-gap-list")
    if not s.get("removed_feature_verdict_per_feature"):
        f.append("removed-verdict-not-per-feature")
    if s.get("removed_features_bulk_verdict"):
        f.append("removed-features-bulk-verdict")
    if not s.get("mobile_feature_gap_assessed"):
        f.append("mobile-gap-unassessed")
    return f


OK = {
    "opencode_upstream_merged": True,
    "openchamber_upstream_merged": True,
    "both_build_green": True,
    "fleet_config_routing_verified": True,
    "gap_list_per_fork": True,
    "removed_feature_verdict_per_feature": True,
    "removed_features_bulk_verdict": False,
    "mobile_feature_gap_assessed": True,
}


def _self_check():
    assert evaluate(OK) == []
    assert "opencode-upstream-unmerged" in evaluate(
        dict(OK, opencode_upstream_merged=False)
    )
    print("fork_upkeep_gap_guard self-check OK")


if __name__ == "__main__":
    _self_check()

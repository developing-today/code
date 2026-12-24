#!/usr/bin/env python3
"""Guard for developing-today/code#22302: ranking stats privacy.

Shared BM25 statistics let private documents change the ranking of
visible hits. Strict profiles need authorized-local statistics,
partitioned scopes, or versioned public weighting, proven with corpora
differing only in private rows.
"""

STRICT_MODES = ("authorized-local", "partitioned", "versioned-public")


def evaluate(plan):
    findings = []
    mode = plan.get("strict_profile_stats_mode")
    if mode not in STRICT_MODES:
        findings.append(
            "strict profile stats mode must be one of %r, got %r"
            % (STRICT_MODES, mode)
        )
    if plan.get("private_rows_in_shared_statistics"):
        findings.append("private rows must not enter shared ranking statistics")
    if not plan.get("private_only_corpus_diff_test"):
        findings.append(
            "need a test with corpora differing only in private rows"
        )
    if not plan.get("visible_ranking_invariant_under_private_rows"):
        findings.append(
            "visible ranking must be invariant under private-row changes"
        )
    if mode == "versioned-public" and not plan.get("public_weighting_versioned"):
        findings.append("public weighting must be versioned")
    if mode == "partitioned" and not plan.get("partitions_follow_authorization_scope"):
        findings.append("statistic partitions must follow authorization scope")
    if plan.get("private_term_frequencies_exposed"):
        findings.append("private term frequencies must not be exposed")
    return findings


GOOD_PLAN = {
    "strict_profile_stats_mode": "authorized-local",
    "private_rows_in_shared_statistics": False,
    "private_only_corpus_diff_test": True,
    "visible_ranking_invariant_under_private_rows": True,
    "public_weighting_versioned": True,
    "partitions_follow_authorization_scope": True,
    "private_term_frequencies_exposed": False,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("ranking_stats_privacy_guard self-check PASS")


if __name__ == "__main__":
    main()

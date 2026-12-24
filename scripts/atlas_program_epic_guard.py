"""Guard for #8983 Atlas program epic: unified index over every corpus."""

REQUIRED_LABEL = "epic/atlas-program"


def validate(r):
    f = []
    for c in r.get("children", []):
        labels = c.get("labels", [])
        if REQUIRED_LABEL not in labels:
            f.append(
                f"missing-program-label:{c.get('id')}: child must carry epic/atlas-program (epic/atlas alone is the redundant carrier)"
            )
    for corpus in r.get("corpora", []):
        if not corpus.get("connector"):
            f.append(
                f"no-connector:{corpus.get('name')}: corpus must ingest via a corpus connector"
            )
        if not corpus.get("embedding_model"):
            f.append(
                f"no-model-identity:{corpus.get('name')}: per-corpus embedding model identity required"
            )
    if r.get("corpora") and not r.get("staging_index"):
        f.append("no-staging-index: corpora land in one staging index before promotion")
    if not r.get("mcpx_query_surface"):
        f.append("no-query-surface: mcpx MCP namespace query surface required")
    if not r.get("eval_sets"):
        f.append(
            "no-eval-oracle: standing cross-agent eval sets are the quality oracle"
        )
    if r.get("epic_closed") and any(not c.get("closed") for c in r.get("children", [])):
        f.append("epic-closed-early: epic closes only when children close")
    return f


def self_check():
    ok = {
        "children": [{"id": 1, "labels": [REQUIRED_LABEL]}],
        "corpora": [{"name": "notes", "connector": "fs", "embedding_model": "m1"}],
        "staging_index": True,
        "mcpx_query_surface": True,
        "eval_sets": True,
    }
    assert validate(ok) == []
    assert validate({}) != []
    print("atlas_program_epic_guard self-check ok")


if __name__ == "__main__":
    self_check()

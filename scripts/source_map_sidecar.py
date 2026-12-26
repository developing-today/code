#!/usr/bin/env python3
"""Source-map sidecar for direct authoring core (#22392).

An optional build sidecar keyed by module content ID maps author-declared
semantic IDs to source anchors for an inspector. A stale or missing
sidecar degrades to inspectable targets, never to inferred file paths:
anchors are served only when the sidecar's module content ID matches the
module being inspected exactly.
"""

from dataclasses import dataclass, field


@dataclass
class Sidecar:
    module_content_id: str
    anchors: dict = field(default_factory=dict)  # semantic_id -> (path, line, col)

    def validate(self):
        problems = []
        if not self.module_content_id:
            problems.append("missing-module-content-id")
        for sid, anchor in self.anchors.items():
            if not sid:
                problems.append("empty-semantic-id")
            path, line, col = anchor
            if not path or path.startswith("/") or ".." in path.split("/"):
                problems.append(f"bad-path:{sid}")
            if line < 1 or col < 1:
                problems.append(f"bad-position:{sid}")
        return problems


def resolve(sidecar, module_content_id, semantic_id):
    """Return ('anchor', (path,line,col)) or ('inspectable', semantic_id).

    Missing sidecar, content-ID mismatch (stale), or unknown semantic ID
    all degrade to the inspectable target itself — no path is inferred.
    """
    if sidecar is None:
        return "inspectable", semantic_id
    if sidecar.module_content_id != module_content_id:
        return "inspectable", semantic_id
    if sidecar.validate():
        return "inspectable", semantic_id
    anchor = sidecar.anchors.get(semantic_id)
    if anchor is None:
        return "inspectable", semantic_id
    return "anchor", anchor


def _self_check():
    sc = Sidecar("cid-1", {"hero": ("src/hero.roc", 12, 3)})
    assert resolve(sc, "cid-1", "hero") == ("anchor", ("src/hero.roc", 12, 3))
    assert resolve(sc, "cid-2", "hero") == ("inspectable", "hero")
    assert resolve(None, "cid-1", "hero") == ("inspectable", "hero")
    print("source_map_sidecar self-check ok")


if __name__ == "__main__":
    _self_check()

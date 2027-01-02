"""Content-addressed classification/summary store: no lost updates.

Every version: {id, content_sha, prev_version, spec_version, props{},
summary, classification, embeds{kind:hash}, parents[], siblings_ref}.
Identical content (dozens of files, same bytes): ONE embed + ONE
classification + ONE summary, many path nodes link to it (graph edges
path -[has_content]-> content_sha). Embed input = content only, NOT
path/filename (path is metadata on the node; separate path-embed kind
exists for path-sensitive search). Summary covers in-file content and
out-of-file context (parent/sibling refs) as separate sections, so
relative part reuses across moves, specific part re-derives.

Merge: different props + same spec_version -> auto-merge. Same prop
conflict or source mismatch -> Luna-low resolve, else reclassify queue.
CRDT option = per-prop LWW with (lamport, actor) when offline edits.
Bytes > threshold -> R2, DB keeps embeds/summaries/classifications.
Drive snapshots + live bucket mirror; least ops = content-addressed
dedup means unchanged content is never rewritten anywhere.
"""

from __future__ import annotations
import difflib, hashlib, time
from dataclasses import dataclass, field


def sha(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


R2_THRESHOLD = 256 * 1024
REUSE_RATIO = 0.85  # >=85% similar -> reuse classification, stale summary
STALE_RATIO = 0.5  # >=50% -> reuse as input to next summary/classify
REUP_MIN_INTERVAL = 3600  # don't re-summarize more than hourly per file


@dataclass
class Version:
    content_sha: str
    spec_version: int = 1
    prev: str | None = None
    props: dict = field(default_factory=dict)
    summary: str = ""
    classification: dict = field(default_factory=dict)
    embeds: dict = field(
        default_factory=dict
    )  # kind -> hash (content|summary|classification|path)
    stale: bool = False
    summarized_sha: str | None = None
    updated: float = 0.0
    actor: str = "classifier"
    lamport: int = 0


class Store:
    def __init__(self):
        self.contents = {}  # content_sha -> Version (shared by identical files)
        self.paths = {}  # path -> content_sha
        self.outbox = []  # classifier findings awaiting validation pass
        self.queue = []  # (priority, path, reason)

    def put(self, path, data: bytes, props=None, summary="", classification=None):
        h = sha(data)
        self.paths[path] = h
        if h in self.contents:
            return self.contents[h], False  # dedup: no new embed/summary
        v = Version(
            h,
            props=props or {},
            summary=summary,
            classification=classification or {},
            summarized_sha=h,
            updated=time.time(),
            embeds={
                "content": sha(data),
                "summary": sha(summary.encode()) if summary else None,
            },
        )
        self.contents[h] = v
        return v, True

    def move(self, old, new):
        """Move/rename/header-add: content link moves, classification reused."""
        self.paths[new] = self.paths.pop(old)

    def similarity(self, old: bytes, new: bytes) -> float:
        return difflib.SequenceMatcher(None, old, new).ratio()

    def plan_update(self, path, old: bytes, new: bytes, now=None):
        """Reuse decision + queue priority. Minor change: reuse classification,
        summary marked stale with diff button (summarized_sha vs current)."""
        now = now or time.time()
        r = self.similarity(old, new)
        v = self.contents.get(self.paths.get(path, ""))
        if r >= REUSE_RATIO:
            return {
                "action": "reuse",
                "stale": True,
                "diff_from": v.summarized_sha if v else None,
                "priority": 10,
                "ratio": r,
            }
        if r >= STALE_RATIO:
            return {
                "action": "reuse_as_input",
                "stale": True,
                "priority": 5,
                "ratio": r,
                "input_summary": v.summary if v else "",
                "input_classification": v.classification if v else {},
            }
        return {"action": "reclassify", "stale": False, "priority": 1, "ratio": r}

    def enqueue(self, path, priority, reason):
        self.queue.append((priority, path, reason))
        self.queue.sort()

    def merge(self, base: Version, a: Version, b: Version):
        """Two updates, none lost. Returns (merged, conflicts)."""
        if a.spec_version != b.spec_version:
            return None, ["spec_version"]
        merged = Version(
            base.content_sha,
            spec_version=base.spec_version,
            prev=base.content_sha,
            props=dict(base.props),
            summary=base.summary,
            classification=dict(base.classification),
        )
        conflicts = []
        for src in (a, b):
            for k, val in src.props.items():
                if base.props.get(k) == val:
                    continue
                if (
                    k in merged.props
                    and merged.props[k] != base.props.get(k)
                    and merged.props[k] != val
                ):
                    conflicts.append(k)
                else:
                    merged.props[k] = val
            for k, val in src.classification.items():
                if base.classification.get(k) == val:
                    continue
                if (
                    k in merged.classification
                    and merged.classification[k] != base.classification.get(k)
                    and merged.classification[k] != val
                ):
                    conflicts.append("classification." + k)
                else:
                    merged.classification[k] = val
        return (None, conflicts) if conflicts else (merged, [])

    def resolve_conflict(self, conflicts, luna_fn=None):
        """Luna-low decides auto/CRDT/AI-resolve/reclassify; default reclassify."""
        if luna_fn:
            try:
                return luna_fn(conflicts)
            except Exception:
                pass
        return "reclassify"

    # classifier outbox: findings about docs outside itself
    def file_finding(self, finding):
        self.outbox.append(finding)

    def validation_pass(self, apply_fn):
        """Validate findings, update classifications, clear outbox atomically."""
        applied = []
        for f in self.outbox:
            if apply_fn(f):
                applied.append(f)
        self.outbox = [f for f in self.outbox if f not in applied]
        return applied

    def storage_plan(self, size: int):
        return {
            "bytes": "r2" if size > R2_THRESHOLD else "db",
            "db": ["embeds", "summary", "classification"],
            "drive_snapshot": True,
            "live_bucket": True,
        }

    def graph_edges(self):
        return [(p, "has_content", h) for p, h in self.paths.items()]

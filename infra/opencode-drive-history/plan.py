"""Metadata-only planning for a one-off, exact OpenCode Restic history repair.

This module initiates no network calls, reads no credentials, and invokes no
copy command. The operator must pin and authorize both repository boundaries
and explicit source IDs before executing any transfer.
"""

from dataclasses import dataclass
from datetime import datetime
import re
from zoneinfo import ZoneInfo

TAG = "opencode-db-daily"
BASE = "/home/user/backups/opencode-db-staging/"
PATHS = frozenset({BASE + "opencode.db", BASE + "opencode-local.db"})
OID = re.compile(r"^[a-f0-9]{64}$")
ZONE = ZoneInfo("America/Chicago")


class Refuse(ValueError):
    """Fixed diagnostic; never embeds snapshot metadata."""


@dataclass(frozen=True)
class Point:
    oid: str
    original: str
    tree: str
    stamp: str
    paths: frozenset[str]
    tags: frozenset[str]

    @property
    def lineage(self):
        return self.original or self.oid

    @property
    def evidence(self):
        return self.tree, self.stamp, self.paths, self.tags

    @property
    def local_date(self):
        return datetime.fromisoformat(self.stamp).astimezone(ZONE).date()


def points(records):
    if not isinstance(records, list):
        raise Refuse("Snapshot document is not a list.")
    table = {}
    for row in records:
        try:
            oid, tree, stamp = (row[k] for k in ("id", "tree", "time"))
            original = row.get("original") or ""
            paths, tags = row["paths"], row.get("tags") or []
            if (
                not OID.fullmatch(oid)
                or not OID.fullmatch(tree)
                or original
                and not OID.fullmatch(original)
                or datetime.fromisoformat(stamp).tzinfo is None
                or not isinstance(paths, list)
                or not all(isinstance(path, str) for path in paths)
                or len(paths) != len(set(paths))
                or not isinstance(tags, list)
                or not all(isinstance(tag, str) for tag in tags)
                or oid in table
            ):
                raise ValueError
            table[oid] = Point(
                oid, original, tree, stamp, frozenset(paths), frozenset(tags)
            )
        except (TypeError, ValueError, KeyError, AttributeError):
            raise Refuse(
                "Snapshot metadata is incomplete, malformed, or ambiguous."
            ) from None
    return table


def approved_source(source, approved_ids):
    if not isinstance(approved_ids, (list, tuple)) or not 1 <= len(approved_ids) <= 2:
        raise Refuse("Authorize one or two exact snapshot IDs, never a wildcard.")
    if any(not isinstance(oid, str) or not OID.fullmatch(oid) for oid in approved_ids):
        raise Refuse("Authorize one or two exact snapshot IDs, never a wildcard.")
    if len(set(approved_ids)) != len(approved_ids):
        raise Refuse("Approved source IDs must be unique.")
    chosen = []
    for oid in approved_ids:
        item = source.get(oid)
        if item is None or TAG not in item.tags or item.paths != PATHS:
            raise Refuse(
                "An approved source point is absent or outside the exact OpenCode scope."
            )
        chosen.append(item)
    if len({item.lineage for item in chosen}) != len(chosen):
        raise Refuse("Approved points contain a duplicate source lineage.")
    return chosen


def lineage_copies(item, target):
    hits = [dst for dst in target.values() if dst.lineage == item.lineage]
    if len(hits) > 1 or any(dst.evidence != item.evidence for dst in hits):
        raise Refuse("Dedicated Drive has duplicate or conflicting source lineage.")
    return hits


def plan(source_rows, target_rows, personal_rows, approved_ids):
    source, target, personal = map(points, (source_rows, target_rows, personal_rows))
    chosen = approved_source(source, approved_ids)
    missing = [item.oid for item in chosen if not lineage_copies(item, target)]
    same_day_content = sum(
        any(
            another.tree == item.tree
            and another.paths == item.paths
            and TAG in another.tags
            and another.local_date == item.local_date
            for another in personal.values()
        )
        for item in chosen
    )
    return {
        # The caller may keep IDs only in a private plan. Never print this
        # field in Actions logs or send it to another system by default.
        "copy_ids": tuple(missing),
        "approved_points": len(chosen),
        "personal_same_day_exact_tree": same_day_content,
        "other_source_points_visible": len(source) - len(chosen),
    }


def verify(source_before, source_after, target_before, target_after, approved_ids):
    old_source, current_source = map(points, (source_before, source_after))
    old_target, current_target = map(points, (target_before, target_after))
    chosen = approved_source(old_source, approved_ids)
    if old_source != current_source:
        raise Refuse("Source metadata changed during the copy window.")
    if any(current_target.get(oid) != old for oid, old in old_target.items()):
        raise Refuse("A prior dedicated Drive point is missing or changed.")
    if any(not lineage_copies(item, current_target) for item in chosen):
        raise Refuse(
            "One or more approved source lineages are not present on dedicated Drive."
        )
    return {
        "selected_lineage_ok": len(chosen),
        "prior_target_points_preserved": len(old_target),
        "other_source_points_visible": len(old_source) - len(chosen),
        "whole_bucket_retirement_authorized": False,
    }

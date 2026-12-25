#!/usr/bin/env python3
"""Container image release binding guard (#24498, lane OT slice).

Each release binds to its own image digest (never a mutable tag alone),
a stale automatic publish finishing after a newer one is refused, and
post-publish census verifies the live digest equals the release digest.
Pure validator; umbrella stays open for live registry wiring.
"""

import sys


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    if r.get("release_ref") not in ("digest", "tag+digest"):
        f.append("release-not-digest-bound")
    if r.get("mutable_tag_only") is not False:
        f.append("mutable-tag-only")
    if r.get("stale_publish") not in ("refuse", "refuse-and-alert"):
        f.append("stale-publish-allowed")
    if r.get("ordering_basis") not in ("source-commit-time", "monotonic-release-seq"):
        f.append("ordering-basis-untrusted")
    if r.get("post_publish_census") is not True:
        f.append("no-post-publish-census")
    if r.get("census_compares") not in ("live-digest-eq-release-digest",):
        f.append("census-not-digest-equality")
    if r.get("rollback") not in ("explicit-operator-digest", "explicit-operator"):
        f.append("rollback-not-explicit")
    if r.get("retention_deletes_live") is not False:
        f.append("retention-may-delete-live")
    return f


GOOD = {
    "release_ref": "tag+digest",
    "mutable_tag_only": False,
    "stale_publish": "refuse-and-alert",
    "ordering_basis": "monotonic-release-seq",
    "post_publish_census": True,
    "census_compares": "live-digest-eq-release-digest",
    "rollback": "explicit-operator-digest",
    "retention_deletes_live": False,
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("container_image_release_binding_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())

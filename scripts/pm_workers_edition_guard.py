#!/usr/bin/env python3
"""PM service Workers-edition guard (#9079, component A of #9078).

The hosted PM service is ONE Cloudflare Worker (route modules)
re-implementing aggregator/dashboard/reconcile in TypeScript, with
Durable Objects only where stateful coordination needs them
(per-board reconcile writer, live board state). It consumes the
same data model as the laptop stack (#9060 registry / hierarchy /
primary-parent / Metadata); divergences are named, none silent.
Exactly one reconcile writer of record at a time (D1 lease), a V1
parity list with explicit deferrals, and a declared ingest path.
This guard names each violation of that contract.
"""

DO_ROLES = {"reconcile-writer", "live-board-state", "presence"}


def evaluate(snap):
    f = []
    if snap.get("worker_count") != 1:
        f.append("not-one-worker")
    if snap.get("language") != "typescript":
        f.append("not-typescript")
    for role in snap.get("durable_object_roles") or []:
        if role not in DO_ROLES:
            f.append("durable-object-role-unjustified")
    if "reconcile-writer" not in (snap.get("durable_object_roles") or []):
        f.append("reconcile-writer-not-durable-object")
    if snap.get("data_model") != "laptop-stack-9060":
        f.append("data-model-diverged")
    if snap.get("silent_divergences"):
        f.append("silent-model-divergence")
    if snap.get("writers_of_record") != 1:
        f.append("writer-of-record-not-single")
    if not snap.get("v1_parity_list"):
        f.append("v1-parity-list-missing")
    if snap.get("deferred_surfaces") is None:
        f.append("deferrals-not-explicit")
    if not snap.get("ingest_path"):
        f.append("ingest-path-undeclared")
    return f


def _self_check():
    ok = {
        "worker_count": 1,
        "language": "typescript",
        "durable_object_roles": ["reconcile-writer", "live-board-state"],
        "data_model": "laptop-stack-9060",
        "silent_divergences": [],
        "writers_of_record": 1,
        "v1_parity_list": ["board-views", "needs-attention"],
        "deferred_surfaces": ["quota-views"],
        "ingest_path": "scheduled-worker",
    }
    assert evaluate(ok) == []
    assert "writer-of-record-not-single" in evaluate(dict(ok, writers_of_record=2))
    print("pm_workers_edition_guard self-check OK")


if __name__ == "__main__":
    _self_check()

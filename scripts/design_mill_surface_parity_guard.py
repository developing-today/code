#!/usr/bin/env python3
"""#10389 design mill — one fleet surface parity angle (lane NC, 2026-12-24)."""

SURFACES = ("opencode", "openchamber", "id", "mcpx")


def validate(r):
    f = []
    covered = r.get("surfaces") or []
    missing = [s for s in SURFACES if s not in covered]
    if missing:
        f.append("surfaces missing from design: " + ", ".join(missing))
    if r.get("per_surface_fork"):
        f.append("per-surface fork instead of one fleet surface")
    if not r.get("shared_contract"):
        f.append("missing shared contract")
    if r.get("surface_divergence") and not r.get("divergence_recorded"):
        f.append("surface divergence unrecorded")
    if not r.get("acceptance_per_surface"):
        f.append("acceptance must be stated per surface")
    if r.get("design_complete") and not r.get("implementation_children"):
        f.append("design-complete without implementation children")
    if r.get("epic_close") and not r.get("all_surfaces_landed"):
        f.append("epic cannot close before all surfaces land")
    if r.get("stale_surface") and not r.get("staleness_named"):
        f.append("stale surface unnamed")
    return f


GOOD = dict(
    surfaces=list(SURFACES),
    per_surface_fork=False,
    shared_contract="fleet-surface/v1",
    surface_divergence=False,
    divergence_recorded=True,
    acceptance_per_surface=True,
    design_complete=True,
    implementation_children=["#1"],
    epic_close=False,
    all_surfaces_landed=False,
    stale_surface=False,
    staleness_named=True,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()

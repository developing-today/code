"""Guard for #9155 Fleet CA/credentials/secrets design mill.
A completed design is not a completed implementation epic."""

PRECEDENCE = [
    "drew-current",
    "dated-addendum",
    "v03-baseline",
    "decision-review",
    "historical",
]


def validate(r):
    f = []
    if r.get("sources_precedence") != PRECEDENCE:
        f.append(
            "source-precedence: intake must be read as one, Drew current > addendum > v0.3 baseline > decision review > historical"
        )
    if not r.get("requirements_preserved"):
        f.append("requirements-dropped: design mill must preserve every requirement")
    if r.get("contains_secret_material"):
        f.append(
            "secret-material: design artifacts must never carry live secret values"
        )
    for c in r.get("children", []):
        if not c.get("linked"):
            f.append(
                f"unlinked-child:{c.get('id')}: implementation child not linked to epic"
            )
        if not c.get("testable"):
            f.append(
                f"untestable-child:{c.get('id')}: child lacks testable acceptance gate"
            )
        if c.get("closed") and not c.get("acceptance_gate_passed"):
            f.append(
                f"closed-without-gate:{c.get('id')}: child closed before its acceptance gate passed"
            )
    if (
        r.get("epic_closed")
        and r.get("design_complete")
        and not all(c.get("acceptance_gate_passed") for c in r.get("children", []))
    ):
        f.append(
            "epic-closed-on-design: completed design is not completed implementation"
        )
    if r.get("design_complete") and not r.get("children"):
        f.append("no-children: design-complete requires linked implementation children")
    return f


def self_check():
    ok = {
        "sources_precedence": PRECEDENCE,
        "requirements_preserved": True,
        "children": [{"id": 1, "linked": True, "testable": True}],
    }
    assert validate(ok) == []
    assert validate({}) != []
    print("fleet_ca_design_mill_guard self-check ok")


if __name__ == "__main__":
    self_check()
